// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Bounded canonical queues for `AuraEffect::HandleTriggerSpellOnExpire` (`495`),
//! `HandleTriggerSpellOnHealthPercent` / `Unit::TriggerOnHealthChangeAuras` (`468`),
//! and `HandleTriggerSpellOnPower{Percent,Amount}` / `Unit::TriggerOnPowerChangeAuras`
//! (`328` / `396`).
//!
//! `wow-entities` cannot depend on `wow-data::SpellStore`, so `Unit::set_health` and
//! `Unit::set_power*` record lightweight `(old, new)` vital transitions only while the
//! corresponding watch flag is active (`false` by default = zero overhead), and outer
//! `wow-world-spell` drains and executes the triggered spells strictly outside locks.

use super::AuraSubsystem;
use wow_constants::PowerType;
use wow_core::ObjectGuid;

const MAX_PENDING_AURA_TRIGGERS_LIKE_CPP: usize = 32;

/// One deferred spell cast triggered by an aura expiry or initial vital-threshold
/// `AURA_EFFECT_HANDLE_REAL` application (`495` / `468` / `328` / `396`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingAuraTriggerSpellLikeCpp {
    pub aura_spell_id: i32,
    pub trigger_spell_id: i32,
    pub caster_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
}

impl AuraSubsystem {
    /// Update whether health/power threshold trigger auras (`468` vs `328`/`396`) are
    /// currently present on this `Unit`. Disabling a watch clears its stale transitions.
    pub fn set_vital_trigger_watches_like_cpp(&mut self, watch_health: bool, watch_power: bool) {
        self.watch_health_change_triggers_like_cpp = watch_health;
        self.watch_power_change_triggers_like_cpp = watch_power;
        if !watch_health {
            self.pending_health_change_transitions_like_cpp.clear();
        }
        if !watch_power {
            self.pending_power_change_transitions_like_cpp.clear();
        }
    }

    pub const fn watches_health_change_triggers_like_cpp(&self) -> bool {
        self.watch_health_change_triggers_like_cpp
    }

    pub const fn watches_power_change_triggers_like_cpp(&self) -> bool {
        self.watch_power_change_triggers_like_cpp
    }

    /// Record a canonical `Unit::SetHealth` transition when `468` auras are active.
    pub fn record_health_change_transition_like_cpp(&mut self, old_val: u64, new_val: u64) {
        if self.watch_health_change_triggers_like_cpp
            && old_val != new_val
            && self.pending_health_change_transitions_like_cpp.len()
                < MAX_PENDING_AURA_TRIGGERS_LIKE_CPP
        {
            self.pending_health_change_transitions_like_cpp
                .push((old_val, new_val));
        }
    }

    /// Record a canonical `Unit::SetPower` transition when `328`/`396` auras are active.
    pub fn record_power_change_transition_like_cpp(
        &mut self,
        power: PowerType,
        old_val: i32,
        new_val: i32,
    ) {
        if self.watch_power_change_triggers_like_cpp
            && old_val != new_val
            && self.pending_power_change_transitions_like_cpp.len()
                < MAX_PENDING_AURA_TRIGGERS_LIKE_CPP
        {
            self.pending_power_change_transitions_like_cpp
                .push((power, old_val, new_val));
        }
    }

    /// Enqueue a direct triggered cast (from `495` expiry or `468`/`328`/`396` apply).
    pub fn push_pending_aura_trigger_spell_like_cpp(
        &mut self,
        item: PendingAuraTriggerSpellLikeCpp,
    ) {
        if item.trigger_spell_id > 0
            && self.pending_aura_trigger_spells_like_cpp.len() < MAX_PENDING_AURA_TRIGGERS_LIKE_CPP
        {
            self.pending_aura_trigger_spells_like_cpp.push(item);
        }
    }

    /// Fast O(1) check before taking any outer catalog/execution path.
    pub fn has_pending_aura_trigger_work_like_cpp(&self) -> bool {
        !self.pending_aura_trigger_spells_like_cpp.is_empty()
            || !self.pending_health_change_transitions_like_cpp.is_empty()
            || !self.pending_power_change_transitions_like_cpp.is_empty()
    }

    /// Drain all queued direct aura trigger casts and vital transitions in FIFO order.
    pub fn take_pending_aura_trigger_work_like_cpp(
        &mut self,
    ) -> (
        Vec<PendingAuraTriggerSpellLikeCpp>,
        Vec<(u64, u64)>,
        Vec<(PowerType, i32, i32)>,
    ) {
        (
            std::mem::take(&mut self.pending_aura_trigger_spells_like_cpp),
            std::mem::take(&mut self.pending_health_change_transitions_like_cpp),
            std::mem::take(&mut self.pending_power_change_transitions_like_cpp),
        )
    }
}
