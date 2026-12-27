// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Host-managed namespaced state, incarnation fencing, lifecycle disposal,
//! executor portability, and idempotent reward-receipt contracts (#583 M0).

use std::collections::BTreeMap;
use std::fmt;

use wow_core::ObjectGuid;

use crate::ModuleId;

/// Maximum byte size of a single host-managed state value payload.
pub const MAX_STATE_VALUE_BYTES: usize = 4096;
/// Maximum number of state entries one module may hold simultaneously in memory.
pub const MAX_MODULE_STATE_KEYS: usize = 4096;

/// Which execution adapter runs a registered module (#583, #99, ADR-002).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ExecutorKind {
    /// Compiled-in trusted Rust crate (default).
    #[default]
    Native,
    /// Operator-optional Wasmtime guest (Core Wasm ABI v1 or Component Model WIT).
    Wasm,
    /// Operator-optional dynamically loaded native C-ABI shared library (`cdylib`).
    /// Trusted in-process code (not sandboxed); versioned ABI enables restart-free hot-swap.
    DynamicNative,
}

impl fmt::Display for ExecutorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Native => f.write_str("native"),
            Self::Wasm => f.write_str("wasm"),
            Self::DynamicNative => f.write_str("dynamic_native"),
        }
    }
}

/// Versioned durable state format declared by a stateful module.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StateFormatVersion {
    pub major: u16,
    pub minor: u16,
    /// Whether the serialized state representation is executor-independent
    /// (safe to read across `Native` <-> `Wasm` switches without conversion).
    pub portable: bool,
}

impl fmt::Display for StateFormatVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{} ({})",
            self.major,
            self.minor,
            if self.portable {
                "portable"
            } else {
                "executor-bound"
            }
        )
    }
}

/// Why an executor switch or state format upgrade was refused at startup.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StatePortabilityError {
    UnsupportedExecutorSwitch {
        module_id: ModuleId,
        from: ExecutorKind,
        to: ExecutorKind,
    },
    IncompatibleStateVersion {
        module_id: ModuleId,
        stored: StateFormatVersion,
        declared: StateFormatVersion,
    },
}

impl fmt::Display for StatePortabilityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedExecutorSwitch {
                module_id,
                from,
                to,
            } => write!(
                f,
                "module {module_id} cannot switch executor {from} -> {to} with non-portable durable state"
            ),
            Self::IncompatibleStateVersion {
                module_id,
                stored,
                declared,
            } => write!(
                f,
                "module {module_id} state version {declared} is incompatible with stored {stored}"
            ),
        }
    }
}

impl std::error::Error for StatePortabilityError {}

/// Validate whether a module with existing durable state may start under
/// `target_executor` and `target_version` (#583 state portability gate).
///
/// Switching `Native` <-> `Wasm` requires both stored and declared formats to
/// be explicitly marked `portable = true` and version-compatible (same major,
/// non-regressing minor). Unsupported switches fail closed while retaining
/// existing data and schema history.
pub fn validate_state_portability(
    module_id: &ModuleId,
    stored_executor: ExecutorKind,
    stored_version: StateFormatVersion,
    target_executor: ExecutorKind,
    target_version: StateFormatVersion,
) -> Result<(), StatePortabilityError> {
    if stored_version.major != target_version.major || target_version.minor < stored_version.minor {
        return Err(StatePortabilityError::IncompatibleStateVersion {
            module_id: module_id.clone(),
            stored: stored_version,
            declared: target_version,
        });
    }
    if stored_executor != target_executor && !(stored_version.portable && target_version.portable) {
        return Err(StatePortabilityError::UnsupportedExecutorSwitch {
            module_id: module_id.clone(),
            from: stored_executor,
            to: target_executor,
        });
    }
    Ok(())
}

/// Private incarnation-checked runtime handle pairing a protocol GUID with a
/// monotonically increasing host incarnation counter.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct IncarnationStamp {
    pub guid: ObjectGuid,
    pub incarnation: u64,
}

/// Lifetime scope of a host-managed module state entry.
///
/// Never carries an ECS entity ID; durable scopes key on character/account IDs,
/// while ephemeral scopes bind to incarnation, encounter, or map instance.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum StateScope {
    /// Ephemeral entity/player runtime incarnation; disposed on despawn,
    /// map transfer, logout, or shutdown.
    Incarnation(IncarnationStamp),
    /// Ephemeral encounter state; disposed on encounter reset, instance
    /// destruction, or shutdown.
    Encounter {
        map_id: u32,
        instance_id: u32,
        encounter_id: u32,
    },
    /// Ephemeral map-instance state; disposed on instance destruction or shutdown.
    MapInstance { map_id: u32, instance_id: u32 },
    /// Durable per-character scope (low character GUID counter); retained across
    /// map transfers, logout, and shutdown.
    Character(u64),
    /// Durable per-account scope; retained across logout and shutdown.
    Account(u32),
}

