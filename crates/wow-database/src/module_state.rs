// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Durable InnoDB MariaDB persistence for `#583` M3 stateful modules:
//! - Executor & versioned state-format portability checks (`module_state_format`),
//! - Optimistic-concurrency CAS durable state (`module_durable_state`, strictly
//!   `Character` and `Account` scopes — never ephemeral runtime handles),
//! - Atomic idempotent reward + receipt transactions (`module_reward_receipt`)
//!   with duplicate suppression, unknown-COMMIT fail-closed fencing, and clean
//!   retry after confirmed rollback.

use std::sync::Arc;

use sqlx::MySqlPool;
use thiserror::Error;
use wow_module_api::{
    ExecutorKind, MAX_STATE_VALUE_BYTES, ModuleId, ModuleStateError, RewardAdmission,
    RewardReceiptKey, RewardReceiptStatus, StateFormatVersion, StateKey, StatePortabilityError,
    StateRevision, StateScope, StateValue, validate_state_portability,
};

const SCOPE_CHARACTER: u8 = 1;
const SCOPE_ACCOUNT: u8 = 2;

const VALUE_BOOL: u8 = 1;
const VALUE_I64: u8 = 2;
const VALUE_U64: u8 = 3;
const VALUE_TEXT: u8 = 4;
const VALUE_BYTES: u8 = 5;

const RECEIPT_PENDING_OR_UNKNOWN: u8 = 0;
const RECEIPT_COMMITTED: u8 = 1;
const RECEIPT_ROLLED_BACK: u8 = 2;

/// Additive InnoDB DDL for host-managed durable module state and reward receipts.
pub const MODULE_RUNTIME_SCHEMA_DDL: &[&str] = &[
    "CREATE TABLE IF NOT EXISTS module_state_format (
        module_id VARCHAR(64) NOT NULL PRIMARY KEY,
        executor VARCHAR(16) NOT NULL,
        format_major SMALLINT UNSIGNED NOT NULL,
        format_minor SMALLINT UNSIGNED NOT NULL,
        portable TINYINT(1) NOT NULL
    ) ENGINE=InnoDB",
    "CREATE TABLE IF NOT EXISTS module_durable_state (
        module_id VARCHAR(64) NOT NULL,
        scope_kind TINYINT UNSIGNED NOT NULL,
        scope_id BIGINT UNSIGNED NOT NULL,
        state_key VARCHAR(64) NOT NULL,
        revision BIGINT UNSIGNED NOT NULL,
        value_kind TINYINT UNSIGNED NOT NULL,
        payload VARBINARY(4096) NOT NULL,
        PRIMARY KEY (module_id, scope_kind, scope_id, state_key)
    ) ENGINE=InnoDB",
    "CREATE TABLE IF NOT EXISTS module_reward_receipt (
        module_id VARCHAR(64) NOT NULL,
        character_guid BIGINT UNSIGNED NOT NULL,
        operation_id VARCHAR(128) NOT NULL,
        status TINYINT UNSIGNED NOT NULL,
        reward_copper BIGINT NOT NULL DEFAULT 0,
        updated_at BIGINT NOT NULL,
        PRIMARY KEY (module_id, character_guid, operation_id)
    ) ENGINE=InnoDB",
];

