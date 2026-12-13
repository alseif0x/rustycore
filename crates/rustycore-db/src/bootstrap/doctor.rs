// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Environment and schema diagnostics for `rustycore-db doctor`.

use super::*;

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

pub(super) async fn diagnose_one_database(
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
