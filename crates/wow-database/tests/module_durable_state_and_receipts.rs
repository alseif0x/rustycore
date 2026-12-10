// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Cross-process InnoDB MariaDB durability verification for `#583` M3:
//! - Duplicate reward delivery suppression,
//! - Optimistic CAS rejection of stale writes after concurrent/newer mutation,
//! - Atomic rollback of reward + receipt on injected SQL fault,
//! - Fail-closed fencing on unknown `COMMIT` (`PendingOrUnknown`) across restart,
//! - Clean retry after confirmed `RolledBack`,
//! - `Native <-> Wasm` state portability enforcement with data/history retained.

use std::{env, process::Command, sync::Arc};

use anyhow::{Context, Result, ensure};
use sqlx::{MySqlPool, mysql::MySqlConnectOptions};
use wow_database::module_state::{MariaDbModuleStateRepository, ModuleDurableStateError};
use wow_module_api::{
    ExecutorKind, ModuleId, RewardAdmission, RewardReceiptKey, RewardReceiptStatus,
    StateFormatVersion, StateKey, StatePortabilityError, StateScope, StateValue,
};

const TEST: &str = "module_durable_state_and_receipts_survive_restart";
const SOCKET_ENV: &str = "RUSTYCORE_MODULE_DURABILITY_TEST_SOCKET";
const EPOCH_ENV: &str = "RUSTYCORE_MODULE_DURABILITY_TEST_EPOCH";
const SCHEMA_ENV: &str = "RUSTYCORE_MODULE_DURABILITY_TEST_SCHEMA";

const CHAR_GUID: u64 = 777;
const INITIAL_MONEY: u64 = 1_000;