#[derive(Debug, Error)]
pub enum ModuleDurableStateError {
    #[error("database error: {0}")]
    Sql(#[from] sqlx::Error),
    #[error("{0}")]
    Portability(#[from] StatePortabilityError),
    #[error("{0}")]
    State(#[from] ModuleStateError),
    #[error("ephemeral state scope {0:?} cannot be stored in durable persistence")]
    EphemeralScopeRejected(StateScope),
    #[error("stale durable state revision (expected {expected:?}, actual {actual:?})")]
    StaleRevision {
        expected: Option<StateRevision>,
        actual: Option<StateRevision>,
    },
    #[error("corrupt durable module row: {0}")]
    CorruptRow(String),
    #[error("character guid {0} not found for durable module reward")]
    CharacterNotFound(u64),
    #[error("reward copper amount must be > 0")]
    InvalidRewardAmount,
}

fn encode_durable_scope(scope: StateScope) -> Result<(u8, u64), ModuleDurableStateError> {
    match scope {
        StateScope::Character(guid) => Ok((SCOPE_CHARACTER, guid)),
        StateScope::Account(id) => Ok((SCOPE_ACCOUNT, u64::from(id))),
        ephemeral => Err(ModuleDurableStateError::EphemeralScopeRejected(ephemeral)),
    }
}

fn encode_executor(executor: ExecutorKind) -> &'static str {
    match executor {
        ExecutorKind::Native => "native",
        ExecutorKind::Wasm => "wasm",
        ExecutorKind::DynamicNative => "dynamic_native",
    }
}

fn decode_executor(raw: &str) -> Result<ExecutorKind, ModuleDurableStateError> {
    match raw {
        "native" => Ok(ExecutorKind::Native),
        "wasm" => Ok(ExecutorKind::Wasm),
        "dynamic_native" => Ok(ExecutorKind::DynamicNative),
        other => Err(ModuleDurableStateError::CorruptRow(format!(
            "unknown executor {other:?}"
        ))),
    }
}

fn encode_value(value: &StateValue) -> Result<(u8, Vec<u8>), ModuleDurableStateError> {
    let len = value.payload_len();
    if len > MAX_STATE_VALUE_BYTES {
        return Err(ModuleDurableStateError::State(
            ModuleStateError::PayloadTooLarge {
                len,
                limit: MAX_STATE_VALUE_BYTES,
            },
        ));
    }
    Ok(match value {
        StateValue::Bool(v) => (VALUE_BOOL, vec![u8::from(*v)]),
        StateValue::I64(v) => (VALUE_I64, v.to_le_bytes().to_vec()),
        StateValue::U64(v) => (VALUE_U64, v.to_le_bytes().to_vec()),
        StateValue::Text(s) => (VALUE_TEXT, s.as_bytes().to_vec()),
        StateValue::Bytes(b) => (VALUE_BYTES, b.clone()),
    })
}

fn decode_value(kind: u8, payload: Vec<u8>) -> Result<StateValue, ModuleDurableStateError> {
    match kind {
        VALUE_BOOL if payload.len() == 1 => Ok(StateValue::Bool(payload[0] != 0)),
        VALUE_I64 if payload.len() == 8 => {
            let mut buf = [0u8; 8];
            buf.copy_from_slice(&payload);
            Ok(StateValue::I64(i64::from_le_bytes(buf)))
        }
        VALUE_U64 if payload.len() == 8 => {
            let mut buf = [0u8; 8];
            buf.copy_from_slice(&payload);
            Ok(StateValue::U64(u64::from_le_bytes(buf)))
        }
        VALUE_TEXT => String::from_utf8(payload)
            .map(StateValue::Text)
            .map_err(|e| ModuleDurableStateError::CorruptRow(format!("invalid UTF-8 text: {e}"))),
        VALUE_BYTES => Ok(StateValue::Bytes(payload)),
        other => Err(ModuleDurableStateError::CorruptRow(format!(
            "invalid state value kind {other} with {} bytes",
            payload.len()
        ))),
    }
}

fn decode_receipt_status(raw: u8) -> Result<RewardReceiptStatus, ModuleDurableStateError> {
    match raw {
        RECEIPT_PENDING_OR_UNKNOWN => Ok(RewardReceiptStatus::PendingOrUnknown),
        RECEIPT_COMMITTED => Ok(RewardReceiptStatus::Committed),
        RECEIPT_ROLLED_BACK => Ok(RewardReceiptStatus::RolledBack),
        other => Err(ModuleDurableStateError::CorruptRow(format!(
            "unknown reward receipt status {other}"
        ))),
    }
}

/// MariaDB InnoDB repository for durable module state, executor portability
/// tracking, and atomic idempotent reward receipts.
#[derive(Clone)]
pub struct MariaDbModuleStateRepository {
    pool: Arc<MySqlPool>,
}

impl MariaDbModuleStateRepository {
    #[must_use]
    pub fn new(pool: Arc<MySqlPool>) -> Self {
        Self { pool }
    }

    /// Create the module runtime tables if they do not already exist.
    pub async fn ensure_schema(&self) -> Result<(), ModuleDurableStateError> {
        for ddl in MODULE_RUNTIME_SCHEMA_DDL {
            sqlx::query(ddl).execute(self.pool.as_ref()).await?;
        }
        Ok(())
    }

    /// Validate and activate `(executor, format)` for `module_id`.
    ///
    /// If an existing format record is stored, runs [`validate_state_portability`]
    /// inside an InnoDB transaction; unsupported `Native <-> Wasm` switches or
    /// version downgrades/major mismatches fail closed without modifying any row.
    pub async fn activate_module_state_format(
        &self,
        module_id: &ModuleId,
        executor: ExecutorKind,
        format: StateFormatVersion,
    ) -> Result<(), ModuleDurableStateError> {
        let mut tx = self.pool.begin().await?;
        let existing: Option<(String, u16, u16, i8)> = sqlx::query_as(
            "SELECT executor, format_major, format_minor, portable
             FROM module_state_format
             WHERE module_id = ?
             FOR UPDATE",
        )
        .bind(module_id.as_str())
        .fetch_optional(&mut *tx)
        .await?;

        if let Some((stored_exec_raw, major, minor, portable)) = existing {
            let stored_executor = decode_executor(&stored_exec_raw)?;
            let stored_version = StateFormatVersion {
                major,
                minor,
                portable: portable != 0,
            };
            validate_state_portability(
                module_id,
                stored_executor,
                stored_version,
                executor,
                format,
            )?;
            sqlx::query(
                "UPDATE module_state_format
                 SET executor = ?, format_major = ?, format_minor = ?, portable = ?
                 WHERE module_id = ?",
            )
            .bind(encode_executor(executor))
            .bind(format.major)
            .bind(format.minor)
            .bind(i8::from(format.portable))
            .bind(module_id.as_str())
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query(
                "INSERT INTO module_state_format (module_id, executor, format_major, format_minor, portable)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(module_id.as_str())
            .bind(encode_executor(executor))
            .bind(format.major)
            .bind(format.minor)
            .bind(i8::from(format.portable))
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Load one durable state value and its CAS revision.
    pub async fn load_durable_state(
        &self,
        module_id: &ModuleId,
        scope: StateScope,
        key: &StateKey,
    ) -> Result<Option<(StateRevision, StateValue)>, ModuleDurableStateError> {
        let (scope_kind, scope_id) = encode_durable_scope(scope)?;
        let row: Option<(u64, u8, Vec<u8>)> = sqlx::query_as(
            "SELECT revision, value_kind, payload
             FROM module_durable_state
             WHERE module_id = ? AND scope_kind = ? AND scope_id = ? AND state_key = ?",
        )
        .bind(module_id.as_str())
        .bind(scope_kind)
        .bind(scope_id)
        .bind(key.as_str())
        .fetch_optional(self.pool.as_ref())
        .await?;

        match row {
            Some((rev, kind, payload)) => Ok(Some((
                StateRevision::from_u64(rev),
                decode_value(kind, payload)?,
            ))),
            None => Ok(None),
        }
    }

    /// Optimistically write durable `Character`/`Account` module state using
    /// InnoDB row locking and revision comparison. Rejects stale writes without
    /// overwriting newer committed data.
    pub async fn compare_and_set_durable_state(
        &self,
        module_id: &ModuleId,
        scope: StateScope,
        key: &StateKey,
        expected_revision: Option<StateRevision>,
        value: &StateValue,
    ) -> Result<StateRevision, ModuleDurableStateError> {
        let (scope_kind, scope_id) = encode_durable_scope(scope)?;
        let (value_kind, payload) = encode_value(value)?;

        let mut tx = self.pool.begin().await?;
        let current: Option<u64> = sqlx::query_scalar(
            "SELECT revision
             FROM module_durable_state
             WHERE module_id = ? AND scope_kind = ? AND scope_id = ? AND state_key = ?
             FOR UPDATE",
        )
        .bind(module_id.as_str())
        .bind(scope_kind)
        .bind(scope_id)
        .bind(key.as_str())
        .fetch_optional(&mut *tx)
        .await?;

        let actual = current.map(StateRevision::from_u64);
        if actual != expected_revision {
            tx.rollback().await?;
            return Err(ModuleDurableStateError::StaleRevision {
                expected: expected_revision,
                actual,
            });
        }

        let next_rev = current.unwrap_or(0).saturating_add(1);
        if current.is_some() {
            sqlx::query(
                "UPDATE module_durable_state
                 SET revision = ?, value_kind = ?, payload = ?
                 WHERE module_id = ? AND scope_kind = ? AND scope_id = ? AND state_key = ?",
            )
            .bind(next_rev)
            .bind(value_kind)
            .bind(payload)
            .bind(module_id.as_str())
            .bind(scope_kind)
            .bind(scope_id)
            .bind(key.as_str())
            .execute(&mut *tx)
            .await?;
        } else {
            sqlx::query(
                "INSERT INTO module_durable_state
                    (module_id, scope_kind, scope_id, state_key, revision, value_kind, payload)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(module_id.as_str())
            .bind(scope_kind)
            .bind(scope_id)
            .bind(key.as_str())
            .bind(next_rev)
            .bind(value_kind)
            .bind(payload)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(StateRevision::from_u64(next_rev))
    }

    /// Execute a durable copper reward atomically with its idempotency receipt
    /// in one InnoDB transaction (`#583` M3).
    ///
    /// - `Committed` receipt -> returns `RewardAdmission::AlreadyCommitted` (no grant).
    /// - `PendingOrUnknown` receipt -> returns `RewardAdmission::FencedPendingOrUnknown` (fail-closed).
    /// - `RolledBack` or absent -> writes receipt + updates `characters.money` + marks
    ///   receipt `Committed` in the same transaction; rollback/fault leaves neither
    ///   a duplicate reward nor an acknowledged-but-lost grant.
    pub async fn execute_idempotent_copper_reward(
        &self,
        key: &RewardReceiptKey,
        reward_copper: i64,
        now_unix_secs: i64,
    ) -> Result<RewardAdmission, ModuleDurableStateError> {
        if reward_copper <= 0 {
            return Err(ModuleDurableStateError::InvalidRewardAmount);
        }
        let mut tx = self.pool.begin().await?;
        let existing: Option<u8> = sqlx::query_scalar(
            "SELECT status
             FROM module_reward_receipt
             WHERE module_id = ? AND character_guid = ? AND operation_id = ?
             FOR UPDATE",
        )
        .bind(key.module_id.as_str())
        .bind(key.character_guid)
        .bind(&key.operation_id)
        .fetch_optional(&mut *tx)
        .await?;

        match existing.map(decode_receipt_status).transpose()? {
            Some(RewardReceiptStatus::Committed) => {
                tx.commit().await?;
                return Ok(RewardAdmission::AlreadyCommitted);
            }
            Some(RewardReceiptStatus::PendingOrUnknown) => {
                tx.commit().await?;
                return Ok(RewardAdmission::FencedPendingOrUnknown);
            }
            Some(RewardReceiptStatus::RolledBack) => {
                sqlx::query(
                    "UPDATE module_reward_receipt
                     SET status = ?, reward_copper = ?, updated_at = ?
                     WHERE module_id = ? AND character_guid = ? AND operation_id = ?",
                )
                .bind(RECEIPT_PENDING_OR_UNKNOWN)
                .bind(reward_copper)
                .bind(now_unix_secs)
                .bind(key.module_id.as_str())
                .bind(key.character_guid)
                .bind(&key.operation_id)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO module_reward_receipt
                        (module_id, character_guid, operation_id, status, reward_copper, updated_at)
                     VALUES (?, ?, ?, ?, ?, ?)",
                )
                .bind(key.module_id.as_str())
                .bind(key.character_guid)
                .bind(&key.operation_id)
                .bind(RECEIPT_PENDING_OR_UNKNOWN)
                .bind(reward_copper)
                .bind(now_unix_secs)
                .execute(&mut *tx)
                .await?;
            }
        }

        let updated = sqlx::query("UPDATE characters SET money = money + ? WHERE guid = ?")
            .bind(reward_copper)
            .bind(key.character_guid)
            .execute(&mut *tx)
            .await?;
        if updated.rows_affected() != 1 {
            tx.rollback().await?;
            return Err(ModuleDurableStateError::CharacterNotFound(
                key.character_guid,
            ));
        }

        sqlx::query(
            "UPDATE module_reward_receipt
             SET status = ?, updated_at = ?
             WHERE module_id = ? AND character_guid = ? AND operation_id = ?",
        )
        .bind(RECEIPT_COMMITTED)
        .bind(now_unix_secs)
        .bind(key.module_id.as_str())
        .bind(key.character_guid)
        .bind(&key.operation_id)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(RewardAdmission::Admitted)
    }

    /// Record a `PendingOrUnknown` receipt (e.g., unknown `COMMIT` outcome) so
    /// subsequent attempts and restarts fail closed until explicitly reconciled.
    pub async fn record_pending_or_unknown_receipt(
        &self,
        key: &RewardReceiptKey,
        reward_copper: i64,
        now_unix_secs: i64,
    ) -> Result<(), ModuleDurableStateError> {
        sqlx::query(
            "INSERT INTO module_reward_receipt
                (module_id, character_guid, operation_id, status, reward_copper, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)
             ON DUPLICATE KEY UPDATE status = VALUES(status), updated_at = VALUES(updated_at)",
        )
        .bind(key.module_id.as_str())
        .bind(key.character_guid)
        .bind(&key.operation_id)
        .bind(RECEIPT_PENDING_OR_UNKNOWN)
        .bind(reward_copper)
        .bind(now_unix_secs)
        .execute(self.pool.as_ref())
        .await?;
        Ok(())
    }

    /// Reconcile a receipt as confirmed `RolledBack`, enabling clean retry.
    pub async fn mark_receipt_rolled_back(
        &self,
        key: &RewardReceiptKey,
        now_unix_secs: i64,
    ) -> Result<(), ModuleDurableStateError> {
        sqlx::query(
            "UPDATE module_reward_receipt
             SET status = ?, updated_at = ?
             WHERE module_id = ? AND character_guid = ? AND operation_id = ?",
        )
        .bind(RECEIPT_ROLLED_BACK)
        .bind(now_unix_secs)
        .bind(key.module_id.as_str())
        .bind(key.character_guid)
        .bind(&key.operation_id)
        .execute(self.pool.as_ref())
        .await?;
        Ok(())
    }

    /// Query the persisted receipt status for `key`.
    pub async fn receipt_status(
        &self,
        key: &RewardReceiptKey,
    ) -> Result<Option<RewardReceiptStatus>, ModuleDurableStateError> {
        let raw: Option<u8> = sqlx::query_scalar(
            "SELECT status
             FROM module_reward_receipt
             WHERE module_id = ? AND character_guid = ? AND operation_id = ?",
        )
        .bind(key.module_id.as_str())
        .bind(key.character_guid)
        .bind(&key.operation_id)
        .fetch_optional(self.pool.as_ref())
        .await?;
        raw.map(decode_receipt_status).transpose()
    }
}

#[cfg(test)]
mod tests {
    use wow_module_api::{IncarnationStamp, ObjectGuid, StateScope, StateValue};

    use super::{
        ModuleDurableStateError, decode_executor, decode_value, encode_durable_scope,
        encode_executor, encode_value,
    };

    #[test]
    fn durable_scope_rejects_ephemeral_incarnation_and_encounter_scopes() {
        let inc = StateScope::Incarnation(IncarnationStamp {
            guid: ObjectGuid::create_player(1, 5),
            incarnation: 1,
        });
        assert!(matches!(
            encode_durable_scope(inc),
            Err(ModuleDurableStateError::EphemeralScopeRejected(_))
        ));
        assert!(matches!(
            encode_durable_scope(StateScope::Encounter {
                map_id: 576,
                instance_id: 1,
                encounter_id: 26763,
            }),
            Err(ModuleDurableStateError::EphemeralScopeRejected(_))
        ));
        assert_eq!(
            encode_durable_scope(StateScope::Character(99)).unwrap(),
            (1, 99)
        );
        assert_eq!(
            encode_durable_scope(StateScope::Account(7)).unwrap(),
            (2, 7)
        );
    }

    #[test]
    fn value_and_executor_encoding_round_trip() {
        for value in [
            StateValue::Bool(true),
            StateValue::I64(-42),
            StateValue::U64(999_999),
            StateValue::Text("portable-state".to_owned()),
            StateValue::Bytes(vec![1, 2, 3, 4]),
        ] {
            let (kind, bytes) = encode_value(&value).unwrap();
            assert_eq!(decode_value(kind, bytes).unwrap(), value);
        }
        assert_eq!(
            decode_executor(encode_executor(wow_module_api::ExecutorKind::Native)).unwrap(),
            wow_module_api::ExecutorKind::Native
        );
        assert_eq!(
            decode_executor(encode_executor(wow_module_api::ExecutorKind::Wasm)).unwrap(),
            wow_module_api::ExecutorKind::Wasm
        );
        assert_eq!(
            decode_executor(encode_executor(wow_module_api::ExecutorKind::DynamicNative)).unwrap(),
            wow_module_api::ExecutorKind::DynamicNative
        );
    }
}
