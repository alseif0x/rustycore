// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Integration tests for `#260` typed JSON configuration, offline JSON Schema
//! validation, deterministic schema drift, precedence, negative error paths,
//! CLI validation, and `.conf` compatibility.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::json;
use wow_config::{
    BnetServerJsonConfig, JsonConfigError, JsonServerKind, ValidatedJsonConfig,
    WorldServerJsonConfig, check_schema_drift, load_and_validate_json_config_with_env,
    load_config_with_fallbacks, validate_json_value,
};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf()
}

fn temp_test_dir(tag: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("rustycore_wow_config_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn checked_in_schemas_match_generated_rust_models_without_drift() {
    let schemas_dir = repo_root().join("schemas");
    check_schema_drift(&schemas_dir).expect("schemas/ must match generated schemars output");
}

#[test]
fn checked_in_example_configs_validate_cleanly_offline() {
    let root = repo_root();
    let (world_cfg, _) = load_and_validate_json_config_with_env(
        JsonServerKind::World,
        &root.join("configs/worldserver.example.json"),
        None,
        |_| None,
    )
    .expect("worldserver.example.json must validate");
    assert_eq!(
        world_cfg,
        ValidatedJsonConfig::World(WorldServerJsonConfig {
            schema: Some("../schemas/worldserver.schema.json".to_owned()),
            ..WorldServerJsonConfig::default()
        })
    );

    let (bnet_cfg, _) = load_and_validate_json_config_with_env(
        JsonServerKind::Bnet,
        &root.join("configs/bnetserver.example.json"),
        None,
        |_| None,
    )
    .expect("bnetserver.example.json must validate");
    assert_eq!(
        bnet_cfg,
        ValidatedJsonConfig::Bnet(BnetServerJsonConfig {
            schema: Some("../schemas/bnetserver.schema.json".to_owned()),
            ..BnetServerJsonConfig::default()
        })
    );
}

#[test]
fn precedence_applies_defaults_primary_sorted_overlays_then_tc_env_and_publishes_to_config_mgr() {
    let dir = temp_test_dir("precedence");
    let overlay_dir = dir.join("worldserver.conf.d");
    fs::create_dir_all(&overlay_dir).unwrap();

    let primary = dir.join("worldserver.json");
    fs::write(
        &primary,
        r#"{
          "network": { "world_server_port": 8185, "realm_id": 2 },
          "runtime": { "player_limit": 250 }
        }"#,
    )
    .unwrap();
    fs::write(
        overlay_dir.join("10-first.json"),
        r#"{ "network": { "world_server_port": 8285, "instance_server_port": 8286 } }"#,
    )
    .unwrap();
    fs::write(
        overlay_dir.join("20-second.json"),
        r#"{ "network": { "world_server_port": 8385 }, "runtime": { "map_update_threads": 4 } }"#,
    )
    .unwrap();

    let env_map: HashMap<&str, &str> = HashMap::from([
        ("TC_WORLD_SERVER_PORT", "8485"),
        ("TC_BIND_IP", "127.0.0.1"),
    ]);

    let (validated, report) = load_and_validate_json_config_with_env(
        JsonServerKind::World,
        &primary,
        Some(&overlay_dir),
        |key| env_map.get(key).map(|v| (*v).to_owned()),
    )
    .expect("merged world JSON config must validate");

    assert_eq!(report.loaded_files.len(), 2);
    assert!(report.loaded_files[0].ends_with("10-first.json"));
    assert!(report.loaded_files[1].ends_with("20-second.json"));
    assert_eq!(report.overridden_keys, vec!["BindIP", "WorldServerPort"]);

    match validated {
        ValidatedJsonConfig::World(cfg) => {
            assert_eq!(cfg.network.bind.bind_ip, "127.0.0.1"); // TC_BIND_IP
            assert_eq!(cfg.network.world_server_port, 8485); // TC_WORLD_SERVER_PORT
            assert_eq!(cfg.network.instance_server_port, 8286); // 10-first.json
            assert_eq!(cfg.network.realm_id, 2); // primary
            assert_eq!(cfg.runtime.player_limit, 250); // primary
            assert_eq!(cfg.runtime.player_save_interval_ms, 900_000); // default
            assert_eq!(cfg.runtime.map_update_threads, 4); // 20-second.json
        }
        ValidatedJsonConfig::Bnet(_) => panic!("expected world config"),
    }

    // Verify load_config_with_fallbacks publishes validated JSON keys to global ConfigMgr consumers.
    let primary_str = primary.to_string_lossy().to_string();
    let overlay_str = overlay_dir.to_string_lossy().to_string();
    let published = load_config_with_fallbacks(&[primary_str.as_str()], &overlay_str)
        .expect("load_config_with_fallbacks must accept .json");
    assert_eq!(published.loaded_files.len(), 2);
    assert_eq!(
        wow_config::get_value_default::<u16>("WorldServerPort", 0),
        8385
    );
    assert_eq!(
        wow_config::get_value_default::<u16>("InstanceServerPort", 0),
        8286
    );
    assert_eq!(wow_config::get_value_default::<u32>("RealmID", 0), 2);
    assert_eq!(
        wow_config::get_value_default::<u32>("MapUpdate.Threads", 0),
        4
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rejects_unknown_fields_wrong_types_out_of_range_malformed_json_and_bad_env_with_precise_paths() {
    // 1. Unknown field rejected with secret-free JSON Pointer path.
    let unknown = validate_json_value(
        JsonServerKind::World,
        &json!({ "network": { "mystery_key": 123 } }),
    )
    .unwrap_err();
    let issues = unknown.issues();
    assert!(!issues.is_empty());
    assert!(issues.iter().any(|i| i.path == "/network"));

    // 2. Wrong type rejected at exact field pointer.
    let wrong_type = validate_json_value(
        JsonServerKind::Bnet,
        &json!({ "network": { "battlenet_port": "not-a-number" } }),
    )
    .unwrap_err();
    assert!(
        wrong_type
            .issues()
            .iter()
            .any(|i| i.path == "/network/battlenet_port")
    );

    // 3. Out-of-range port (0) and player_limit (-2) and empty bind_ip rejected.
    let bad_range = validate_json_value(
        JsonServerKind::World,
        &json!({
            "network": { "bind_ip": "", "world_server_port": 0 },
            "runtime": { "player_limit": -2 }
        }),
    )
    .unwrap_err();
    let paths: Vec<String> = bad_range.issues().into_iter().map(|i| i.path).collect();
    assert!(paths.iter().any(|p| p == "/network/bind_ip"));
    assert!(paths.iter().any(|p| p == "/network/world_server_port"));
    assert!(paths.iter().any(|p| p == "/runtime/player_limit"));

    // 4. Malformed JSON and invalid TC_* env override rejected cleanly.
    let dir = temp_test_dir("negatives");
    let bad_json = dir.join("bad.json");
    fs::write(&bad_json, "{ not valid json").unwrap();
    assert!(matches!(
        load_and_validate_json_config_with_env(JsonServerKind::World, &bad_json, None, |_| None),
        Err(JsonConfigError::MalformedJson { .. })
    ));

    let valid_json = dir.join("ok.json");
    fs::write(&valid_json, "{}").unwrap();
    let bad_env =
        load_and_validate_json_config_with_env(JsonServerKind::Bnet, &valid_json, None, |key| {
            (key == "TC_BATTLENET_PORT").then(|| "oops".to_owned())
        })
        .unwrap_err();
    assert!(matches!(
        bad_env,
        JsonConfigError::InvalidEnvOverride { ref env_key, ref path, .. }
            if env_key == "TC_BATTLENET_PORT" && path == "/network/battlenet_port"
    ));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_validator_supports_human_json_and_schema_drift_modes() {
    let bin = env!("CARGO_BIN_EXE_wow-config-validate");
    let root = repo_root();

    // Schema drift check passes.
    let drift_ok = Command::new(bin)
        .args(["--check-schemas"])
        .arg(root.join("schemas"))
        .args(["--format", "json"])
        .output()
        .expect("run wow-config-validate --check-schemas");
    assert!(drift_ok.status.success());
    let report: serde_json::Value = serde_json::from_slice(&drift_ok.stdout).unwrap();
    assert_eq!(report["ok"], true);

    // Valid example config passes in JSON mode.
    let valid_ok = Command::new(bin)
        .args(["--kind", "world", "--config"])
        .arg(root.join("configs/worldserver.example.json"))
        .args(["--format", "json"])
        .output()
        .expect("run wow-config-validate on example");
    assert!(valid_ok.status.success());
    let report: serde_json::Value = serde_json::from_slice(&valid_ok.stdout).unwrap();
    assert_eq!(report["ok"], true);

    // Invalid config returns non-zero with structured secret-free issues.
    let dir = temp_test_dir("cli_invalid");
    let bad = dir.join("worldserver.json");
    fs::write(&bad, r#"{ "network": { "world_server_port": 0 } }"#).unwrap();
    let invalid = Command::new(bin)
        .args(["--kind", "world", "--config"])
        .arg(&bad)
        .args(["--format", "json"])
        .output()
        .expect("run wow-config-validate on invalid file");
    assert!(!invalid.status.success());
    let report: serde_json::Value = serde_json::from_slice(&invalid.stdout).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["issues"][0]["path"], "/network/world_server_port");

    let _ = fs::remove_dir_all(&dir);
}
