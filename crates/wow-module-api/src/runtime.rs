// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Shared thread-safe host runtime backing stateful modules (#583 M2).
//!
//! All locks in [`ModuleRuntimeHost`] are strictly leaf-scoped: every method
//! acquires its mutex, updates or clones owned data, and releases the lock
//! before returning. No guard is ever held across a module callback, reentry,
//! I/O, or `.await`.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use wow_core::ObjectGuid;

use crate::ModuleId;
use crate::state::{
    ExecutorKind, IncarnationStamp, ModuleStateError, ModuleStateStore, RewardAdmission,
    RewardReceiptKey, RewardReceiptLedger, RewardReceiptStatus, StateFormatVersion, StateKey,
    StateLifecycleEvent, StatePortabilityError, StateRevision, StateScope, StateValue,
    validate_state_portability,
};

/// Process-owned host runtime mediating module state, incarnation allocation,
/// lifecycle disposal, executor state portability, and idempotent reward receipts.
#[derive(Debug, Default)]
pub struct ModuleRuntimeHost {
    next_incarnation: AtomicU64,
    state: Mutex<ModuleStateStore>,
    receipts: Mutex<RewardReceiptLedger>,
    state_formats: Mutex<BTreeMap<ModuleId, (ExecutorKind, StateFormatVersion)>>,
}

impl ModuleRuntimeHost {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, ModuleStateStore> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_receipts(&self) -> std::sync::MutexGuard<'_, RewardReceiptLedger> {
        self.receipts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_formats(
        &self,
    ) -> std::sync::MutexGuard<'_, BTreeMap<ModuleId, (ExecutorKind, StateFormatVersion)>> {
        self.state_formats
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Allocate the next monotone incarnation for `guid` and register it in the
    /// state store, disposing any prior incarnation state for `guid`.
    pub fn activate_incarnation(&self, guid: ObjectGuid) -> IncarnationStamp {
        let incarnation = self.next_incarnation.fetch_add(1, Ordering::Relaxed) + 1;
        let stamp = IncarnationStamp { guid, incarnation };
        let mut store = self.lock_state();
        let _ = store.register_incarnation(stamp);
        stamp
    }

    /// Register an explicit incarnation stamp (rejects stale or regressed stamps).
    pub fn register_incarnation(&self, stamp: IncarnationStamp) -> Result<(), ModuleStateError> {
        self.lock_state().register_incarnation(stamp)
    }

    /// Validate and record a module's durable state format against any prior
    /// stored format/executor. Unsupported `Native <-> Wasm` switches or
    /// incompatible versions fail closed without overwriting the prior record.
    pub fn activate_state_format(
        &self,
        module_id: &ModuleId,
        executor: ExecutorKind,
        format: StateFormatVersion,
    ) -> Result<(), StatePortabilityError> {
        let mut formats = self.lock_formats();
        if let Some(&(stored_executor, stored_version)) = formats.get(module_id) {
            validate_state_portability(
                module_id,
                stored_executor,
                stored_version,
                executor,
                format,
            )?;
        }
        formats.insert(module_id.clone(), (executor, format));
        Ok(())
    }

    /// Read a cloned state value inside `(module_id, scope, key)`.
    pub fn get_state(
        &self,
        module_id: &ModuleId,
        scope: &StateScope,
        key: &StateKey,
    ) -> Result<Option<StateValue>, ModuleStateError> {
        Ok(self.lock_state().get(module_id, scope, key)?.cloned())
    }

    /// Read a cloned state value together with its optimistic-concurrency revision.
    pub fn get_state_versioned(
        &self,
        module_id: &ModuleId,
        scope: &StateScope,
        key: &StateKey,
    ) -> Result<Option<(StateRevision, StateValue)>, ModuleStateError> {
        Ok(self
            .lock_state()
            .get_versioned(module_id, scope, key)?
            .map(|(rev, val)| (rev, val.clone())))
    }

    /// Unconditionally write one state value inside `(module_id, scope, key)`.
    pub fn set_state(
        &self,
        module_id: &ModuleId,
        scope: StateScope,
        key: StateKey,
        value: StateValue,
    ) -> Result<(), ModuleStateError> {
        self.lock_state().set(module_id, scope, key, value)
    }

    /// Optimistically write one state value only if its current revision matches
    /// `expected_revision`.
    pub fn compare_and_set_state(
        &self,
        module_id: &ModuleId,
        scope: StateScope,
        key: StateKey,
        expected_revision: Option<StateRevision>,
        value: StateValue,
    ) -> Result<StateRevision, ModuleStateError> {
        self.lock_state()
            .compare_and_set(module_id, scope, key, expected_revision, value)
    }

    /// Remove one state value inside `(module_id, scope, key)`.
    pub fn remove_state(
        &self,
        module_id: &ModuleId,
        scope: &StateScope,
        key: &StateKey,
    ) -> Result<bool, ModuleStateError> {
        self.lock_state().remove(module_id, scope, key)
    }

    /// Apply a host lifecycle event, automatically disposing matching ephemeral
    /// scopes while preserving durable `Character` and `Account` state.
    pub fn on_lifecycle_event(&self, event: StateLifecycleEvent) -> usize {
        self.lock_state().apply_lifecycle_event(event)
    }

    /// Number of state entries currently held across all modules and scopes.
    #[must_use]
    pub fn state_entry_count(&self) -> usize {
        self.lock_state().len()
    }

    /// Begin an idempotent durable reward operation under the host receipt fence.
    pub fn begin_reward_receipt(&self, key: RewardReceiptKey) -> RewardAdmission {
        self.lock_receipts().begin(key)
    }

    /// Mark a reward receipt as confirmed committed (suppresses future duplicates).
    pub fn commit_reward_receipt(&self, key: &RewardReceiptKey) {
        self.lock_receipts().mark_committed(key);
    }

    /// Mark a reward receipt as confirmed rolled back (allows clean retry).
    pub fn rollback_reward_receipt(&self, key: &RewardReceiptKey) {
        self.lock_receipts().mark_rolled_back(key);
    }

    /// Query the current status of a reward receipt.
    #[must_use]
    pub fn reward_receipt_status(&self, key: &RewardReceiptKey) -> Option<RewardReceiptStatus> {
        self.lock_receipts().status(key)
    }
}