async fn write_epoch(pool: Arc<MySqlPool>) -> Result<()> {
    sqlx::query(
        "CREATE TABLE characters (
            guid BIGINT UNSIGNED PRIMARY KEY,
            money BIGINT UNSIGNED NOT NULL DEFAULT 0
        ) ENGINE=InnoDB",
    )
    .execute(pool.as_ref())
    .await?;
    sqlx::query("INSERT INTO characters (guid, money) VALUES (?, ?)")
        .bind(CHAR_GUID)
        .bind(INITIAL_MONEY)
        .execute(pool.as_ref())
        .await?;

    let repo = MariaDbModuleStateRepository::new(Arc::clone(&pool));
    repo.ensure_schema().await?;

    let portable_mod = ModuleId::new("mod.bounty").unwrap();
    let bound_mod = ModuleId::new("mod.native_only").unwrap();
    let key = StateKey::new("kills.total").unwrap();
    let scope = StateScope::Character(CHAR_GUID);

    // 1. Register formats: mod.bounty is portable; mod.native_only is executor-bound.
    repo.activate_module_state_format(
        &portable_mod,
        ExecutorKind::Native,
        StateFormatVersion {
            major: 1,
            minor: 0,
            portable: true,
        },
    )
    .await?;
    repo.activate_module_state_format(
        &bound_mod,
        ExecutorKind::Native,
        StateFormatVersion {
            major: 1,
            minor: 0,
            portable: false,
        },
    )
    .await?;

    // 2. Optimistic CAS: initial insert -> concurrent update -> stale outer write rejected.
    let r1 = repo
        .compare_and_set_durable_state(&portable_mod, scope, &key, None, &StateValue::U64(1))
        .await?;
    let r2 = repo
        .compare_and_set_durable_state(&portable_mod, scope, &key, Some(r1), &StateValue::U64(2))
        .await?;
    ensure!(r2 > r1);
    let stale = repo
        .compare_and_set_durable_state(&portable_mod, scope, &key, Some(r1), &StateValue::U64(99))
        .await;
    ensure!(matches!(
        stale,
        Err(ModuleDurableStateError::StaleRevision { .. })
    ));
    repo.compare_and_set_durable_state(
        &bound_mod,
        scope,
        &key,
        None,
        &StateValue::Text("keep-me".to_owned()),
    )
    .await?;

    // 3. Idempotent reward + duplicate delivery suppression.
    let op_ok = RewardReceiptKey {
        module_id: portable_mod.clone(),
        character_guid: CHAR_GUID,
        operation_id: "bounty:ok".to_owned(),
    };
    ensure!(
        repo.execute_idempotent_copper_reward(&op_ok, 500, 1_795_900_000)
            .await?
            == RewardAdmission::Admitted
    );
    ensure!(
        repo.execute_idempotent_copper_reward(&op_ok, 500, 1_795_900_001)
            .await?
            == RewardAdmission::AlreadyCommitted
    );

    // 4. Injected rollback: rolls back BOTH money update and receipt atomically.
    sqlx::query(
        "CREATE TRIGGER fail_bounty_rollback BEFORE UPDATE ON characters
         FOR EACH ROW
         BEGIN
             IF NEW.money = OLD.money + 777 THEN
                 SIGNAL SQLSTATE '45000' SET MESSAGE_TEXT = 'injected reward rollback';
             END IF;
         END",
    )
    .execute(pool.as_ref())
    .await?;
    let op_rolled_back = RewardReceiptKey {
        module_id: portable_mod.clone(),
        character_guid: CHAR_GUID,
        operation_id: "bounty:fault".to_owned(),
    };
    let fault_res = repo
        .execute_idempotent_copper_reward(&op_rolled_back, 777, 1_795_900_002)
        .await;
    ensure!(fault_res.is_err(), "injected trigger must fail transaction");
    ensure!(
        repo.receipt_status(&op_rolled_back).await?.is_none(),
        "rolled-back transaction must not leak a receipt row"
    );
    sqlx::query("DROP TRIGGER fail_bounty_rollback")
        .execute(pool.as_ref())
        .await?;
    // Clean retry after rollback succeeds once.
    ensure!(
        repo.execute_idempotent_copper_reward(&op_rolled_back, 777, 1_795_900_003)
            .await?
            == RewardAdmission::Admitted
    );

    // 5. Unknown COMMIT: persist PendingOrUnknown receipt before simulated crash/restart.
    let op_unknown = RewardReceiptKey {
        module_id: portable_mod,
        character_guid: CHAR_GUID,
        operation_id: "bounty:unknown_commit".to_owned(),
    };
    repo.record_pending_or_unknown_receipt(&op_unknown, 250, 1_795_900_004)
        .await?;

    Ok(())
}

