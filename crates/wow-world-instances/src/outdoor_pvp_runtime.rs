// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.142 global Wintergrasp (`BattlefieldWG`) and Classic/TBC
//! `OutdoorPvP` (`OutdoorPvPMgr`) world-tick runtime (`L16` / `#48`).
//!
//! Single canonical mutex guarding both `WintergraspStateLikeCpp` and
//! `OutdoorPvpManagerLikeCpp` — never nested with `MapManager` or
//! `BG_MATCH_REGISTRY`.

use std::sync::{LazyLock, Mutex};

use crate::bg_match_tracker::BgTeamLikeCpp;
use crate::outdoor_pvp::OutdoorPvpManagerLikeCpp;
use crate::pvp_spawn_runtime::{PvpMapSpawnActionLikeCpp, enqueue_pvp_map_spawn_action_like_cpp};
use crate::wintergrasp::{WgBattleOutcomeLikeCpp, WintergraspStateLikeCpp};

/// Global OutdoorPvP + Wintergrasp world state.
#[derive(Debug, Clone)]
pub struct GlobalOutdoorPvpRuntimeLikeCpp {
    pub wintergrasp: WintergraspStateLikeCpp,
    pub classic_tbc: OutdoorPvpManagerLikeCpp,
}

impl Default for GlobalOutdoorPvpRuntimeLikeCpp {
    fn default() -> Self {
        Self {
            wintergrasp: WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance),
            classic_tbc: OutdoorPvpManagerLikeCpp::default(),
        }
    }
}

/// Summary of state transitions emitted by one periodic `OutdoorPvP` / Wintergrasp tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutdoorPvpTickOutcomeLikeCpp {
    pub wintergrasp_started: bool,
    pub wintergrasp_ended: Option<WgBattleOutcomeLikeCpp>,
    pub terokkar_unlocked: bool,
    pub nagrand_guards_respawned: bool,
}

static GLOBAL_OUTDOOR_PVP_RUNTIME: LazyLock<Mutex<GlobalOutdoorPvpRuntimeLikeCpp>> =
    LazyLock::new(|| Mutex::new(GlobalOutdoorPvpRuntimeLikeCpp::default()));

/// Advance Wintergrasp (`BattlefieldWG::Update`) and Classic/TBC `OutdoorPvPMgr::Update`
/// (Terokkar 6h lock countdown, Nagrand/Halaa 1h defenseless guard respawn) by `diff_ms`.
#[must_use]
pub fn tick_global_outdoor_pvp_like_cpp(diff_ms: u32) -> OutdoorPvpTickOutcomeLikeCpp {
    if diff_ms == 0 {
        return OutdoorPvpTickOutcomeLikeCpp::default();
    }
    let outcome = {
        let Ok(mut state) = GLOBAL_OUTDOOR_PVP_RUNTIME.lock() else {
            return OutdoorPvpTickOutcomeLikeCpp::default();
        };
        let was_war = state.wintergrasp.war_time;
        let wintergrasp_ended = state.wintergrasp.tick_like_cpp(diff_ms);
        let wintergrasp_started = !was_war && state.wintergrasp.war_time;
        let terokkar_unlocked = state.classic_tbc.terokkar.tick_like_cpp(diff_ms);
        let nagrand_guards_respawned = state.classic_tbc.nagrand.tick_like_cpp(diff_ms);
        OutdoorPvpTickOutcomeLikeCpp {
            wintergrasp_started,
            wintergrasp_ended,
            terokkar_unlocked,
            nagrand_guards_respawned,
        }
    };
    if outcome.wintergrasp_started || outcome.wintergrasp_ended.is_some() {
        enqueue_pvp_map_spawn_action_like_cpp(PvpMapSpawnActionLikeCpp::DespawnWgVehicles);
        enqueue_pvp_map_spawn_action_like_cpp(PvpMapSpawnActionLikeCpp::SyncWgTitanRelic {
            open: false,
        });
    }
    outcome
}

/// Breach the Wintergrasp Vault gate and open the Titan Relic GameObject (`192829`).
pub fn wg_runtime_breach_vault_like_cpp() -> bool {
    let breached = GLOBAL_OUTDOOR_PVP_RUNTIME
        .lock()
        .ok()
        .map(|mut s| s.wintergrasp.breach_vault_gate_like_cpp())
        .unwrap_or(false);
    if breached {
        enqueue_pvp_map_spawn_action_like_cpp(PvpMapSpawnActionLikeCpp::SyncWgTitanRelic {
            open: true,
        });
    }
    breached
}

/// Mutate the canonical Wintergrasp / Classic-TBC OutdoorPvP runtime under one lock.
pub fn with_global_outdoor_pvp_mut_like_cpp<R>(
    f: impl FnOnce(&mut GlobalOutdoorPvpRuntimeLikeCpp) -> R,
) -> Option<R> {
    let mut state = GLOBAL_OUTDOOR_PVP_RUNTIME.lock().ok()?;
    Some(f(&mut state))
}

/// Resolve the active Classic/TBC OutdoorPvP zone-control aura spell ID for `(zone_id, team)`.
#[must_use]
pub fn global_outdoor_pvp_zone_buff_like_cpp(zone_id: u32, team: BgTeamLikeCpp) -> Option<u32> {
    let state = GLOBAL_OUTDOOR_PVP_RUNTIME.lock().ok()?;
    state.classic_tbc.zone_buff_for_player_like_cpp(zone_id, team)
}

/// Snapshot Wintergrasp + Classic/TBC OutdoorPvP state.
#[must_use]
pub fn global_outdoor_pvp_snapshot_like_cpp() -> Option<GlobalOutdoorPvpRuntimeLikeCpp> {
    GLOBAL_OUTDOOR_PVP_RUNTIME.lock().ok().map(|s| s.clone())
}

/// Reset the global OutdoorPvP runtime to defaults (for deterministic tests).
pub fn reset_global_outdoor_pvp_for_tests_like_cpp() {
    if let Ok(mut state) = GLOBAL_OUTDOOR_PVP_RUNTIME.lock() {
        *state = GlobalOutdoorPvpRuntimeLikeCpp::default();
    }
}
