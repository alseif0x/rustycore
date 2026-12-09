//! Migration regressions.
//!
//! Separated from migration.rs under #685.

use super::*;
use sqlx::mysql::MySqlPoolOptions;
use std::future::Future;
use std::time::{SystemTime, UNIX_EPOCH};

/// A scratch directory removed automatically when dropped, even on panic.
pub(super) struct TempDir(pub(super) PathBuf);

impl TempDir {
    pub(super) fn create(prefix: &str) -> Result<Self> {
        let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path = std::env::temp_dir().join(format!("{prefix}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Run `body` against a fresh throwaway MariaDB database and always drop it
/// afterwards, even when `body` returns `Err` or panics (#1468).
pub(super) async fn with_throwaway_database<F, Fut>(prefix: &str, body: F) -> Result<()>
where
    F: FnOnce(MySqlPool, String) -> Fut + Send + 'static,
    Fut: Future<Output = Result<()>> + Send,
{
    let Some(user) = std::env::var("RUSTYCORE_DB_IT_USER").ok() else {
        eprintln!("skipping: RUSTYCORE_DB_IT_USER is not set");
        return Ok(());
    };
    let host = std::env::var("RUSTYCORE_DB_IT_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port = std::env::var("RUSTYCORE_DB_IT_PORT").unwrap_or_else(|_| "3306".into());
    let password = std::env::var("RUSTYCORE_DB_IT_PASS").unwrap_or_default();
    let server = MySqlPoolOptions::new()
        .max_connections(1)
        .connect(&format!(
            "mysql://{user}:{password}@{host}:{port}?ssl-mode=DISABLED"
        ))
        .await?;
    let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let database_name = format!("{prefix}_{}_{}", std::process::id(), unique);
    sqlx::query(&format!(
        "CREATE DATABASE `{database_name}` DEFAULT CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci"
    ))
    .execute(&server)
    .await?;

    let outcome = match MySqlPoolOptions::new()
        .max_connections(3)
        .connect(&format!(
            "mysql://{user}:{password}@{host}:{port}/{database_name}?ssl-mode=DISABLED"
        ))
        .await
    {
        Ok(pool) => {
            let task_pool = pool.clone();
            let task_db = database_name.clone();
            let outcome = tokio::spawn(async move { body(task_pool, task_db).await }).await;
            pool.close().await;
            outcome
        }
        Err(error) => Ok(Err(error.into())),
    };

    let drop_result = sqlx::query(&format!("DROP DATABASE IF EXISTS `{database_name}`"))
        .execute(&server)
        .await;
    server.close().await;

    match outcome {
        Ok(Ok(())) => {
            drop_result?;
            Ok(())
        }
        Ok(Err(error)) => {
            if let Err(drop_error) = drop_result {
                eprintln!(
                    "warning: failed to drop throwaway database `{database_name}`: {drop_error}"
                );
            }
            Err(error)
        }
        Err(join_error) if join_error.is_panic() => {
            if let Err(drop_error) = drop_result {
                eprintln!(
                    "warning: failed to drop throwaway database `{database_name}`: {drop_error}"
                );
            }
            std::panic::resume_unwind(join_error.into_panic());
        }
        Err(join_error) => {
            if let Err(drop_error) = drop_result {
                eprintln!(
                    "warning: failed to drop throwaway database `{database_name}`: {drop_error}"
                );
            }
            Err(join_error.into())
        }
    }
}

fn migration(component: &str, version: &str, state: MigrationState) -> Migration {
    Migration {
        component: component.to_string(),
        database: DatabaseKind::Auth,
        version: version.to_string(),
        description: "fixture".to_string(),
        file: format!("{component}-{version}.sql"),
        sha256: format!("hash-{component}-{version}"),
        state,
        adopt_query: None,
    }
}

fn fixture_manifest(migrations: Vec<Migration>) -> MigrationManifest {
    MigrationManifest {
        format: 1,
        baselines: vec![],
        migrations,
        root: PathBuf::new(),
    }
}

mod module_ops;
mod module_sql;
mod modules;
mod scenarios;
