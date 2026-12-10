// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Host-mediated encounter execution and synchronous callback-reentry seam
//! (#583 M2, anchored in `boss_anomalus.cpp:81-170,232-241`,
//! `TemporarySummon.cpp:249-264`, `CreatureAI.cpp:219-242`,
//! `InstanceScript.cpp:374-473`).
//!
//! Modules never hold a live mutable borrow of host or state across a host
//! action: every action executes through [`EncounterHost`], commits its effect
//! atomically, and may synchronously re-enter callbacks (such as
//! `JustSummoned`) while the outer caller observes read-after-action state and
//! stale outer CAS writes are rejected fail-closed.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use wow_core::ObjectGuid;

use crate::ModuleId;
use crate::runtime::ModuleRuntimeHost;
use crate::state::{
    IncarnationStamp, ModuleStateError, StateKey, StateLifecycleEvent, StateRevision, StateScope,
    StateValue,
};

/// Upper bound on synchronous reentry depth (`#583` recursion/depth limit).
pub const MAX_ENCOUNTER_REENTRY_DEPTH: u8 = 8;
/// Upper bound on host actions executed inside one encounter step (`#583` action limit).
pub const MAX_ENCOUNTER_ACTIONS_PER_STEP: usize = 64;

/// Unique identifier for a host-managed encounter timer.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EncounterTimerId(u64);

impl EncounterTimerId {
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

/// Encounter identity pairing map, instance, and boss encounter ID.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct EncounterId {
    pub map_id: u32,
    pub instance_id: u32,
    pub encounter_id: u32,
}

impl EncounterId {
    #[must_use]
    pub const fn state_scope(self) -> StateScope {
        StateScope::Encounter {
            map_id: self.map_id,
            instance_id: self.instance_id,
            encounter_id: self.encounter_id,
        }
    }
}

/// Reason a host-mediated encounter action failed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EncounterActionError {
    State(ModuleStateError),
    SummonFailed { entry: u32, reason: &'static str },
    ReentryDepthExceeded { limit: u8 },
    ActionLimitExceeded { limit: usize },
    TimerDelayInvalid,
}

impl From<ModuleStateError> for EncounterActionError {
    fn from(error: ModuleStateError) -> Self {
        Self::State(error)
    }
}

impl fmt::Display for EncounterActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::State(error) => write!(f, "{error}"),
            Self::SummonFailed { entry, reason } => {
                write!(f, "summon of creature entry {entry} failed: {reason}")
            }
            Self::ReentryDepthExceeded { limit } => {
                write!(f, "encounter callback reentry exceeded depth limit {limit}")
            }
            Self::ActionLimitExceeded { limit } => {
                write!(f, "encounter step exceeded action limit {limit}")
            }
            Self::TimerDelayInvalid => f.write_str("encounter timer delay must be > 0 ms"),
        }
    }
}

impl std::error::Error for EncounterActionError {}

/// Scheduled timer record owned by [`EncounterHost`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScheduledEncounterTimer {
    pub id: EncounterTimerId,
    pub module_id: ModuleId,
    pub encounter: EncounterId,
    pub tag: String,
    pub fire_at_ms: u64,
}

/// One observable world/encounter effect committed by [`EncounterHost`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EncounterCommittedEffect {
    Text {
        module_id: ModuleId,
        encounter: EncounterId,
        text: String,
    },
    Summoned {
        module_id: ModuleId,
        encounter: EncounterId,
        entry: u32,
        stamp: IncarnationStamp,
    },
}

/// Host-side encounter coordinator mediating state reads/writes, summons with
/// synchronous `JustSummoned` reentry, timers, and reset/despawn cleanup.
pub struct EncounterHost {
    runtime: Arc<ModuleRuntimeHost>,
    now_ms: AtomicU64,
    next_timer_id: AtomicU64,
    next_summon_low: AtomicU64,
    timers: std::sync::Mutex<BTreeMap<EncounterTimerId, ScheduledEncounterTimer>>,
    effects: std::sync::Mutex<Vec<EncounterCommittedEffect>>,
}

impl EncounterHost {
    #[must_use]
    pub fn new(runtime: Arc<ModuleRuntimeHost>) -> Self {
        Self {
            runtime,
            now_ms: AtomicU64::new(0),
            next_timer_id: AtomicU64::new(0),
            next_summon_low: AtomicU64::new(100_000),
            timers: std::sync::Mutex::new(BTreeMap::new()),
            effects: std::sync::Mutex::new(Vec::new()),
        }
    }

