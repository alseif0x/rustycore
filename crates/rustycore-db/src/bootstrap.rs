// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Reproducible baseline bootstrap verification and environment doctor (#255).
//!
//! Reuses `wow_database::migration` as the single schema/migration authority:
//! - Reads pinned baseline artifacts from `database/baseline-manifest.toml`
//!   (exact URL, byte size, and SHA-256; never falls back to unpinned latest).
//! - Verifies offline caches strictly before import.
//! - Refuses to silently re-import or overwrite existing databases; destructive
//!   replacement requires explicit `--replace-existing`.
//! - `rustycore-db doctor` inspects connectivity, logical DB existence, baseline
//!   compatibility, pending migrations, optional cache status, and realm
//!   endpoints without leaking credentials.

use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::{
    MySqlPool,
    mysql::{MySqlConnectOptions, MySqlSslMode},
};
use wow_config::DatabaseInfo;
use wow_database::migration::{
    DatabaseKind, MigrationManifest, MigrationStatus, ModuleSchema, inspect_database_for_admin,
    migrate_database,
};

use crate::endpoints::{RealmEndpointReport, RealmEndpointRow, diagnose_realm_endpoint};
use crate::{
    DEFAULT_CONFIG, DEFAULT_LOCK, DEFAULT_MANIFEST, EXIT_INCOMPATIBLE, EXIT_OK, EXIT_OPERATIONAL,
    EXIT_USAGE, database_info, load_module_schema,
};

pub(crate) const DEFAULT_BASELINE_MANIFEST: &str = "database/baseline-manifest.toml";

/// Source-controlled baseline artifact manifest (`database/baseline-manifest.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct BaselineManifest {
    pub(crate) format: u32,
    pub(crate) baseline_id: String,
    pub(crate) expected_world_version: String,
    pub(crate) expected_cache_id: u32,
    pub(crate) provenance: String,
    pub(crate) license: String,
    pub(crate) release_page: String,
    pub(crate) artifacts: Vec<PinnedBaselineArtifact>,
}

/// One pinned baseline file with exact byte size and SHA-256 digest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PinnedBaselineArtifact {
    pub(crate) id: String,
    pub(crate) filename: String,
    pub(crate) url: String,
    pub(crate) size_bytes: u64,
    pub(crate) sha256: String,
    pub(crate) databases: Vec<String>,
    pub(crate) description: String,
}

