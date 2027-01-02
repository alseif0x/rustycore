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

use std::collections::BTreeMap;
use std::fs::{self, File};
mod doctor;
mod sql_split;

use self::doctor::diagnose_one_database;
pub(crate) use self::doctor::run_doctor;
use self::sql_split::{
    escape_mysql_ident, select_archive_sql_members_for_database, split_bootstrap_sql,
};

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
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) archive_members: BTreeMap<String, Vec<String>>,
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
            for (db_name, members) in &artifact.archive_members {
                if !artifact.databases.iter().any(|db| db == db_name) {
                    bail!(
                        "baseline artifact {:?} declares archive_members for undeclared database {:?}",
                        artifact.id,
                        db_name
                    );
                }
                if members.is_empty() {
                    bail!(
                        "baseline artifact {:?} declares an empty archive_members list for {:?}",
                        artifact.id,
                        db_name
                    );
                }
                for member in members {
                    if member.trim().is_empty()
                        || member.contains('/')
                        || member.contains('\\')
                        || member.contains("..")
                    {
                        bail!(
                            "baseline artifact {:?} declares invalid archive member pattern {:?}",
                            artifact.id,
                            member
                        );
                    }
                }
            }
            if Path::new(&artifact.filename)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("7z"))
                && artifact.databases.len() > 1
            {
                for db_name in &artifact.databases {
                    if !artifact.archive_members.contains_key(db_name) {
                        bail!(
                            "multi-database .7z baseline artifact {:?} must declare [artifacts.archive_members] for database {:?}",
                            artifact.id,
                            db_name
                        );
                    }
                }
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

fn collect_sql_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_sql_files_recursive(&path, out)?;
        } else if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sql"))
        {
            out.push(path);
        }
    }
    Ok(())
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
    collect_sql_files_recursive(extract_dir, &mut sql_files)?;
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
    let escaped_db = escape_mysql_ident(&info.database)?;
    let server = MySqlPool::connect_with(connect_options_without_db(info)).await?;
    let mut server_conn = server.acquire().await?;
    if replace_existing {
        let drop_ddl = format!("DROP DATABASE IF EXISTS {escaped_db}");
        sqlx::raw_sql(&drop_ddl).execute(&mut *server_conn).await?;
    }
    let create_ddl = format!(
        "CREATE DATABASE IF NOT EXISTS {escaped_db} CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"
    );
    sqlx::raw_sql(&create_ddl)
        .execute(&mut *server_conn)
        .await?;
    drop(server_conn);
    server.close().await;

    let db_pool =
        MySqlPool::connect_with(connect_options_without_db(info).database(&info.database)).await?;
    let mut conn = db_pool.acquire().await?;
    for stmt in split_bootstrap_sql(&sql) {
        sqlx::raw_sql(&stmt)
            .execute(&mut *conn)
            .await
            .with_context(|| format!("failed executing SQL from {}", sql_path.display()))?;
    }
    drop(conn);
    db_pool.close().await;
    Ok(())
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
                let extract_dir = cache_dir.join(format!(
                    ".extract-{}-{}-{}",
                    artifact.id,
                    kind.as_str(),
                    std::process::id()
                ));
                let selected_sql_files = (|| -> Result<Vec<PathBuf>> {
                    let all_sql = extract_7z_sql_files(&path, &extract_dir)?;
                    select_archive_sql_members_for_database(artifact, kind, &all_sql)
                })();
                let sql_files = match selected_sql_files {
                    Ok(files) => files,
                    Err(err) => {
                        let _ = fs::remove_dir_all(&extract_dir);
                        return Err(err);
                    }
                };
                let mut first = true;
                for sql_file in sql_files {
                    if let Err(err) =
                        apply_offline_bootstrap_sql(&info, &sql_file, replace_existing && first)
                            .await
                    {
                        let _ = fs::remove_dir_all(&extract_dir);
                        return Err(err);
                    }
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

#[cfg(test)]
mod tests;