    #[must_use]
    pub fn runtime(&self) -> &Arc<ModuleRuntimeHost> {
        &self.runtime
    }

    #[must_use]
    pub fn now_ms(&self) -> u64 {
        self.now_ms.load(Ordering::Acquire)
    }

    /// Open a bounded encounter step for `(module_id, encounter)`.
    #[must_use]
    pub fn begin_step<'a>(
        &'a self,
        module_id: &'a ModuleId,
        encounter: EncounterId,
    ) -> EncounterStepContext<'a> {
        EncounterStepContext {
            host: self,
            module_id,
            encounter,
            depth: 0,
            actions: 0,
        }
    }

    /// Advance host encounter clock by `delta_ms` and return all timers that
    /// became due in deterministic `(fire_at_ms, timer_id)` order.
    pub fn advance_time_ms(&self, delta_ms: u64) -> Vec<ScheduledEncounterTimer> {
        let now = self.now_ms.fetch_add(delta_ms, Ordering::AcqRel) + delta_ms;
        let mut timers = self
            .timers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let due_ids: Vec<EncounterTimerId> = timers
            .values()
            .filter(|timer| timer.fire_at_ms <= now)
            .map(|timer| timer.id)
            .collect();
        let mut due: Vec<ScheduledEncounterTimer> = due_ids
            .into_iter()
            .filter_map(|id| timers.remove(&id))
            .collect();
        due.sort_by_key(|timer| (timer.fire_at_ms, timer.id));
        due
    }

    /// Reset an encounter (`CreatureAI::EnterEvadeMode` / `boss_anomalus::Reset`):
    /// disposes all encounter-scoped state and cancels all pending timers for
    /// that encounter.
    pub fn reset_encounter(&self, encounter: EncounterId) -> (usize, usize) {
        let state_removed = self
            .runtime
            .on_lifecycle_event(StateLifecycleEvent::EncounterReset {
                map_id: encounter.map_id,
                instance_id: encounter.instance_id,
                encounter_id: encounter.encounter_id,
            });
        let mut timers = self
            .timers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = timers.len();
        timers.retain(|_, timer| timer.encounter != encounter);
        (state_removed, before - timers.len())
    }

    /// Destroy an entire map instance, clearing all encounter/instance state and
    /// cancelling all timers in that instance.
    pub fn destroy_map_instance(&self, map_id: u32, instance_id: u32) -> (usize, usize) {
        let state_removed =
            self.runtime
                .on_lifecycle_event(StateLifecycleEvent::MapInstanceDestroyed {
                    map_id,
                    instance_id,
                });
        let mut timers = self
            .timers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = timers.len();
        timers.retain(|_, timer| {
            !(timer.encounter.map_id == map_id && timer.encounter.instance_id == instance_id)
        });
        (state_removed, before - timers.len())
    }

    /// Pending timer count across all encounters.
    #[must_use]
    pub fn pending_timer_count(&self) -> usize {
        self.timers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// Snapshot all committed effects in chronological order.
    #[must_use]
    pub fn committed_effects(&self) -> Vec<EncounterCommittedEffect> {
        self.effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Per-step bounded handle passed to encounter callbacks.
///
/// Holds only shared references so nested callbacks (`JustSummoned` reentry)
/// can mutate host-managed state without borrow conflicts or deadlocks.
pub struct EncounterStepContext<'a> {
    host: &'a EncounterHost,
    module_id: &'a ModuleId,
    encounter: EncounterId,
    depth: u8,
    actions: usize,
}

impl<'a> EncounterStepContext<'a> {
    fn record_action(&mut self) -> Result<(), EncounterActionError> {
        if self.actions >= MAX_ENCOUNTER_ACTIONS_PER_STEP {
            return Err(EncounterActionError::ActionLimitExceeded {
                limit: MAX_ENCOUNTER_ACTIONS_PER_STEP,
            });
        }
        self.actions += 1;
        Ok(())
    }

    #[must_use]
    pub fn encounter(&self) -> EncounterId {
        self.encounter
    }

    #[must_use]
    pub fn reentry_depth(&self) -> u8 {
        self.depth
    }

    /// Read encounter-scoped state for the current module (observes read-after-action immediately).
    pub fn get_state(&self, key: &StateKey) -> Result<Option<StateValue>, EncounterActionError> {
        Ok(self
            .host
            .runtime
            .get_state(self.module_id, &self.encounter.state_scope(), key)?)
    }

    /// Read encounter-scoped state together with its CAS revision.
    pub fn get_state_versioned(
        &self,
        key: &StateKey,
    ) -> Result<Option<(StateRevision, StateValue)>, EncounterActionError> {
        Ok(self.host.runtime.get_state_versioned(
            self.module_id,
            &self.encounter.state_scope(),
            key,
        )?)
    }

    /// Write encounter-scoped state for the current module.
    pub fn set_state(
        &mut self,
        key: StateKey,
        value: StateValue,
    ) -> Result<(), EncounterActionError> {
        self.record_action()?;
        self.host
            .runtime
            .set_state(self.module_id, self.encounter.state_scope(), key, value)?;
        Ok(())
    }

    /// Compare-and-set encounter-scoped state, rejecting stale outer writes
    /// after nested callback reentry.
    pub fn compare_and_set_state(
        &mut self,
        key: StateKey,
        expected_revision: Option<StateRevision>,
        value: StateValue,
    ) -> Result<StateRevision, EncounterActionError> {
        self.record_action()?;
        Ok(self.host.runtime.compare_and_set_state(
            self.module_id,
            self.encounter.state_scope(),
            key,
            expected_revision,
            value,
        )?)
    }

    /// Emit an encounter broadcast/announce effect immediately (partial effect
    /// persists even if a subsequent summon fails, matching `boss_anomalus.cpp`).
    pub fn emit_text(&mut self, text: impl Into<String>) -> Result<(), EncounterActionError> {
        self.record_action()?;
        self.host
            .effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(EncounterCommittedEffect::Text {
                module_id: self.module_id.clone(),
                encounter: self.encounter,
                text: text.into(),
            });
        Ok(())
    }

    /// Schedule a host-owned encounter timer (cancelled automatically on reset/instance destroy).
    pub fn schedule_timer(
        &mut self,
        tag: impl Into<String>,
        delay_ms: u64,
    ) -> Result<EncounterTimerId, EncounterActionError> {
        self.record_action()?;
        if delay_ms == 0 {
            return Err(EncounterActionError::TimerDelayInvalid);
        }
        let id = EncounterTimerId(self.host.next_timer_id.fetch_add(1, Ordering::Relaxed) + 1);
        let fire_at_ms = self.host.now_ms().saturating_add(delay_ms);
        self.host
            .timers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                id,
                ScheduledEncounterTimer {
                    id,
                    module_id: self.module_id.clone(),
                    encounter: self.encounter,
                    tag: tag.into(),
                    fire_at_ms,
                },
            );
        Ok(id)
    }

    /// Attempt to summon a creature (`Object.cpp:1956-1972`,
    /// `TemporarySummon.cpp:249-264`).
    ///
    /// - When `allow_summon` is `false`, returns [`EncounterActionError::SummonFailed`]
    ///   without rolling back already-committed partial effects.
    /// - When `allow_summon` is `true`, commits the summon, activates a fresh
    ///   [`IncarnationStamp`], and synchronously invokes `on_just_summoned`
    ///   BEFORE returning — with NO lock or mutable state borrow held across reentry.
    pub fn summon_creature<F>(
        &mut self,
        entry: u32,
        allow_summon: bool,
        on_just_summoned: F,
    ) -> Result<IncarnationStamp, EncounterActionError>
    where
        F: FnOnce(
            &mut EncounterStepContext<'_>,
            IncarnationStamp,
        ) -> Result<(), EncounterActionError>,
    {
        self.record_action()?;
        if !allow_summon {
            return Err(EncounterActionError::SummonFailed {
                entry,
                reason: "map refused creature summon",
            });
        }
        if self.depth >= MAX_ENCOUNTER_REENTRY_DEPTH {
            return Err(EncounterActionError::ReentryDepthExceeded {
                limit: MAX_ENCOUNTER_REENTRY_DEPTH,
            });
        }
        let low = self.host.next_summon_low.fetch_add(1, Ordering::Relaxed) as i64;
        let guid =
            ObjectGuid::create_creature_like_cpp(1, self.encounter.map_id as u16, entry, low);
        let stamp = self.host.runtime.activate_incarnation(guid);
        self.host
            .effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(EncounterCommittedEffect::Summoned {
                module_id: self.module_id.clone(),
                encounter: self.encounter,
                entry,
                stamp,
            });

        let mut nested = EncounterStepContext {
            host: self.host,
            module_id: self.module_id,
            encounter: self.encounter,
            depth: self.depth + 1,
            actions: self.actions,
        };
        on_just_summoned(&mut nested, stamp)?;
        self.actions = nested.actions;
        Ok(stamp)
    }
}
