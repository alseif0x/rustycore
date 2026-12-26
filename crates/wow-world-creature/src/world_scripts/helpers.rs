// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Per-entity runtime scratch state, lock-safe state table, deterministic
//! splitmix64 RNG helpers (zero external crate dependencies), and 2D/3D
//! distance utilities for Track B2/B3 world scripts.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex};

use wow_core::{ObjectGuid, Position};

const SPLITMIX64_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const SPLITMIX64_MIX1: u64 = 0xBF58_476D_1CE4_E5B9;
const SPLITMIX64_MIX2: u64 = 0x94D0_49BB_1331_11EB;

/// Mutable per-entity scratch state mirroring C++ `EventMap` + member fields on
/// `CreatureAI`, `GameObjectAI`, and `AreaTriggerAI` instances.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldScriptEntityStateLikeCpp {
    /// Active `(event_id, remaining_ms)` timers (`EventMap`).
    pub events: Vec<(u32, u32)>,
    pub phase: u8,
    pub i32_slots: [i32; 8],
    pub u32_slots: [u32; 8],
    pub f32_slots: [f32; 4],
    pub guid_slots: [ObjectGuid; 4],
    pub tracked_guids: Vec<ObjectGuid>,
    pub flag_bits: u64,
    pub bool_flags: u32,
}

impl WorldScriptEntityStateLikeCpp {
    /// Schedule one `(event_id, delay_ms)` entry (`EventMap::ScheduleEvent`).
    pub fn schedule_event(&mut self, event_id: u32, delay_ms: u32) {
        self.events.push((event_id, delay_ms));
    }

    /// Replace any existing timer(s) for `event_id` and schedule `(event_id, delay_ms)`
    /// (`EventMap::RescheduleEvent`).
    pub fn reschedule_event(&mut self, event_id: u32, delay_ms: u32) {
        self.cancel_event(event_id);
        self.events.push((event_id, delay_ms));
    }

    /// Remove all scheduled timers matching `event_id` (`EventMap::CancelEvent`).
    pub fn cancel_event(&mut self, event_id: u32) {
        self.events.retain(|&(id, _)| id != event_id);
    }

    /// Clear every pending timer (`EventMap::Reset`).
    pub fn clear_events(&mut self) {
        self.events.clear();
    }

    /// Advance all timers by `diff_ms`, removing and returning every due
    /// `event_id` in registration order (`EventMap::Update` + `ExecuteEvent`).
    pub fn update_events(&mut self, diff_ms: u32) -> Vec<u32> {
        let mut due = Vec::new();
        let mut idx = 0usize;
        while idx < self.events.len() {
            let (event_id, remaining) = self.events[idx];
            let next = remaining.saturating_sub(diff_ms);
            if next == 0 {
                due.push(event_id);
                self.events.remove(idx);
            } else {
                self.events[idx].1 = next;
                idx += 1;
            }
        }
        due
    }

    /// Set or clear bit `bit` (`0..64`) in `flag_bits`.
    pub fn set_flag(&mut self, bit: u8, enabled: bool) {
        if bit >= 64 {
            return;
        }
        let mask = 1u64 << u32::from(bit);
        if enabled {
            self.flag_bits |= mask;
        } else {
            self.flag_bits &= !mask;
        }
    }

    /// Returns `true` iff bit `bit` (`0..64`) is set in `flag_bits`.
    #[must_use]
    pub const fn has_flag(&self, bit: u8) -> bool {
        if bit >= 64 {
            return false;
        }
        (self.flag_bits & (1u64 << (bit as u32))) != 0
    }

    /// Set or clear bit `bit` (`0..32`) in `bool_flags`.
    pub fn set_bool_flag(&mut self, bit: u8, enabled: bool) {
        if bit >= 32 {
            return;
        }
        let mask = 1u32 << u32::from(bit);
        if enabled {
            self.bool_flags |= mask;
        } else {
            self.bool_flags &= !mask;
        }
    }

    /// Returns `true` iff bit `bit` (`0..32`) is set in `bool_flags`.
    #[must_use]
    pub const fn has_bool_flag(&self, bit: u8) -> bool {
        if bit >= 32 {
            return false;
        }
        (self.bool_flags & (1u32 << (bit as u32))) != 0
    }

    /// Record `guid` in `tracked_guids` if absent. Returns `true` when newly
    /// inserted (`std::unordered_set::insert().second`).
    pub fn track_guid_once(&mut self, guid: ObjectGuid) -> bool {
        if self.tracked_guids.contains(&guid) {
            return false;
        }
        self.tracked_guids.push(guid);
        true
    }

    /// Clear `tracked_guids`.
    pub fn clear_tracked_guids(&mut self) {
        self.tracked_guids.clear();
    }

