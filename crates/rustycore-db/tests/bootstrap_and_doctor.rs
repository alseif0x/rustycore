use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use sha2::{Digest, Sha256};

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_rustycore-db"))
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("repo root")
}

fn sha256_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn write_fixture_file(dir: &Path, name: &str, content: &str) -> (PathBuf, u64, String) {
    let path = dir.join(name);
    fs::write(&path, content).expect("write fixture");
    let bytes = content.as_bytes();
    (path, bytes.len() as u64, sha256_bytes(bytes))
}

#[test]
fn bootstrap_plan_and_verify_cache_offline_success_and_failure() {
    let root = repo_root();

    // 1. Checked-in manifest plan succeeds offline with pinned TDB343.24081 metadata.
    let plan = Command::new(bin())
        .current_dir(&root)
        .args(["bootstrap", "--plan", "--json"])
        .output()
        .expect("run bootstrap --plan");
    assert_eq!(plan.status.code(), Some(0));
    let plan_json: Value = serde_json::from_slice(&plan.stdout).expect("valid plan json");
    assert_eq!(plan_json["baseline_id"], "TDB343.24081");
    assert_eq!(plan_json["mutated"], false);
    assert_eq!(
        plan_json["artifacts"][0]["expected_sha256"],
        "147c053d35d06b73af1d91c3053d0f199a7f583c138b414f459fb4a362b8765e"
    );

    // 2. Fixture offline cache verification: verified -> corrupt checksum -> missing.
    let tmp = std::env::temp_dir().join(format!(
        "rustycore_db_bootstrap_cli_test_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    let cache_dir = tmp.join("cache");
    fs::create_dir_all(&cache_dir).unwrap();

    let (fixture_path, size, sha) = write_fixture_file(&cache_dir, "auth.sql", "SELECT 1;\n");
    let baseline_manifest = tmp.join("baseline-manifest.toml");
    fs::write(
        &baseline_manifest,
        format!(
            r#"format = 1
baseline_id = "FIXTURE.1"
expected_world_version = "TDB 343.24081"
expected_cache_id = 24081
provenance = "test fixture"
license = "GPL-2.0-only"
release_page = "https://example.invalid/release"

[[artifacts]]
id = "auth_fixture"
filename = "auth.sql"
url = "https://example.invalid/auth.sql"
size_bytes = {size}
sha256 = "{sha}"
databases = ["auth"]
description = "fixture auth sql"
"#
        ),
    )
    .unwrap();

    let ok = Command::new(bin())
        .args([
            "bootstrap",
            "--verify-cache",
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run verify-cache");
    assert_eq!(ok.status.code(), Some(0));
    let ok_json: Value = serde_json::from_slice(&ok.stdout).unwrap();
    assert_eq!(ok_json["compatible"], true);
    assert_eq!(ok_json["artifacts"][0]["status"], "verified");

    // Corrupt same-size byte -> checksum_mismatch, exit 3.
    fs::write(&fixture_path, "SELECT 2;\n").unwrap();
    let bad_sha = Command::new(bin())
        .args([
            "bootstrap",
            "--verify-cache",
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run verify-cache corrupt");
    assert_eq!(bad_sha.status.code(), Some(3));
    let bad_sha_json: Value = serde_json::from_slice(&bad_sha.stdout).unwrap();
    assert_eq!(bad_sha_json["compatible"], false);
    assert_eq!(bad_sha_json["artifacts"][0]["status"], "checksum_mismatch");

    // Remove file -> missing, exit 3.
    fs::remove_file(&fixture_path).unwrap();
    let missing = Command::new(bin())
        .args([
            "bootstrap",
            "--verify-cache",
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run verify-cache missing");
    assert_eq!(missing.status.code(), Some(3));
    let missing_json: Value = serde_json::from_slice(&missing.stdout).unwrap();
    assert_eq!(missing_json["artifacts"][0]["status"], "missing");

    // --apply without --offline fails usage (exit 2).
    let no_offline = Command::new(bin())
        .args([
            "bootstrap",
            "--apply",
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run apply without offline");
    assert_eq!(no_offline.status.code(), Some(2));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn bootstrap_and_doctor_e2e_against_disposable_mariadb() {
    let Ok(socket) = std::env::var("RUSTYCORE_BOOTSTRAP_MARIADB_SOCKET") else {
        eprintln!("skipping disposable MariaDB e2e test (set RUSTYCORE_BOOTSTRAP_MARIADB_SOCKET)");
        return;
    };
    let user = std::env::var("USER").unwrap_or_else(|_| "root".to_owned());

    let tmp =
        std::env::temp_dir().join(format!("rustycore_db_bootstrap_e2e_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let cache_dir = tmp.join("cache");
    let mig_dir = tmp.join("migrations");
    fs::create_dir_all(&cache_dir).unwrap();
    fs::create_dir_all(&mig_dir).unwrap();

    // Create 4 minimal baseline SQL fixtures matching manifest marker tables + auth.realmlist.
    let auth_sql = r#"
CREATE TABLE battlenet_accounts (id INT UNSIGNED PRIMARY KEY);
CREATE TABLE realmlist (
  id INT UNSIGNED PRIMARY KEY,
  name VARCHAR(64) NOT NULL,
  address VARCHAR(255) NOT NULL,
  localAddress VARCHAR(255) NOT NULL,
  localSubnetMask VARCHAR(255) NOT NULL,
  port SMALLINT UNSIGNED NOT NULL,
  flag TINYINT UNSIGNED NOT NULL
);
INSERT INTO realmlist VALUES (1, 'Disposable QA', '127.0.0.1', '127.0.0.1', '255.255.255.0', 8085, 0);
"#;
    let chars_sql = "CREATE TABLE characters (guid BIGINT UNSIGNED PRIMARY KEY);\n";
    let world_sql = r#"
CREATE TABLE version (
  db_version VARCHAR(120) NOT NULL,
  cache_id INT NOT NULL
);
INSERT INTO version VALUES ('TDB 343.24081', 24081);
"#;
    let hotfixes_sql = "CREATE TABLE hotfix_blob (TableHash INT UNSIGNED PRIMARY KEY);\n";

    let (_, auth_size, auth_sha) = write_fixture_file(&cache_dir, "auth.sql", auth_sql);
    let (_, chars_size, chars_sha) = write_fixture_file(&cache_dir, "characters.sql", chars_sql);
    let (_, world_size, world_sha) = write_fixture_file(&cache_dir, "world.sql", world_sql);
    let (_, hotfix_size, hotfix_sha) = write_fixture_file(&cache_dir, "hotfixes.sql", hotfixes_sql);

    let baseline_manifest = tmp.join("baseline-manifest.toml");
    fs::write(
        &baseline_manifest,
        format!(
            r#"format = 1
baseline_id = "TDB343.24081-fixture"
expected_world_version = "TDB 343.24081"
expected_cache_id = 24081
provenance = "disposable test fixture"
license = "GPL-2.0-only"
release_page = "https://example.invalid/fixture"

[[artifacts]]
id = "auth"
filename = "auth.sql"
url = "file:///fixture/auth.sql"
size_bytes = {auth_size}
sha256 = "{auth_sha}"
databases = ["auth"]
description = "auth fixture"

[[artifacts]]
id = "characters"
filename = "characters.sql"
url = "file:///fixture/characters.sql"
size_bytes = {chars_size}
sha256 = "{chars_sha}"
databases = ["characters"]
description = "characters fixture"

[[artifacts]]
id = "world"
filename = "world.sql"
url = "file:///fixture/world.sql"
size_bytes = {world_size}
sha256 = "{world_sha}"
databases = ["world"]
description = "world fixture"

[[artifacts]]
id = "hotfixes"
filename = "hotfixes.sql"
url = "file:///fixture/hotfixes.sql"
size_bytes = {hotfix_size}
sha256 = "{hotfix_sha}"
databases = ["hotfixes"]
description = "hotfixes fixture"
"#
        ),
    )
    .unwrap();

    // Migration manifest with 1 active migration on characters.
    let mig1_sql = "CREATE TABLE fixture_mig_one (id INT PRIMARY KEY);\n";
    let (_, _, mig1_sha) = write_fixture_file(&mig_dir, "01_chars.sql", mig1_sql);
    let mig_manifest = mig_dir.join("manifest.toml");
    let manifest_v1 = format!(
        r#"format = 1

[[baselines]]
database = "auth"
marker_table = "battlenet_accounts"

[[baselines]]
database = "characters"
marker_table = "characters"

[[baselines]]
database = "world"
marker_table = "version"
content_version = "TDB 343.24081"
cache_id = 24081

[[baselines]]
database = "hotfixes"
marker_table = "hotfix_blob"

[[migrations]]
component = "core"
database = "characters"
version = "2026.12.01.00"
description = "fixture migration one"
file = "01_chars.sql"
sha256 = "{mig1_sha}"
state = "active"
"#
    );
    fs::write(&mig_manifest, &manifest_v1).unwrap();

    // Config pointing at disposable MariaDB via Unix socket.
    let conf_path = tmp.join("worldserver.conf");
    let fake_secret = "DO_NOT_LEAK_SECRET_TOKEN";
    // Disposable MariaDB uses Unix socket auth (empty password for current user).
    fs::write(
        &conf_path,
        format!(
            r#"[worldserver]
LoginDatabaseInfo = "localhost;{socket};{user};;rc_test_auth"
CharacterDatabaseInfo = "localhost;{socket};{user};;rc_test_characters"
WorldDatabaseInfo = "localhost;{socket};{user};;rc_test_world"
HotfixDatabaseInfo = "localhost;{socket};{user};;rc_test_hotfixes"
"#
        ),
    )
    .unwrap();

    // 1. Fresh DBs do not exist -> doctor reports missing_database (exit 3), zero mutation.
    let doc1 = Command::new(bin())
        .args([
            "doctor",
            "--config",
            conf_path.to_str().unwrap(),
            "--manifest",
            mig_manifest.to_str().unwrap(),
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run doctor on missing dbs");
    assert_eq!(doc1.status.code(), Some(3));
    let doc1_str = String::from_utf8_lossy(&doc1.stdout);
    assert!(!doc1_str.contains(fake_secret));
    let doc1_json: Value = serde_json::from_str(&doc1_str).unwrap();
    assert_eq!(doc1_json["compatible"], false);
    assert_eq!(doc1_json["mutated"], false);
    for db in doc1_json["databases"].as_array().unwrap() {
        assert_eq!(db["state"], "missing_database");
    }

    // 2. Offline bootstrap applies verified SQL + migrations cleanly (exit 0, mutated=true).
    let apply1 = Command::new(bin())
        .args([
            "bootstrap",
            "--apply",
            "--offline",
            "--config",
            conf_path.to_str().unwrap(),
            "--manifest",
            mig_manifest.to_str().unwrap(),
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run bootstrap apply");
    assert_eq!(
        apply1.status.code(),
        Some(0),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&apply1.stdout),
        String::from_utf8_lossy(&apply1.stderr)
    );
    let apply1_json: Value = serde_json::from_slice(&apply1.stdout).unwrap();
    assert_eq!(apply1_json["compatible"], true);
    assert_eq!(apply1_json["mutated"], true);

    // 3. Re-running bootstrap reuses compatible installation without mutating (exit 0, mutated=false).
    let apply2 = Command::new(bin())
        .args([
            "bootstrap",
            "--apply",
            "--offline",
            "--config",
            conf_path.to_str().unwrap(),
            "--manifest",
            mig_manifest.to_str().unwrap(),
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run repeated bootstrap apply");
    assert_eq!(apply2.status.code(), Some(0));
    let apply2_json: Value = serde_json::from_slice(&apply2.stdout).unwrap();
    assert_eq!(apply2_json["compatible"], true);
    assert_eq!(apply2_json["mutated"], false);

    // 4. Doctor now reports all 4 DBs compatible, cache verified, endpoints compatible (exit 0).
    let doc2 = Command::new(bin())
        .args([
            "doctor",
            "--config",
            conf_path.to_str().unwrap(),
            "--manifest",
            mig_manifest.to_str().unwrap(),
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run doctor compatible");
    assert_eq!(doc2.status.code(), Some(0));
    let doc2_json: Value = serde_json::from_slice(&doc2.stdout).unwrap();
    assert_eq!(doc2_json["compatible"], true);
    assert_eq!(doc2_json["endpoints"][0]["compatible"], true);

    // 5. Add a pending migration -> doctor classifies incomplete_migration (exit 3) AND bootstrap refuses silent overwrite!
    let mig2_sql = "CREATE TABLE fixture_mig_two (id INT PRIMARY KEY);\n";
    let (_, _, mig2_sha) = write_fixture_file(&mig_dir, "02_chars.sql", mig2_sql);
    let manifest_v2 = format!(
        r#"{manifest_v1}
[[migrations]]
component = "core"
database = "characters"
version = "2026.12.02.00"
description = "fixture migration two"
file = "02_chars.sql"
sha256 = "{mig2_sha}"
state = "active"
"#
    );
    fs::write(&mig_manifest, &manifest_v2).unwrap();

    let doc3 = Command::new(bin())
        .args([
            "doctor",
            "--config",
            conf_path.to_str().unwrap(),
            "--manifest",
            mig_manifest.to_str().unwrap(),
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run doctor pending migration");
    assert_eq!(doc3.status.code(), Some(3));
    let doc3_json: Value = serde_json::from_slice(&doc3.stdout).unwrap();
    let chars_diag = doc3_json["databases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["database"] == "characters")
        .unwrap();
    assert_eq!(chars_diag["state"], "incomplete_migration");
    assert_eq!(chars_diag["pending_migrations"], 1);

    let refused = Command::new(bin())
        .args([
            "bootstrap",
            "--apply",
            "--offline",
            "--config",
            conf_path.to_str().unwrap(),
            "--manifest",
            mig_manifest.to_str().unwrap(),
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run bootstrap refuse overwrite");
    assert_eq!(refused.status.code(), Some(3));
    let refused_json: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(refused_json["mutated"], false);

    // 6. Explicit --replace-existing succeeds cleanly and brings all migrations current!
    let replaced = Command::new(bin())
        .args([
            "bootstrap",
            "--apply",
            "--offline",
            "--replace-existing",
            "--config",
            conf_path.to_str().unwrap(),
            "--manifest",
            mig_manifest.to_str().unwrap(),
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--cache-dir",
            cache_dir.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run bootstrap replace-existing");
    assert_eq!(replaced.status.code(), Some(0));
    let replaced_json: Value = serde_json::from_slice(&replaced.stdout).unwrap();
    assert_eq!(replaced_json["compatible"], true);
    assert_eq!(replaced_json["mutated"], true);

    // 7. Corrupt world.version baseline -> doctor detects wrong_baseline (exit 3).
    let wrong_manifest = mig_dir.join("manifest_wrong_baseline.toml");
    fs::write(
        &wrong_manifest,
        manifest_v2.replace("TDB 343.24081", "TDB 343.99999"),
    )
    .unwrap();
    let doc4 = Command::new(bin())
        .args([
            "doctor",
            "--config",
            conf_path.to_str().unwrap(),
            "--manifest",
            wrong_manifest.to_str().unwrap(),
            "--baseline-manifest",
            baseline_manifest.to_str().unwrap(),
            "--json",
        ])
        .output()
        .expect("run doctor wrong baseline");
    assert_eq!(doc4.status.code(), Some(3));
    let doc4_json: Value = serde_json::from_slice(&doc4.stdout).unwrap();
    let world_diag = doc4_json["databases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["database"] == "world")
        .unwrap();
    assert_eq!(world_diag["state"], "wrong_baseline");

    let _ = fs::remove_dir_all(&tmp);
}