impl BaselineManifest {
    pub(crate) fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("cannot read baseline manifest {}", path.display()))?;
        let manifest: Self = toml::from_str(&text)
            .with_context(|| format!("invalid baseline manifest {}", path.display()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        if self.format != 1 {
            bail!("unsupported baseline manifest format {}", self.format);
        }
        if self.baseline_id.trim().is_empty() || self.artifacts.is_empty() {
            bail!("baseline manifest must declare baseline_id and at least one pinned artifact");
        }
        for artifact in &self.artifacts {
            if artifact.filename.trim().is_empty()
                || artifact.filename.contains('/')
                || artifact.filename.contains('\\')
                || artifact.filename.contains("..")
            {
                bail!("invalid baseline artifact filename {:?}", artifact.filename);
            }
            if !artifact.url.starts_with("https://") && !artifact.url.starts_with("file://") {
                bail!(
                    "baseline artifact {:?} must pin an immutable https:// (or fixture file://) origin",
                    artifact.id
                );
            }
            if artifact.size_bytes == 0 {
                bail!(
                    "baseline artifact {:?} must declare exact non-zero size_bytes",
                    artifact.id
                );
            }
            let sha = artifact.sha256.as_str();
            if sha.len() != 64
                || !sha
                    .chars()
                    .all(|c| c.is_ascii_digit() || matches!(c, 'a'..='f'))
            {
                bail!(
                    "baseline artifact {:?} must declare a 64-character lowercase hex sha256",
                    artifact.id
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CacheArtifactStatus {
    Verified,
    Missing,
    SizeMismatch,
    ChecksumMismatch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct CacheArtifactReport {
    pub(crate) id: String,
    pub(crate) filename: String,
    pub(crate) expected_size_bytes: u64,
    pub(crate) actual_size_bytes: Option<u64>,
    pub(crate) expected_sha256: String,
    pub(crate) actual_sha256: Option<String>,
    pub(crate) status: CacheArtifactStatus,
    pub(crate) diagnostic: Option<String>,
}

/// Strictly verify one pinned artifact inside `cache_dir` against exact size and SHA-256.
pub(crate) fn verify_cached_artifact(
    cache_dir: &Path,
    artifact: &PinnedBaselineArtifact,
) -> Result<CacheArtifactReport> {
    let path = cache_dir.join(&artifact.filename);
    let metadata = match fs::metadata(&path) {
        Ok(meta) if meta.is_file() => meta,
        Ok(_) => {
            return Ok(CacheArtifactReport {
                id: artifact.id.clone(),
                filename: artifact.filename.clone(),
                expected_size_bytes: artifact.size_bytes,
                actual_size_bytes: None,
                expected_sha256: artifact.sha256.clone(),
                actual_sha256: None,
                status: CacheArtifactStatus::Missing,
                diagnostic: Some(format!("{} is not a regular file", path.display())),
            });
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Ok(CacheArtifactReport {
                id: artifact.id.clone(),
                filename: artifact.filename.clone(),
                expected_size_bytes: artifact.size_bytes,
                actual_size_bytes: None,
                expected_sha256: artifact.sha256.clone(),
                actual_sha256: None,
                status: CacheArtifactStatus::Missing,
                diagnostic: Some(format!(
                    "cached artifact missing at {}; download {} or populate the offline cache",
                    path.display(),
                    artifact.url
                )),
            });
        }
        Err(err) => return Err(err).with_context(|| format!("cannot stat {}", path.display())),
    };

    let actual_size = metadata.len();
    if actual_size != artifact.size_bytes {
        return Ok(CacheArtifactReport {
            id: artifact.id.clone(),
            filename: artifact.filename.clone(),
            expected_size_bytes: artifact.size_bytes,
            actual_size_bytes: Some(actual_size),
            expected_sha256: artifact.sha256.clone(),
            actual_sha256: None,
            status: CacheArtifactStatus::SizeMismatch,
            diagnostic: Some(format!(
                "size mismatch for {}: expected {} bytes, got {} bytes",
                artifact.filename, artifact.size_bytes, actual_size
            )),
        });
    }

    let actual_sha256 = sha256_file(&path)?;
    if actual_sha256 != artifact.sha256 {
        return Ok(CacheArtifactReport {
            id: artifact.id.clone(),
            filename: artifact.filename.clone(),
            expected_size_bytes: artifact.size_bytes,
            actual_size_bytes: Some(actual_size),
            expected_sha256: artifact.sha256.clone(),
            actual_sha256: Some(actual_sha256.clone()),
            status: CacheArtifactStatus::ChecksumMismatch,
            diagnostic: Some(format!(
                "SHA-256 mismatch for {}: expected {}, got {}",
                artifact.filename, artifact.sha256, actual_sha256
            )),
        });
    }

    Ok(CacheArtifactReport {
        id: artifact.id.clone(),
        filename: artifact.filename.clone(),
        expected_size_bytes: artifact.size_bytes,
        actual_size_bytes: Some(actual_size),
        expected_sha256: artifact.sha256.clone(),
        actual_sha256: Some(actual_sha256),
        status: CacheArtifactStatus::Verified,
        diagnostic: None,
    })
}

fn sha256_file(path: &Path) -> Result<String> {
    let file = File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let mut reader = BufReader::new(file);
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let read = reader
            .read(&mut buf)
            .with_context(|| format!("cannot read {}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buf[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DatabaseDiagnosisState {
    Compatible,
    MissingDatabase,
    WrongBaseline,
    IncompleteMigration,
    ConnectivityError,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct DoctorDatabaseReport {
    pub(crate) database: &'static str,
    pub(crate) schema_name: String,
    pub(crate) host: String,
    pub(crate) port_or_socket: String,
    pub(crate) remote_target: bool,
    pub(crate) state: DatabaseDiagnosisState,
    pub(crate) pending_migrations: usize,
    pub(crate) problems: Vec<String>,
}

#[derive(Debug, Serialize)]
struct DoctorOutput {
    command: &'static str,
    compatible: bool,
    mutated: bool,
    baseline_id: String,
    remote_import_notice: Option<String>,
    databases: Vec<DoctorDatabaseReport>,
    cache: Option<Vec<CacheArtifactReport>>,
    endpoints: Option<Vec<RealmEndpointReport>>,
}

#[derive(Debug, Serialize)]
struct BootstrapOutput {
    command: &'static str,
    compatible: bool,
    mutated: bool,
    baseline_id: String,
    release_page: String,
    provenance: String,
    license: String,
    cache_dir: Option<String>,
    artifacts: Vec<CacheArtifactReport>,
    databases: Vec<DoctorDatabaseReport>,
    problems: Vec<String>,
}

fn is_remote_host(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.eq_ignore_ascii_case("localhost") || trimmed.is_empty() || trimmed == "." {
        return false;
    }
    match trimmed.parse::<IpAddr>() {
        Ok(ip) => !ip.is_loopback(),
        Err(_) => true,
    }
}

fn is_unix_socket_target(port_or_socket: &str) -> bool {
    !port_or_socket
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_digit())
}

fn connect_options_without_db(info: &DatabaseInfo) -> MySqlConnectOptions {
    let mut opts = MySqlConnectOptions::new()
        .username(&info.username)
        .charset("utf8mb4")
        .ssl_mode(if info.ssl {
            MySqlSslMode::Required
        } else {
            MySqlSslMode::Disabled
        });
    if !info.password.is_empty() {
        opts = opts.password(&info.password);
    }
    if is_unix_socket_target(&info.port_or_socket) {
        opts = opts.socket(&info.port_or_socket);
    } else {
        let port = info.port_or_socket.parse::<u16>().unwrap_or(3306);
        opts = opts.host(&info.host).port(port);
    }
    opts
}

async fn schema_exists(info: &DatabaseInfo) -> Result<bool, String> {
    let pool = MySqlPool::connect_with(connect_options_without_db(info))
        .await
        .map_err(|err| {
            format!(
                "cannot connect to MariaDB at {}:{}: {err}",
                info.host, info.port_or_socket
            )
        })?;
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM information_schema.schemata WHERE schema_name = ?",
    )
    .bind(&info.database)
    .fetch_one(&pool)
    .await
    .map_err(|err| format!("failed to query information_schema.schemata: {err}"))?;
    pool.close().await;
    Ok(count > 0)
}

async fn diagnose_one_database(
    manifest: &MigrationManifest,
    database: DatabaseKind,
) -> DoctorDatabaseReport {
    let info = database_info(database);
    let remote_target = is_remote_host(&info.host);

    match schema_exists(&info).await {
        Err(err) => {
            return DoctorDatabaseReport {
                database: database.as_str(),
                schema_name: info.database,
                host: info.host,
                port_or_socket: info.port_or_socket,
                remote_target,
                state: DatabaseDiagnosisState::ConnectivityError,
                pending_migrations: 0,
                problems: vec![err],
            };
        }
        Ok(false) => {
            return DoctorDatabaseReport {
                database: database.as_str(),
                schema_name: info.database.clone(),
                host: info.host,
                port_or_socket: info.port_or_socket,
                remote_target,
                state: DatabaseDiagnosisState::MissingDatabase,
                pending_migrations: 0,
                problems: vec![format!(
                    "database schema {:?} does not exist; run reproducible bootstrap to initialize",
                    info.database
                )],
            };
        }
        Ok(true) => {}
    }

    let inspected = inspect_pool(manifest, database, &info).await;

    match inspected {
        Err(err) => DoctorDatabaseReport {
            database: database.as_str(),
            schema_name: info.database,
            host: info.host,
            port_or_socket: info.port_or_socket,
            remote_target,
            state: DatabaseDiagnosisState::ConnectivityError,
            pending_migrations: 0,
            problems: vec![format!("{err:#}")],
        },
        Ok(report) => {
            let pending = report
                .migrations
                .iter()
                .filter(|m| !matches!(m.status, MigrationStatus::Applied))
                .count();
            let state = if report.compatible {
                DatabaseDiagnosisState::Compatible
            } else if !report.baseline_compatible {
                DatabaseDiagnosisState::WrongBaseline
            } else {
                DatabaseDiagnosisState::IncompleteMigration
            };
            DoctorDatabaseReport {
                database: database.as_str(),
                schema_name: info.database,
                host: info.host,
                port_or_socket: info.port_or_socket,
                remote_target,
                state,
                pending_migrations: pending,
                problems: report.problems,
            }
        }
    }
}

async fn inspect_pool(
    manifest: &MigrationManifest,
    database: DatabaseKind,
    info: &DatabaseInfo,
) -> Result<wow_database::migration::DatabaseReport> {
    let pool =
        MySqlPool::connect_with(connect_options_without_db(info).database(&info.database)).await?;
    let report = inspect_database_for_admin(&pool, manifest, database).await?;
    pool.close().await;
    Ok(report)
}

async fn diagnose_auth_endpoints() -> Option<Vec<RealmEndpointReport>> {
    let info = database_info(DatabaseKind::Auth);
    let pool = MySqlPool::connect_with(connect_options_without_db(&info).database(&info.database))
        .await
        .ok()?;
    let rows: Vec<(u32, String, String, String, String, u16, u8)> = sqlx::query_as(
        "SELECT id, name, address, localAddress, localSubnetMask, port, flag
         FROM realmlist
         ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .ok()?;
    pool.close().await;
    Some(
        rows.into_iter()
            .map(
                |(id, name, address, local_address, local_subnet_mask, port, flag)| {
                    diagnose_realm_endpoint(&RealmEndpointRow {
                        id,
                        name,
                        address,
                        local_address,
                        local_subnet_mask,
                        port,
                        flag,
                    })
                },
            )
            .collect(),
    )
}

/// Split simple SQL bootstrap statements (skipping line comments and semicolons inside quotes).
fn split_bootstrap_sql(sql: &str) -> Vec<String> {
    let mut statements = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escape = false;

    for line in sql.lines() {
        let trimmed = line.trim();
        if !in_single && !in_double && (trimmed.is_empty() || trimmed.starts_with("--")) {
            continue;
        }
        for ch in line.chars() {
            if escape {
                current.push(ch);
                escape = false;
                continue;
            }
            if ch == '\\' && (in_single || in_double) {
                current.push(ch);
                escape = true;
                continue;
            }
            match ch {
                '\'' if !in_double => {
                    in_single = !in_single;
                    current.push(ch);
                }
                '"' if !in_single => {
                    in_double = !in_double;
                    current.push(ch);
                }
                ';' if !in_single && !in_double => {
                    let stmt = current.trim();
                    if !stmt.is_empty() {
                        statements.push(stmt.to_owned());
                    }
                    current.clear();
                }
                other => current.push(other),
            }
        }
        current.push('\n');
    }
    let tail = current.trim();
    if !tail.is_empty() {
        statements.push(tail.to_owned());
    }
    statements
}

fn extract_7z_sql_files(archive: &Path, extract_dir: &Path) -> Result<Vec<PathBuf>> {
    fs::create_dir_all(extract_dir)
        .with_context(|| format!("cannot create extract directory {}", extract_dir.display()))?;
    let mut last_err = None;
    let mut extracted = false;
    for tool in ["7z", "7zz", "7za"] {
        match Command::new(tool)
            .arg("x")
            .arg("-y")
            .arg(format!("-o{}", extract_dir.display()))
            .arg(archive)
            .output()
        {
            Ok(out) if out.status.success() => {
                extracted = true;
                break;
            }
            Ok(out) => {
                bail!(
                    "{tool} failed extracting {}: {}",
                    archive.display(),
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            Err(err) => last_err = Some(err),
        }
    }
    if !extracted {
        bail!(
            "cannot extract {}: install 7z/p7zip (last error: {:?})",
            archive.display(),
            last_err
        );
    }
    let mut sql_files = Vec::new();
    for entry in fs::read_dir(extract_dir)? {
        let path = entry?.path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
        {
            sql_files.push(path);
        }
    }
    sql_files.sort();
    Ok(sql_files)
}

async fn apply_offline_bootstrap_sql(
    info: &DatabaseInfo,
    sql_path: &Path,
    replace_existing: bool,
) -> Result<()> {
    let sql = fs::read_to_string(sql_path)
        .with_context(|| format!("cannot read baseline SQL {}", sql_path.display()))?;
    let server = MySqlPool::connect_with(connect_options_without_db(info)).await?;
    if replace_existing {
        sqlx::query(&format!("DROP DATABASE IF EXISTS `{}`", info.database))
            .execute(&server)
            .await?;
    }
    sqlx::query(&format!(
        "CREATE DATABASE IF NOT EXISTS `{}` CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci",
        info.database
    ))
    .execute(&server)
    .await?;
    server.close().await;

    let db_pool =
        MySqlPool::connect_with(connect_options_without_db(info).database(&info.database)).await?;
    for stmt in split_bootstrap_sql(&sql) {
        sqlx::query(&stmt)
            .execute(&db_pool)
            .await
            .with_context(|| format!("failed executing SQL from {}", sql_path.display()))?;
    }
    db_pool.close().await;
    Ok(())
}

/// Run `rustycore-db doctor`.
pub(crate) async fn run_doctor(args: Vec<String>) -> Result<u8> {
    let mut json = false;
    let mut config = PathBuf::from(DEFAULT_CONFIG);
    let mut manifest_path = PathBuf::from(DEFAULT_MANIFEST);
    let mut baseline_manifest_path = PathBuf::from(DEFAULT_BASELINE_MANIFEST);
    let mut lock = PathBuf::from(DEFAULT_LOCK);
    let mut cache_dir: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--config" | "--manifest" | "--baseline-manifest" | "--lock" | "--cache-dir" => {
                let opt = args[i].clone();
                i += 1;
                let Some(val) = args.get(i) else {
                    eprintln!("{opt} requires a path");
                    return Ok(EXIT_USAGE);
                };
                match opt.as_str() {
                    "--config" => config = PathBuf::from(val),
                    "--manifest" => manifest_path = PathBuf::from(val),
                    "--baseline-manifest" => baseline_manifest_path = PathBuf::from(val),
                    "--lock" => lock = PathBuf::from(val),
                    _ => cache_dir = Some(PathBuf::from(val)),
                }
            }
            unknown => {
                eprintln!("unknown doctor argument: {unknown}");
                return Ok(EXIT_USAGE);
            }
        }
        i += 1;
    }

    wow_config::load_config(config.to_string_lossy().as_ref())
        .with_context(|| format!("cannot load database config {}", config.display()))?;
    let baseline = BaselineManifest::load(&baseline_manifest_path)?;
    let module_schema = load_module_schema(&lock).unwrap_or_else(|_| ModuleSchema::empty());
    let manifest = MigrationManifest::load(&manifest_path)?.with_module_schema(&module_schema)?;

    let mut db_reports = Vec::new();
    for kind in DatabaseKind::ALL {
        db_reports.push(diagnose_one_database(&manifest, kind).await);
    }

    let any_remote = db_reports.iter().any(|r| r.remote_target);
    let remote_import_notice = any_remote.then(|| {
        "one or more configured databases point to a non-loopback host; full baseline imports transfer ~85 MB compressed (~500+ MB SQL) over the network—prefer local staging or an encrypted channel".to_owned()
    });

    let cache_reports = if let Some(dir) = &cache_dir {
        let mut reports = Vec::new();
        for artifact in &baseline.artifacts {
            reports.push(verify_cached_artifact(dir, artifact)?);
        }
        Some(reports)
    } else {
        None
    };

    let endpoints = if db_reports
        .iter()
        .any(|r| r.database == "auth" && r.state == DatabaseDiagnosisState::Compatible)
    {
        diagnose_auth_endpoints().await
    } else {
        None
    };

    let any_connectivity_err = db_reports
        .iter()
        .any(|r| r.state == DatabaseDiagnosisState::ConnectivityError);
    let dbs_ok = db_reports
        .iter()
        .all(|r| r.state == DatabaseDiagnosisState::Compatible);
    let cache_ok = cache_reports.as_ref().is_none_or(|items| {
        items
            .iter()
            .all(|item| item.status == CacheArtifactStatus::Verified)
    });
    let endpoints_ok = endpoints
        .as_ref()
        .is_none_or(|items| !items.is_empty() && items.iter().all(|item| item.compatible));
    let compatible = dbs_ok && cache_ok && endpoints_ok;

    let output = DoctorOutput {
        command: "doctor",
        compatible,
        mutated: false,
        baseline_id: baseline.baseline_id,
        remote_import_notice,
        databases: db_reports,
        cache: cache_reports,
        endpoints,
    };

    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!(
            "rustycore-db doctor (baseline {}): {}",
            output.baseline_id,
            if output.compatible {
                "compatible"
            } else {
                "action required"
            }
        );
        if let Some(notice) = &output.remote_import_notice {
            println!("  notice: {notice}");
        }
        for db in &output.databases {
            println!(
                "  db {}: schema={} on {}:{} state={:?} pending={}",
                db.database,
                db.schema_name,
                db.host,
                db.port_or_socket,
                db.state,
                db.pending_migrations
            );
            for p in &db.problems {
                println!("    problem: {p}");
            }
        }
        if let Some(items) = &output.cache {
            for item in items {
                println!("  cache {}: {:?}", item.filename, item.status);
                if let Some(diag) = &item.diagnostic {
                    println!("    problem: {diag}");
                }
            }
        }
    }

    if any_connectivity_err {
        Ok(EXIT_OPERATIONAL)
    } else if compatible {
        Ok(EXIT_OK)
    } else {
        Ok(EXIT_INCOMPATIBLE)
    }
}

/// Run `rustycore-db bootstrap`.
pub(crate) async fn run_bootstrap(args: Vec<String>) -> Result<u8> {
    let mut json = false;
    let mut plan_only = false;
    let mut verify_only = false;
    let mut apply = false;
    let mut offline = false;
    let mut replace_existing = false;
    let mut config = PathBuf::from(DEFAULT_CONFIG);
    let mut manifest_path = PathBuf::from(DEFAULT_MANIFEST);
    let mut baseline_manifest_path = PathBuf::from(DEFAULT_BASELINE_MANIFEST);
    let mut cache_dir: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json = true,
            "--plan" => plan_only = true,
            "--verify-cache" => verify_only = true,
            "--apply" => apply = true,
            "--offline" => offline = true,
            "--replace-existing" => replace_existing = true,
            "--config" | "--manifest" | "--baseline-manifest" | "--cache-dir" => {
                let opt = args[i].clone();
                i += 1;
                let Some(val) = args.get(i) else {
                    eprintln!("{opt} requires a path");
                    return Ok(EXIT_USAGE);
                };
                match opt.as_str() {
                    "--config" => config = PathBuf::from(val),
                    "--manifest" => manifest_path = PathBuf::from(val),
                    "--baseline-manifest" => baseline_manifest_path = PathBuf::from(val),
                    _ => cache_dir = Some(PathBuf::from(val)),
                }
            }
            unknown => {
                eprintln!("unknown bootstrap argument: {unknown}");
                return Ok(EXIT_USAGE);
            }
        }
        i += 1;
    }

    let mode_count = u8::from(plan_only) + u8::from(verify_only) + u8::from(apply);
    if mode_count == 0 {
        plan_only = true;
    } else if mode_count > 1 {
        eprintln!("specify only one of --plan, --verify-cache, or --apply");
        return Ok(EXIT_USAGE);
    }

    let baseline = BaselineManifest::load(&baseline_manifest_path)?;

    if plan_only {
        let artifacts = baseline
            .artifacts
            .iter()
            .map(|a| {
                if let Some(dir) = &cache_dir {
                    verify_cached_artifact(dir, a)
                } else {
                    Ok(CacheArtifactReport {
                        id: a.id.clone(),
                        filename: a.filename.clone(),
                        expected_size_bytes: a.size_bytes,
                        actual_size_bytes: None,
                        expected_sha256: a.sha256.clone(),
                        actual_sha256: None,
                        status: CacheArtifactStatus::Missing,
                        diagnostic: Some(format!("pinned origin: {}", a.url)),
                    })
                }
            })
            .collect::<Result<Vec<_>>>()?;

        let output = BootstrapOutput {
            command: "bootstrap-plan",
            compatible: true,
            mutated: false,
            baseline_id: baseline.baseline_id,
            release_page: baseline.release_page,
            provenance: baseline.provenance,
            license: baseline.license,
            cache_dir: cache_dir.as_ref().map(|p| p.display().to_string()),
            artifacts,
            databases: Vec::new(),
            problems: Vec::new(),
        };
        if json {
            println!("{}", serde_json::to_string_pretty(&output)?);
        } else {
            println!(
                "rustycore-db bootstrap-plan: baseline={} ({})",
                output.baseline_id, output.license
            );
            for a in &output.artifacts {
                println!(
                    "  artifact {} ({} bytes, sha256={}): {:?}",
                    a.filename, a.expected_size_bytes, a.expected_sha256, a.status
                );
            }
        }
        return Ok(EXIT_OK);
    }

    let Some(cache_dir) = cache_dir else {
        eprintln!("--cache-dir is required for --verify-cache and --apply");
        return Ok(EXIT_USAGE);
    };

    let mut artifact_reports = Vec::new();
    for artifact in &baseline.artifacts {
        artifact_reports.push(verify_cached_artifact(&cache_dir, artifact)?);
    }
    let cache_verified = artifact_reports
        .iter()
        .all(|a| a.status == CacheArtifactStatus::Verified);

    if verify_only {
        let problems = artifact_reports
            .iter()
            .filter_map(|a| a.diagnostic.clone())
            .collect();
        let output = BootstrapOutput {
            command: "bootstrap-verify-cache",
            compatible: cache_verified,
            mutated: false,
            baseline_id: baseline.baseline_id,
            release_page: baseline.release_page,
            provenance: baseline.provenance,
            license: baseline.license,
            cache_dir: Some(cache_dir.display().to_string()),
            artifacts: artifact_reports,
            databases: Vec::new(),
            problems,
        };
        if json {
            println!("{}", serde_json::to_string_pretty(&output)?);
        } else {
            println!(
                "rustycore-db bootstrap-verify-cache: {}",
                if cache_verified {
                    "verified"
                } else {
                    "verification failed"
                }
            );
            for p in &output.problems {
                println!("  problem: {p}");
            }
        }
        return Ok(if cache_verified {
            EXIT_OK
        } else {
            EXIT_INCOMPATIBLE
        });
    }

    // --apply path
    if !offline {
        eprintln!(
            "bootstrap --apply requires --offline with a verified --cache-dir (download pinned artifacts explicitly first; see docs/operations/db-bootstrap.md)"
        );
        return Ok(EXIT_USAGE);
    }
    if !cache_verified {
        let problems: Vec<String> = artifact_reports
            .iter()
            .filter_map(|a| a.diagnostic.clone())
            .collect();
        let output = BootstrapOutput {
            command: "bootstrap-apply",
            compatible: false,
            mutated: false,
            baseline_id: baseline.baseline_id,
            release_page: baseline.release_page,
            provenance: baseline.provenance,
            license: baseline.license,
            cache_dir: Some(cache_dir.display().to_string()),
            artifacts: artifact_reports,
            databases: Vec::new(),
            problems,
        };
        if json {
            println!("{}", serde_json::to_string_pretty(&output)?);
        } else {
            for p in &output.problems {
                eprintln!("bootstrap cache verification failed: {p}");
            }
        }
        return Ok(EXIT_INCOMPATIBLE);
    }

    wow_config::load_config(config.to_string_lossy().as_ref())
        .with_context(|| format!("cannot load database config {}", config.display()))?;
    let manifest = MigrationManifest::load(&manifest_path)?;

    let mut before = Vec::new();
    for kind in DatabaseKind::ALL {
        before.push(diagnose_one_database(&manifest, kind).await);
    }

    if before
        .iter()
        .any(|d| d.state == DatabaseDiagnosisState::ConnectivityError)
    {
        let output = BootstrapOutput {
            command: "bootstrap-apply",
            compatible: false,
            mutated: false,
            baseline_id: baseline.baseline_id,
            release_page: baseline.release_page,
            provenance: baseline.provenance,
            license: baseline.license,
            cache_dir: Some(cache_dir.display().to_string()),
            artifacts: artifact_reports,
            databases: before,
            problems: vec!["database connectivity failed before bootstrap".to_owned()],
        };
        if json {
            println!("{}", serde_json::to_string_pretty(&output)?);
        }
        return Ok(EXIT_OPERATIONAL);
    }

    // Compatible existing installation -> reuse safely without mutating!
    if !replace_existing
        && before
            .iter()
            .all(|d| d.state == DatabaseDiagnosisState::Compatible)
    {
        let output = BootstrapOutput {
            command: "bootstrap-apply",
            compatible: true,
            mutated: false,
            baseline_id: baseline.baseline_id,
            release_page: baseline.release_page,
            provenance: baseline.provenance,
            license: baseline.license,
            cache_dir: Some(cache_dir.display().to_string()),
            artifacts: artifact_reports,
            databases: before,
            problems: Vec::new(),
        };
        if json {
            println!("{}", serde_json::to_string_pretty(&output)?);
        } else {
            println!(
                "rustycore-db bootstrap-apply: existing installation already compatible; reused without mutation"
            );
        }
        return Ok(EXIT_OK);
    }

    // Non-empty existing incompatible/incomplete installation -> refuse silent overwrite!
    if !replace_existing
        && before
            .iter()
            .any(|d| d.state != DatabaseDiagnosisState::MissingDatabase)
    {
        let output = BootstrapOutput {
            command: "bootstrap-apply",
            compatible: false,
            mutated: false,
            baseline_id: baseline.baseline_id,
            release_page: baseline.release_page,
            provenance: baseline.provenance,
            license: baseline.license,
            cache_dir: Some(cache_dir.display().to_string()),
            artifacts: artifact_reports,
            databases: before,
            problems: vec![
                "existing incompatible or incomplete database detected; refusing silent overwrite (pass --replace-existing explicitly after taking a backup)".to_owned(),
            ],
        };
        if json {
            println!("{}", serde_json::to_string_pretty(&output)?);
        } else {
            eprintln!("rustycore-db bootstrap-apply: {}", output.problems[0]);
        }
        return Ok(EXIT_INCOMPATIBLE);
    }

    // Apply verified SQL files (or extracted .7z SQL archives) matching each database kind.
    let mut mutated = false;
    for kind in DatabaseKind::ALL {
        let info = database_info(kind);
        let matching_artifacts: Vec<&PinnedBaselineArtifact> = baseline
            .artifacts
            .iter()
            .filter(|a| a.databases.iter().any(|db| db == kind.as_str()))
            .collect();
        for artifact in matching_artifacts {
            let path = cache_dir.join(&artifact.filename);
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
            {
                apply_offline_bootstrap_sql(&info, &path, replace_existing).await?;
                mutated = true;
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("7z"))
            {
                let extract_dir =
                    cache_dir.join(format!(".extract-{}-{}", artifact.id, std::process::id()));
                let sql_files = extract_7z_sql_files(&path, &extract_dir)?;
                let mut first = true;
                for sql_file in sql_files {
                    apply_offline_bootstrap_sql(&info, &sql_file, replace_existing && first)
                        .await?;
                    first = false;
                    mutated = true;
                }
                let _ = fs::remove_dir_all(&extract_dir);
            }
        }
        if schema_exists(&info).await.unwrap_or(false) {
            let pool =
                MySqlPool::connect_with(connect_options_without_db(&info).database(&info.database))
                    .await?;
            let _ = migrate_database(&pool, &manifest, kind).await?;
            pool.close().await;
            mutated = true;
        }
    }

    let mut after = Vec::new();
    for kind in DatabaseKind::ALL {
        after.push(diagnose_one_database(&manifest, kind).await);
    }
    let compatible = after
        .iter()
        .all(|d| d.state == DatabaseDiagnosisState::Compatible);

    let output = BootstrapOutput {
        command: "bootstrap-apply",
        compatible,
        mutated,
        baseline_id: baseline.baseline_id,
        release_page: baseline.release_page,
        provenance: baseline.provenance,
        license: baseline.license,
        cache_dir: Some(cache_dir.display().to_string()),
        artifacts: artifact_reports,
        databases: after,
        problems: Vec::new(),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&output)?);
    } else {
        println!(
            "rustycore-db bootstrap-apply: {} (mutated={})",
            if compatible {
                "compatible"
            } else {
                "incomplete"
            },
            mutated
        );
    }
    Ok(if compatible {
        EXIT_OK
    } else {
        EXIT_INCOMPATIBLE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checked_in_baseline_manifest_is_valid_and_pinned() {
        let path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../database/baseline-manifest.toml");
        let manifest = BaselineManifest::load(&path).expect("checked-in baseline manifest valid");
        assert_eq!(manifest.baseline_id, "TDB343.24081");
        assert_eq!(manifest.expected_cache_id, 24081);
        assert_eq!(manifest.artifacts.len(), 1);
        assert_eq!(manifest.artifacts[0].size_bytes, 84_836_093);
        assert_eq!(
            manifest.artifacts[0].sha256,
            "147c053d35d06b73af1d91c3053d0f199a7f583c138b414f459fb4a362b8765e"
        );
    }

    #[test]
    fn offline_cache_verification_accepts_exact_match_and_rejects_missing_size_and_sha_mismatch() {
        let dir = std::env::temp_dir().join(format!(
            "rustycore_bootstrap_cache_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let payload = b"SELECT 1;\n";
        let file_path = dir.join("fixture.sql");
        fs::write(&file_path, payload).unwrap();
        let sha = sha256_file(&file_path).unwrap();

        let artifact = PinnedBaselineArtifact {
            id: "fixture".to_owned(),
            filename: "fixture.sql".to_owned(),
            url: "https://example.invalid/fixture.sql".to_owned(),
            size_bytes: payload.len() as u64,
            sha256: sha.clone(),
            databases: vec!["auth".to_owned()],
            description: "fixture".to_owned(),
        };

        // Exact match passes.
        let ok = verify_cached_artifact(&dir, &artifact).unwrap();
        assert_eq!(ok.status, CacheArtifactStatus::Verified);

        // Wrong checksum fails closed.
        let mut bad_sha = artifact.clone();
        bad_sha.sha256 = "0".repeat(64);
        assert_eq!(
            verify_cached_artifact(&dir, &bad_sha).unwrap().status,
            CacheArtifactStatus::ChecksumMismatch
        );

        // Wrong size fails closed.
        let mut bad_size = artifact.clone();
        bad_size.size_bytes += 1;
        assert_eq!(
            verify_cached_artifact(&dir, &bad_size).unwrap().status,
            CacheArtifactStatus::SizeMismatch
        );

        // Missing file fails closed.
        let mut missing = artifact;
        missing.filename = "absent.sql".to_owned();
        assert_eq!(
            verify_cached_artifact(&dir, &missing).unwrap().status,
            CacheArtifactStatus::Missing
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn remote_host_detection_distinguishes_loopback_from_remote_targets() {
        assert!(!is_remote_host("127.0.0.1"));
        assert!(!is_remote_host("::1"));
        assert!(!is_remote_host("localhost"));
        assert!(!is_remote_host("."));
        assert!(is_remote_host("203.0.113.50"));
        assert!(is_remote_host("db.example.com"));
    }
}