    /// Reset all runtime slots, timers, phase, and flags back to default.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Lock-safe process-wide (or test-local) per-entity state table.
///
/// Lock discipline: the internal `Mutex` is ONLY held for O(1) entry mutation
/// or removal and is NEVER held across `MapManager` locks, `.await`, I/O, or
/// packet delivery.
#[derive(Debug, Default)]
pub struct WorldScriptStateTableLikeCpp {
    entries: Mutex<HashMap<ObjectGuid, WorldScriptEntityStateLikeCpp>>,
}

impl WorldScriptStateTableLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Borrow or initialize the entity state for `guid`.
    pub fn with_state_mut<R>(
        &self,
        guid: ObjectGuid,
        f: impl FnOnce(&mut WorldScriptEntityStateLikeCpp) -> R,
    ) -> R {
        if let Ok(mut guard) = self.entries.lock() {
            let entry = guard.entry(guid).or_default();
            f(entry)
        } else {
            let mut fallback = WorldScriptEntityStateLikeCpp::default();
            f(&mut fallback)
        }
    }

    /// Clone the current state for `guid`, if present.
    #[must_use]
    pub fn get_cloned(&self, guid: ObjectGuid) -> Option<WorldScriptEntityStateLikeCpp> {
        self.entries.lock().ok()?.get(&guid).cloned()
    }

    /// Remove the state for `guid` on despawn / removal.
    pub fn remove(&self, guid: ObjectGuid) -> bool {
        self.entries
            .lock()
            .is_ok_and(|mut guard| guard.remove(&guid).is_some())
    }

    /// Returns `true` iff `guid` currently has an allocated state record.
    #[must_use]
    pub fn contains(&self, guid: ObjectGuid) -> bool {
        self.entries
            .lock()
            .is_ok_and(|guard| guard.contains_key(&guid))
    }

    /// Number of tracked entities currently stored.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.lock().map_or(0, |guard| guard.len())
    }

    /// Returns `true` iff no entity state records are stored.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Remove every entry from this table.
    pub fn clear(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.clear();
        }
    }
}

static GLOBAL_WORLD_SCRIPT_STATES: LazyLock<WorldScriptStateTableLikeCpp> =
    LazyLock::new(WorldScriptStateTableLikeCpp::new);

/// Access the process-wide [`WorldScriptStateTableLikeCpp`].
#[must_use]
pub fn global_world_script_state_table_like_cpp() -> &'static WorldScriptStateTableLikeCpp {
    &GLOBAL_WORLD_SCRIPT_STATES
}

/// Borrow or initialize global world-script state for `guid`.
pub fn with_world_script_state_mut_like_cpp<R>(
    guid: ObjectGuid,
    f: impl FnOnce(&mut WorldScriptEntityStateLikeCpp) -> R,
) -> R {
    GLOBAL_WORLD_SCRIPT_STATES.with_state_mut(guid, f)
}

/// Clone global world-script state for `guid`, if present.
#[must_use]
pub fn get_world_script_state_like_cpp(guid: ObjectGuid) -> Option<WorldScriptEntityStateLikeCpp> {
    GLOBAL_WORLD_SCRIPT_STATES.get_cloned(guid)
}

/// Remove global world-script state for `guid` when an entity despawns/removes.
pub fn cleanup_world_script_state_like_cpp(guid: ObjectGuid) -> bool {
    GLOBAL_WORLD_SCRIPT_STATES.remove(guid)
}

static WORLD_SCRIPT_RNG_STATE: AtomicU64 = AtomicU64::new(SPLITMIX64_GAMMA);

/// Pure stateless `SplitMix64` mixer (`(seed) -> mixed_u64`).
#[must_use]
pub const fn splitmix64_mix_like_cpp(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(SPLITMIX64_MIX1);
    z = (z ^ (z >> 27)).wrapping_mul(SPLITMIX64_MIX2);
    z ^ (z >> 31)
}

/// Deterministic `SplitMix64` `u32` generator (lock-free, no external `rand` crate).
#[must_use]
pub fn world_script_rng_u32_like_cpp() -> u32 {
    let raw = WORLD_SCRIPT_RNG_STATE
        .fetch_add(SPLITMIX64_GAMMA, Ordering::Relaxed)
        .wrapping_add(SPLITMIX64_GAMMA);
    (splitmix64_mix_like_cpp(raw) >> 32) as u32
}

/// Deterministic inclusive range roll `[min, max]` mirroring C++ `urand(min, max)`.
#[must_use]
pub fn world_script_rng_range_like_cpp(min: u32, max: u32) -> u32 {
    if min >= max {
        return min;
    }
    let span = u64::from(max - min) + 1;
    let offset = (u64::from(world_script_rng_u32_like_cpp()) % span) as u32;
    min.saturating_add(offset)
}

/// Deterministic percentage chance roll (`0..=100`) mirroring C++ `roll_chance_i`.
#[must_use]
pub fn world_script_roll_chance_like_cpp(chance_pct: u32) -> bool {
    if chance_pct == 0 {
        return false;
    }
    if chance_pct >= 100 {
        return true;
    }
    world_script_rng_range_like_cpp(0, 99) < chance_pct
}

/// Deterministic seed helper for reproducible world-script unit tests.
pub fn seed_world_script_rng_like_cpp(seed: u64) {
    WORLD_SCRIPT_RNG_STATE.store(seed, Ordering::Relaxed);
}

/// 2D horizontal distance between two world positions.
#[must_use]
pub fn distance_2d_like_cpp(a: Position, b: Position) -> f32 {
    a.distance_2d(&b)
}

/// 3D Euclidean distance between two world positions.
#[must_use]
pub fn distance_3d_like_cpp(a: Position, b: Position) -> f32 {
    a.distance(&b)
}
