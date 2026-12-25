// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Single-authority read-only probe bridge for `InstanceScript` combat-resurrection
//! cast gating (`SpellInfo::CheckTarget`, `SpellInfo.cpp:2320-2325`).
//!
//! `wow-world-instances` owns the canonical `INSTANCE_SCRIPT_REGISTRY` and registers
//! an immutable function pointer here on first script registration so `wow-world-spell`
//! (below `wow-world-instances` in the workspace DAG) can query exhaustion without a
//! second mutable mirror or cyclic crate edge.

use std::sync::OnceLock;

use wow_core::ObjectGuid;

type CombatResExhaustedProbeFn = fn(u16, u32) -> bool;
type PlayerInProgressBgProbeFn = fn(ObjectGuid) -> bool;

static COMBAT_RES_EXHAUSTED_PROBE: OnceLock<CombatResExhaustedProbeFn> = OnceLock::new();
static PLAYER_IN_PROGRESS_BG_PROBE: OnceLock<PlayerInProgressBgProbeFn> = OnceLock::new();

/// Register the canonical `INSTANCE_SCRIPT_REGISTRY` exhaustion probe (idempotent).
pub fn register_combat_resurrection_exhausted_probe_like_cpp(probe: CombatResExhaustedProbeFn) {
    let _ = COMBAT_RES_EXHAUSTED_PROBE.set(probe);
}

/// Returns `true` iff `instance_id != 0` and the registered canonical `InstanceScript`
/// reports `IsEncounterInProgress() && GetCombatResurrectionCharges() == 0`
/// (`SpellInfo.cpp:2324`). Caller must NOT hold `MapManager`.
#[must_use]
pub fn is_combat_resurrection_exhausted_like_cpp(map_id: u16, instance_id: u32) -> bool {
    instance_id != 0
        && COMBAT_RES_EXHAUSTED_PROBE
            .get()
            .is_some_and(|probe| probe(map_id, instance_id))
}

/// Register the canonical `BG_MATCH_REGISTRY` in-progress Battleground/Arena probe
/// (`Spell.cpp:6453-6455`, idempotent).
pub fn register_player_in_progress_bg_probe_like_cpp(probe: PlayerInProgressBgProbeFn) {
    let _ = PLAYER_IN_PROGRESS_BG_PROBE.set(probe);
}

/// Returns `true` iff `player_guid` is currently an active participant in a
/// `STATUS_IN_PROGRESS` Battleground or Arena match (`Spell.cpp:6453-6455`).
/// Caller must NOT hold `BG_MATCH_REGISTRY`.
#[must_use]
pub fn is_player_in_progress_battleground_like_cpp(player_guid: ObjectGuid) -> bool {
    !player_guid.is_empty()
        && PLAYER_IN_PROGRESS_BG_PROBE
            .get()
            .is_some_and(|probe| probe(player_guid))
}
