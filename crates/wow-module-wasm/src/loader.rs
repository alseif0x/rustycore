// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Operator CLI loader for Core Wasm gameplay modules (#583 M4).
//!
//! Consumed by `world-modules` when built with `--features wasm-modules`.
//! Extracts `--wasm-module <id>=<path>` (plus optional `--wasm-fuel` and
//! `--wasm-memory-bytes`), validates and registers every artifact into the
//! production [`wow_module_api::ModuleRegistry`] before startup, and returns
//! all remaining server arguments untouched.

use std::path::PathBuf;
use std::sync::Arc;

use thiserror::Error;
use tracing::info;
use wow_module_api::{
    ModuleDescriptor, ModuleId, ModuleRegistrationError, ModuleRegistry, ModuleRuntimeHost,
    ModuleVersion,
};

use crate::{WasmExecutionLimits, WasmLoadedModule, WasmModuleError};

/// Parsed `--wasm-module <id>=<path>` operator specification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WasmCliSpec {
    pub id: ModuleId,
    pub version: ModuleVersion,
    pub path: PathBuf,
}

/// Errors returned while parsing or loading operator `--wasm-module` arguments.
#[derive(Debug, Error)]
pub enum WasmCliLoadError {
    #[error("CLI flag {0} requires a value")]
    MissingFlagValue(&'static str),
    #[error("invalid --wasm-module specification {0:?} (expected <module.id>=<path>)")]
    InvalidSpec(String),
    #[error("invalid Wasm module id in {spec:?}: {source}")]
    InvalidModuleId {
        spec: String,
        #[source]
        source: ModuleRegistrationError,
    },
    #[error("invalid numeric value for {flag}: {value:?}")]
    InvalidLimit { flag: &'static str, value: String },
    #[error("failed to read Wasm artifact {path:?} for module {id}: {source}")]
    ReadArtifact {
        id: String,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to load Wasm module {id} from {path:?}: {source}")]
    LoadModule {
        id: String,
        path: PathBuf,
        #[source]
        source: WasmModuleError,
    },
    #[error("failed to register Wasm module {id}: {source}")]
    RegisterModule {
        id: String,
        #[source]
        source: ModuleRegistrationError,
    },
}

/// Parse operator Wasm CLI flags out of `args`, preserving all other arguments in order.
///
/// Supported flags:
/// - `--wasm-module <id>=<path>` / `--wasm-module=<id>=<path>` (repeatable)
/// - `--wasm-fuel <u64>` / `--wasm-fuel=<u64>`
/// - `--wasm-memory-bytes <usize>` / `--wasm-memory-bytes=<usize>`
pub fn parse_wasm_cli_args(
    args: Vec<String>,
) -> Result<(Vec<String>, Vec<WasmCliSpec>, WasmExecutionLimits), WasmCliLoadError> {
    let mut passthrough = Vec::with_capacity(args.len());
    let mut specs = Vec::new();
    let mut limits = WasmExecutionLimits::default();
    let mut iter = args.into_iter();

    while let Some(arg) = iter.next() {
        if arg == "--wasm-module" {
            let value = iter
                .next()
                .ok_or(WasmCliLoadError::MissingFlagValue("--wasm-module"))?;
            specs.push(parse_spec(&value)?);
        } else if let Some(value) = arg.strip_prefix("--wasm-module=") {
            specs.push(parse_spec(value)?);
        } else if arg == "--wasm-fuel" {
            let value = iter
                .next()
                .ok_or(WasmCliLoadError::MissingFlagValue("--wasm-fuel"))?;
            limits.fuel_per_call = parse_nonzero_u64("--wasm-fuel", &value)?;
        } else if let Some(value) = arg.strip_prefix("--wasm-fuel=") {
            limits.fuel_per_call = parse_nonzero_u64("--wasm-fuel", value)?;
        } else if arg == "--wasm-memory-bytes" {
            let value = iter
                .next()
                .ok_or(WasmCliLoadError::MissingFlagValue("--wasm-memory-bytes"))?;
            limits.max_memory_bytes = parse_nonzero_usize("--wasm-memory-bytes", &value)?;
        } else if let Some(value) = arg.strip_prefix("--wasm-memory-bytes=") {
            limits.max_memory_bytes = parse_nonzero_usize("--wasm-memory-bytes", value)?;
        } else {
            passthrough.push(arg);
        }
    }

    Ok((passthrough, specs, limits))
}

/// Extract `--wasm-module` flags from `args`, validate and register every Wasm
/// guest into `registry` before startup, and return remaining server arguments.
pub fn extract_and_load_cli_modules(
    args: Vec<String>,
    registry: &mut ModuleRegistry,
) -> Result<Vec<String>, WasmCliLoadError> {
    let (passthrough, specs, limits) = parse_wasm_cli_args(args)?;
    if specs.is_empty() {
        return Ok(passthrough);
    }

    let runtime = Arc::new(ModuleRuntimeHost::new());
    for spec in specs {
        let id_str = spec.id.as_str().to_owned();
        let bytes = std::fs::read(&spec.path).map_err(|source| WasmCliLoadError::ReadArtifact {
            id: id_str.clone(),
            path: spec.path.clone(),
            source,
        })?;
        let descriptor =
            ModuleDescriptor::new(&id_str, spec.version, &id_str).map_err(|source| {
                WasmCliLoadError::RegisterModule {
                    id: id_str.clone(),
                    source,
                }
            })?;
        let loaded = WasmLoadedModule::load(descriptor, &bytes, Arc::clone(&runtime), limits)
            .map_err(|source| WasmCliLoadError::LoadModule {
                id: id_str.clone(),
                path: spec.path.clone(),
                source,
            })?;
        let caps = loaded.capabilities().bits();
        loaded
            .register_into(registry)
            .map_err(|source| WasmCliLoadError::RegisterModule {
                id: id_str.clone(),
                source,
            })?;
        info!(
            module_id = %id_str,
            path = %spec.path.display(),
            capabilities = format_args!("0x{caps:02x}"),
            fuel_per_call = limits.fuel_per_call,
            max_memory_bytes = limits.max_memory_bytes,
            "Loaded operator Core Wasm module into production ModuleRegistry"
        );
    }

    Ok(passthrough)
}

fn parse_spec(raw: &str) -> Result<WasmCliSpec, WasmCliLoadError> {
    let Some((id_part, path_part)) = raw.split_once('=') else {
        return Err(WasmCliLoadError::InvalidSpec(raw.to_owned()));
    };
    if id_part.is_empty() || path_part.is_empty() {
        return Err(WasmCliLoadError::InvalidSpec(raw.to_owned()));
    }
    let id = ModuleId::new(id_part).map_err(|source| WasmCliLoadError::InvalidModuleId {
        spec: raw.to_owned(),
        source,
    })?;
    Ok(WasmCliSpec {
        id,
        version: ModuleVersion {
            major: 1,
            minor: 0,
            patch: 0,
        },
        path: PathBuf::from(path_part),
    })
}

fn parse_nonzero_u64(flag: &'static str, raw: &str) -> Result<u64, WasmCliLoadError> {
    match raw.parse::<u64>() {
        Ok(value) if value > 0 => Ok(value),
        _ => Err(WasmCliLoadError::InvalidLimit {
            flag,
            value: raw.to_owned(),
        }),
    }
}

fn parse_nonzero_usize(flag: &'static str, raw: &str) -> Result<usize, WasmCliLoadError> {
    match raw.parse::<usize>() {
        Ok(value) if value > 0 => Ok(value),
        _ => Err(WasmCliLoadError::InvalidLimit {
            flag,
            value: raw.to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_module_api::{
        HookFamily, ModuleHooks, PlayerLoginSnapshot, XpGainSnapshot, XpGainSource,
        XpPolicyContribution, XpPolicyModule,
    };

    // FlatBonus(40) => (2 << 32) | 40 = 8589934632
    const VALID_WAT: &str = r#"
        (module
            (import "rustycore" "host_emit_self_message" (func $emit (param i32 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 0) "Hello from CLI Wasm!")
            (func (export "rustycore_abi_version") (result i32) (i32.const 1))
            (func (export "rustycore_capabilities") (result i32) (i32.const 3))
            (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64)
                (i64.const 8589934632))
            (func (export "rustycore_on_player_login") (param i64 i32 i32 i32) (result i32)
                (drop (call $emit (i32.const 0) (i32.const 20)))
                (i32.const 0))
        )
    "#;

    struct DummyNativeXp;
    impl XpPolicyModule for DummyNativeXp {
        fn on_xp_gain(&self, _snapshot: &XpGainSnapshot) -> XpPolicyContribution {
            XpPolicyContribution::FlatBonus(10)
        }
    }

    fn write_temp_wat(name: &str, body: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rustycore-wasm-loader-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        let path = dir.join(name);
        std::fs::write(&path, body.as_bytes()).expect("write wat fixture");
        path
    }

    #[test]
    fn parse_cli_args_preserves_unrelated_server_flags() {
        let args = vec![
            "--config-dir".to_owned(),
            "/etc/qa".to_owned(),
            "--wasm-module".to_owned(),
            "demo.xp=/tmp/a.wasm".to_owned(),
            "--wasm-fuel=12345".to_owned(),
            "--wasm-memory-bytes".to_owned(),
            "2097152".to_owned(),
            "--extra-flag".to_owned(),
        ];

        let (passthrough, specs, limits) = parse_wasm_cli_args(args).expect("parse ok");
        assert_eq!(passthrough, vec!["--config-dir", "/etc/qa", "--extra-flag"]);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id.as_str(), "demo.xp");
        assert_eq!(specs[0].path, PathBuf::from("/tmp/a.wasm"));
        assert_eq!(limits.fuel_per_call, 12_345);
        assert_eq!(limits.max_memory_bytes, 2_097_152);
    }

    #[test]
    fn parse_cli_args_rejects_malformed_specs_and_zero_limits() {
        assert!(matches!(
            parse_wasm_cli_args(vec!["--wasm-module".to_owned()]),
            Err(WasmCliLoadError::MissingFlagValue("--wasm-module"))
        ));
        assert!(matches!(
            parse_wasm_cli_args(vec!["--wasm-module=missing_equals".to_owned()]),
            Err(WasmCliLoadError::InvalidSpec(_))
        ));
        assert!(matches!(
            parse_wasm_cli_args(vec!["--wasm-module=BAD_ID=/tmp/x.wasm".to_owned()]),
            Err(WasmCliLoadError::InvalidModuleId { .. })
        ));
        assert!(matches!(
            parse_wasm_cli_args(vec!["--wasm-fuel=0".to_owned()]),
            Err(WasmCliLoadError::InvalidLimit {
                flag: "--wasm-fuel",
                ..
            })
        ));
    }

    #[test]
    fn extract_and_load_registers_wasm_into_production_registry_and_rejects_duplicate_native_id() {
        let wat_path = write_temp_wat("valid_cli_guest.wat", VALID_WAT);
        let mut registry = ModuleRegistry::new();
        registry
            .register_module(
                ModuleDescriptor::new(
                    "native.xp",
                    ModuleVersion {
                        major: 1,
                        minor: 0,
                        patch: 0,
                    },
                    "Native XP",
                )
                .expect("descriptor"),
                ModuleHooks::new().xp_policy(Arc::new(DummyNativeXp)),
            )
            .expect("register native module");

        let passthrough = extract_and_load_cli_modules(
            vec![
                "--config-dir".to_owned(),
                "/etc/qa".to_owned(),
                format!("--wasm-module=wasm.xp={}", wat_path.display()),
            ],
            &mut registry,
        )
        .expect("load valid cli wasm");

        assert_eq!(passthrough, vec!["--config-dir", "/etc/qa"]);
        assert!(registry.handles(HookFamily::XpPolicy));
        assert!(registry.handles(HookFamily::PlayerLogin));

        let xp_res = registry
            .dispatch_xp_gain_policy(&XpGainSnapshot {
                player_guid: wow_module_api::ObjectGuid::create_player(1, 7),
                level: 10,
                base_xp: 100,
                source: XpGainSource::Quest,
            })
            .expect("xp policy dispatch");
        // Native +10 plus Wasm +40 = 150.
        assert_eq!(xp_res.final_xp, 150);

        let login_res = registry
            .dispatch_player_login(&PlayerLoginSnapshot {
                guid: wow_module_api::ObjectGuid::create_player(1, 7),
                name: "Tester".to_owned(),
                race: 1,
                class: 2,
                level: 10,
                map_id: 0,
                first_login: true,
            })
            .expect("player login dispatch");
        assert_eq!(login_res.iter().count(), 1);

        // Duplicate ModuleId against already-registered native module must fail before startup.
        let dup = extract_and_load_cli_modules(
            vec![format!("--wasm-module=native.xp={}", wat_path.display())],
            &mut registry,
        );
        assert!(matches!(dup, Err(WasmCliLoadError::RegisterModule { .. })));

        let _ = std::fs::remove_file(wat_path);
    }
}