/// Host lifecycle events that automatically dispose ephemeral module state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StateLifecycleEvent {
    EncounterReset {
        map_id: u32,
        instance_id: u32,
        encounter_id: u32,
    },
    EntityDespawn(ObjectGuid),
    PlayerTransfer(ObjectGuid),
    PlayerLogout(ObjectGuid),
    MapInstanceDestroyed {
        map_id: u32,
        instance_id: u32,
    },
    ServerShutdown,
}

/// Validated state key inside one `(ModuleId, StateScope)` namespace.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct StateKey(String);

impl StateKey {
    pub fn new(raw: &str) -> Result<Self, ModuleStateError> {
        if raw.is_empty() || raw.len() > 64 {
            return Err(ModuleStateError::InvalidKey {
                key: raw.to_owned(),
                reason: "length must be 1..=64",
            });
        }
        if !raw
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.' | '-'))
        {
            return Err(ModuleStateError::InvalidKey {
                key: raw.to_owned(),
                reason: "only lowercase ASCII letters, digits, '_', '.', and '-' are allowed",
            });
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Bounded executor-independent state value stored by the host.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StateValue {
    Bool(bool),
    I64(i64),
    U64(u64),
    Text(String),
    Bytes(Vec<u8>),
}

impl StateValue {
    #[must_use]
    pub fn payload_len(&self) -> usize {
        match self {
            Self::Bool(_) => 1,
            Self::I64(_) | Self::U64(_) => 8,
            Self::Text(s) => s.len(),
            Self::Bytes(b) => b.len(),
        }
    }
}

/// Monotonically increasing revision tag for optimistic concurrency control
/// (`outer read -> nested mutation -> stale outer write` rejection).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct StateRevision(u64);

impl StateRevision {
    #[must_use]
    pub const fn from_u64(raw: u64) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// Why a host-managed state operation was rejected.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ModuleStateError {
    InvalidKey {
        key: String,
        reason: &'static str,
    },
    PayloadTooLarge {
        len: usize,
        limit: usize,
    },
    KeyLimitExceeded {
        module_id: ModuleId,
        limit: usize,
    },
    StaleIncarnation {
        guid: ObjectGuid,
        expected: Option<u64>,
        actual: u64,
    },
    StaleRevision {
        expected: StateRevision,
        actual: StateRevision,
    },
}

impl fmt::Display for ModuleStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey { key, reason } => write!(f, "invalid state key {key:?}: {reason}"),
            Self::PayloadTooLarge { len, limit } => {
                write!(f, "state value payload {len} bytes exceeds limit {limit}")
            }
            Self::KeyLimitExceeded { module_id, limit } => {
                write!(f, "module {module_id} exceeded state key limit {limit}")
            }
            Self::StaleIncarnation {
                guid,
                expected,
                actual,
            } => write!(
                f,
                "stale incarnation {actual} for {guid:?} (active: {expected:?})"
            ),
            Self::StaleRevision { expected, actual } => write!(
                f,
                "stale state revision {} (current: {})",
                expected.as_u64(),
                actual.as_u64()
            ),
        }
    }
}

impl std::error::Error for ModuleStateError {}

#[derive(Clone, Debug, Eq, PartialEq)]
struct VersionedStateEntry {
    revision: StateRevision,
    value: StateValue,
}

/// Host-managed, module-namespaced state store enforcing incarnation fencing,
/// payload bounds, optimistic concurrency, and automatic ephemeral scope disposal.
#[derive(Clone, Debug, Default)]
pub struct ModuleStateStore {
    active_incarnations: BTreeMap<ObjectGuid, u64>,
    high_water_incarnations: BTreeMap<ObjectGuid, u64>,
    next_revision: u64,
    entries: BTreeMap<(ModuleId, StateScope, StateKey), VersionedStateEntry>,
}