async fn restart_verify_epoch(pool: Arc<MySqlPool>) -> Result<()> {
    let repo = MariaDbModuleStateRepository::new(Arc::clone(&pool));
    let portable_mod = ModuleId::new("mod.bounty").unwrap();
    let bound_mod = ModuleId::new("mod.native_only").unwrap();
    let key = StateKey::new("kills.total").unwrap();
    let scope = StateScope::Character(CHAR_GUID);

    // 1. Portable Native -> Wasm switch succeeds and reads durable state from prior process.
    repo.activate_module_state_format(
        &portable_mod,
        ExecutorKind::Wasm,
        StateFormatVersion {
            major: 1,
            minor: 1,
            portable: true,
        },
    )
    .await?;
    let loaded = repo
        .load_durable_state(&portable_mod, scope, &key)
        .await?
        .context("portable durable state must survive restart")?;
    ensure!(loaded.1 == StateValue::U64(2));

    // 2. Non-portable Native -> Wasm switch fails closed while preserving stored data.
    let bad_switch = repo
        .activate_module_state_format(
            &bound_mod,
            ExecutorKind::Wasm,
            StateFormatVersion {
                major: 1,
                minor: 0,
                portable: true,
            },
        )
        .await;
    ensure!(matches!(
        bad_switch,
        Err(ModuleDurableStateError::Portability(
            StatePortabilityError::UnsupportedExecutorSwitch { .. }
        ))
    ));
    let bound_loaded = repo
        .load_durable_state(&bound_mod, scope, &key)
        .await?
        .context("failed executor switch must retain existing durable state")?;
    ensure!(bound_loaded.1 == StateValue::Text("keep-me".to_owned()));

    // 3. Committed receipt still suppresses duplicates after restart.
    let op_ok = RewardReceiptKey {
        module_id: portable_mod.clone(),
        character_guid: CHAR_GUID,
        operation_id: "bounty:ok".to_owned(),
    };
    ensure!(
        repo.execute_idempotent_copper_reward(&op_ok, 500, 1_795_900_100)
            .await?
            == RewardAdmission::AlreadyCommitted
    );

    // 4. Unknown COMMIT fails closed across restart until reconciled as RolledBack.
    let op_unknown = RewardReceiptKey {
        module_id: portable_mod,
        character_guid: CHAR_GUID,
        operation_id: "bounty:unknown_commit".to_owned(),
    };
    ensure!(repo.receipt_status(&op_unknown).await? == Some(RewardReceiptStatus::PendingOrUnknown));
    ensure!(
        repo.execute_idempotent_copper_reward(&op_unknown, 250, 1_795_900_101)
            .await?
            == RewardAdmission::FencedPendingOrUnknown
    );
    // Once operator/reconciliation proves rollback, retry succeeds once.
    repo.mark_receipt_rolled_back(&op_unknown, 1_795_900_102)
        .await?;
    ensure!(
        repo.execute_idempotent_copper_reward(&op_unknown, 250, 1_795_900_103)
            .await?
            == RewardAdmission::Admitted
    );
    ensure!(
        repo.execute_idempotent_copper_reward(&op_unknown, 250, 1_795_900_104)
            .await?
            == RewardAdmission::AlreadyCommitted
    );

    // Final money = 1000 + 500 + 777 + 250 = 2527 (zero duplicate grants!).
    let money: u64 = sqlx::query_scalar("SELECT money FROM characters WHERE guid = ?")
        .bind(CHAR_GUID)
        .fetch_one(pool.as_ref())
        .await?;
    ensure!(
        money == INITIAL_MONEY + 500 + 777 + 250,
        "expected exact money 2527 without duplicates, got {money}"
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires a disposable MariaDB Unix socket in RUSTYCORE_MODULE_DURABILITY_TEST_SOCKET"]
async fn module_durable_state_and_receipts_survive_restart() -> Result<()> {
    let socket = env::var(SOCKET_ENV).context("supply a disposable MariaDB Unix socket")?;
    let user = env::var("USER")?;
    if let Ok(epoch) = env::var(EPOCH_ENV) {
        let schema = env::var(SCHEMA_ENV)?;
        let pool = Arc::new(
            MySqlPool::connect_with(
                MySqlConnectOptions::new()
                    .username(&user)
                    .socket(&socket)
                    .database(&schema),
            )
            .await?,
        );
        return match epoch.as_str() {
            "write" => write_epoch(pool).await,
            "restart_verify" => restart_verify_epoch(pool).await,
            other => anyhow::bail!("unknown epoch {other}"),
        };
    }

    let server =
        MySqlPool::connect_with(MySqlConnectOptions::new().username(&user).socket(&socket)).await?;
    let schema = format!("rustycore_module_durability_it_{}", std::process::id());
    sqlx::query(&format!("CREATE DATABASE `{schema}`"))
        .execute(&server)
        .await?;
    let result = (|| -> Result<()> {
        for epoch in ["write", "restart_verify"] {
            let status = Command::new(env::current_exe()?)
                .args(["--ignored", "--exact", TEST, "--nocapture"])
                .env(EPOCH_ENV, epoch)
                .env(SCHEMA_ENV, &schema)
                .status()?;
            ensure!(status.success(), "{epoch} process exited with {status}");
        }
        Ok(())
    })();
    sqlx::query(&format!("DROP DATABASE `{schema}`"))
        .execute(&server)
        .await?;
    result
}