impl ModuleStateStore {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register or advance the active incarnation for `stamp.guid`.
    ///
    /// Rejects non-advancing or regressed incarnations (even after a prior
    /// despawn, transfer, or logout) so stale handles cannot resurrect an old
    /// incarnation.
    pub fn register_incarnation(
        &mut self,
        stamp: IncarnationStamp,
    ) -> Result<(), ModuleStateError> {
        if let Some(&highest) = self.high_water_incarnations.get(&stamp.guid) {
            if stamp.incarnation <= highest {
                return Err(ModuleStateError::StaleIncarnation {
                    guid: stamp.guid,
                    expected: Some(highest),
                    actual: stamp.incarnation,
                });
            }
            self.entries.retain(|(_, scope, _), _| {
                !matches!(scope, StateScope::Incarnation(old) if old.guid == stamp.guid)
            });
        }
        self.active_incarnations
            .insert(stamp.guid, stamp.incarnation);
        self.high_water_incarnations
            .insert(stamp.guid, stamp.incarnation);
        Ok(())
    }

    fn check_scope(&self, scope: &StateScope) -> Result<(), ModuleStateError> {
        if let StateScope::Incarnation(stamp) = scope {
            let active = self.active_incarnations.get(&stamp.guid).copied();
            if active != Some(stamp.incarnation) {
                return Err(ModuleStateError::StaleIncarnation {
                    guid: stamp.guid,
                    expected: active,
                    actual: stamp.incarnation,
                });
            }
        }
        Ok(())
    }

    fn allocate_revision(&mut self) -> StateRevision {
        self.next_revision = self.next_revision.saturating_add(1);
        StateRevision(self.next_revision)
    }

    /// Read one state value inside `(module_id, scope, key)`.
    pub fn get(
        &self,
        module_id: &ModuleId,
        scope: &StateScope,
        key: &StateKey,
    ) -> Result<Option<&StateValue>, ModuleStateError> {
        Ok(self
            .get_versioned(module_id, scope, key)?
            .map(|(_, value)| value))
    }

    /// Read one state value together with its optimistic-concurrency revision.
    pub fn get_versioned(
        &self,
        module_id: &ModuleId,
        scope: &StateScope,
        key: &StateKey,
    ) -> Result<Option<(StateRevision, &StateValue)>, ModuleStateError> {
        self.check_scope(scope)?;
        Ok(self
            .entries
            .get(&(module_id.clone(), *scope, key.clone()))
            .map(|entry| (entry.revision, &entry.value)))
    }

    /// Write one state value inside `(module_id, scope, key)`, enforcing
    /// incarnation fencing, payload limits, and per-module key caps.
    pub fn set(
        &mut self,
        module_id: &ModuleId,
        scope: StateScope,
        key: StateKey,
        value: StateValue,
    ) -> Result<(), ModuleStateError> {
        self.write_checked(module_id, scope, key, None, value)
            .map(|_| ())
    }

    /// Conditionally write one state value only if its current revision matches
    /// `expected_revision` (`None` requires the key to be absent).
    ///
    /// Rejects stale outer writes after a nested mutation with
    /// [`ModuleStateError::StaleRevision`] without overwriting the newer value.
    pub fn compare_and_set(
        &mut self,
        module_id: &ModuleId,
        scope: StateScope,
        key: StateKey,
        expected_revision: Option<StateRevision>,
        value: StateValue,
    ) -> Result<StateRevision, ModuleStateError> {
        self.write_checked(module_id, scope, key, Some(expected_revision), value)
    }

    fn write_checked(
        &mut self,
        module_id: &ModuleId,
        scope: StateScope,
        key: StateKey,
        expected_revision: Option<Option<StateRevision>>,
        value: StateValue,
    ) -> Result<StateRevision, ModuleStateError> {
        self.check_scope(&scope)?;
        let len = value.payload_len();
        if len > MAX_STATE_VALUE_BYTES {
            return Err(ModuleStateError::PayloadTooLarge {
                len,
                limit: MAX_STATE_VALUE_BYTES,
            });
        }
        let composite = (module_id.clone(), scope, key);
        let current_revision = self.entries.get(&composite).map(|entry| entry.revision);
        if let Some(expected) = expected_revision
            && current_revision != expected
        {
            return Err(ModuleStateError::StaleRevision {
                expected: expected.unwrap_or_default(),
                actual: current_revision.unwrap_or_default(),
            });
        }
        if current_revision.is_none() {
            let module_count = self
                .entries
                .keys()
                .filter(|(owner, _, _)| owner == module_id)
                .count();
            if module_count >= MAX_MODULE_STATE_KEYS {
                return Err(ModuleStateError::KeyLimitExceeded {
                    module_id: module_id.clone(),
                    limit: MAX_MODULE_STATE_KEYS,
                });
            }
        }
        let revision = self.allocate_revision();
        self.entries
            .insert(composite, VersionedStateEntry { revision, value });
        Ok(revision)
    }

    /// Delete one state value inside `(module_id, scope, key)`.
    pub fn remove(
        &mut self,
        module_id: &ModuleId,
        scope: &StateScope,
        key: &StateKey,
    ) -> Result<bool, ModuleStateError> {
        self.check_scope(scope)?;
        Ok(self
            .entries
            .remove(&(module_id.clone(), *scope, key.clone()))
            .is_some())
    }

    /// Apply a host lifecycle event, disposing all matching ephemeral scopes
    /// while preserving durable `Character` and `Account` scopes.
    pub fn apply_lifecycle_event(&mut self, event: StateLifecycleEvent) -> usize {
        let before = self.entries.len();
        match event {
            StateLifecycleEvent::EncounterReset {
                map_id,
                instance_id,
                encounter_id,
            } => {
                self.entries.retain(|(_, scope, _), _| {
                    !matches!(
                        scope,
                        StateScope::Encounter {
                            map_id: m,
                            instance_id: i,
                            encounter_id: e,
                        } if *m == map_id && *i == instance_id && *e == encounter_id
                    )
                });
            }
            StateLifecycleEvent::EntityDespawn(guid)
            | StateLifecycleEvent::PlayerTransfer(guid)
            | StateLifecycleEvent::PlayerLogout(guid) => {
                self.active_incarnations.remove(&guid);
                self.entries.retain(|(_, scope, _), _| {
                    !matches!(scope, StateScope::Incarnation(stamp) if stamp.guid == guid)
                });
            }
            StateLifecycleEvent::MapInstanceDestroyed {
                map_id,
                instance_id,
            } => {
                self.entries.retain(|(_, scope, _), _| {
                    !matches!(
                        scope,
                        StateScope::Encounter { map_id: m, instance_id: i, .. }
                        | StateScope::MapInstance { map_id: m, instance_id: i }
                            if *m == map_id && *i == instance_id
                    )
                });
            }
            StateLifecycleEvent::ServerShutdown => {
                self.active_incarnations.clear();
                self.high_water_incarnations.clear();
                self.entries.retain(|(_, scope, _), _| {
                    matches!(scope, StateScope::Character(_) | StateScope::Account(_))
                });
            }
        }
        before - self.entries.len()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Unique idempotency key for a module-triggered durable reward (#583 §4).
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct RewardReceiptKey {
    pub module_id: ModuleId,
    pub character_guid: u64,
    pub operation_id: String,
}

/// Durable receipt state tracking commit, rollback, and unknown-COMMIT recovery.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RewardReceiptStatus {
    /// Operation started; outcome not yet confirmed (or `COMMIT` outcome unknown).
    PendingOrUnknown,
    /// Confirmed committed; retries must suppress duplicate grant.
    Committed,
    /// Confirmed rolled back; eligible for clean retry.
    RolledBack,
}

/// Admission decision returned by [`RewardReceiptLedger::begin`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RewardAdmission {
    /// Proceed with executing the reward transaction.
    Admitted,
    /// Already committed — suppress duplicate reward grant.
    AlreadyCommitted,
    /// In-flight or unknown `COMMIT` — fail closed until reconciled.
    FencedPendingOrUnknown,
}

/// In-memory projection of the idempotent reward-receipt state machine.
///
/// Mirrors the durable receipt invariant required by `#583`: a committed or
/// unknown-COMMIT operation never grants a second reward on retry or restart,
/// whereas a confirmed rollback remains safely retryable.
#[derive(Clone, Debug, Default)]
pub struct RewardReceiptLedger {
    receipts: BTreeMap<RewardReceiptKey, RewardReceiptStatus>,
}

impl RewardReceiptLedger {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin(&mut self, key: RewardReceiptKey) -> RewardAdmission {
        match self.receipts.get(&key).copied() {
            Some(RewardReceiptStatus::Committed) => RewardAdmission::AlreadyCommitted,
            Some(RewardReceiptStatus::PendingOrUnknown) => RewardAdmission::FencedPendingOrUnknown,
            Some(RewardReceiptStatus::RolledBack) | None => {
                self.receipts
                    .insert(key, RewardReceiptStatus::PendingOrUnknown);
                RewardAdmission::Admitted
            }
        }
    }

    pub fn mark_committed(&mut self, key: &RewardReceiptKey) {
        self.receipts
            .insert(key.clone(), RewardReceiptStatus::Committed);
    }

    pub fn mark_rolled_back(&mut self, key: &RewardReceiptKey) {
        self.receipts
            .insert(key.clone(), RewardReceiptStatus::RolledBack);
    }

    #[must_use]
    pub fn status(&self, key: &RewardReceiptKey) -> Option<RewardReceiptStatus> {
        self.receipts.get(key).copied()
    }
}
