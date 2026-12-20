// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.142 live Battleground objective runtime and match-completion
//! dispatcher (`Battleground.cpp`, `Battleground{WS,AB,EY,AV,SA,IC}.cpp`, `L16` / `#48`).
//!
//! Shares the single canonical `BG_MATCH_REGISTRY` mutex from [`crate::bg_match_tracker`]
//! so objective ticks, interactive objective actions, score updates, and match-end
//! snapshots never nest locks.

use std::collections::HashMap;

use wow_core::ObjectGuid;
use wow_world_core::session::connection_identity::unix_now;

use crate::bg_match_tracker::{
    BG_LOSER_BONUS_HONOR_LIKE_CPP, BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BG_MAP_ARATHI_BASIN_LIKE_CPP,
    BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP,
    BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, BG_MAP_WARSONG_GULCH_LIKE_CPP,
    BG_MATCH_REGISTRY, BG_TIME_AUTOCLOSE_MS_LIKE_CPP, BG_WINNER_BONUS_HONOR_LIKE_CPP,
    BgMatchStateLikeCpp, BgMatchStatusLikeCpp, BgPlayerScoreLikeCpp, BgTeamLikeCpp,
};
use crate::bg_objectives::{
    AbObjectivesStateLikeCpp, EyObjectivesStateLikeCpp, WsgObjectivesStateLikeCpp,
};
use crate::bg_objectives_av::{AvNodeLikeCpp, AvObjectivesStateLikeCpp};
use crate::bg_objectives_sota_ioc::{
    IocNodeLikeCpp, IocObjectivesStateLikeCpp, SotaGateLikeCpp, SotaObjectivesStateLikeCpp,
};

/// Typed per-map Battleground objective state machine embedded inside [`BgMatchStateLikeCpp`].
#[derive(Debug, Clone)]
pub enum BgObjectivesRuntimeLikeCpp {
    Wsg(WsgObjectivesStateLikeCpp),
    Ab(AbObjectivesStateLikeCpp),
    Ey(EyObjectivesStateLikeCpp),
    Av(AvObjectivesStateLikeCpp),
    Sota(SotaObjectivesStateLikeCpp),
    Ioc(IocObjectivesStateLikeCpp),
}

impl BgObjectivesRuntimeLikeCpp {
    /// Construct the C++ 3.4.3 objective state machine for `map_id`, if it is one of
    /// the 6 WotLK battlegrounds.
    #[must_use]
    pub fn for_map_id_like_cpp(map_id: u16) -> Option<Self> {
        match map_id {
            BG_MAP_WARSONG_GULCH_LIKE_CPP => Some(Self::Wsg(WsgObjectivesStateLikeCpp::default())),
            BG_MAP_ARATHI_BASIN_LIKE_CPP => Some(Self::Ab(AbObjectivesStateLikeCpp::default())),
            BG_MAP_EYE_OF_THE_STORM_LIKE_CPP => Some(Self::Ey(EyObjectivesStateLikeCpp::default())),
            BG_MAP_ALTERAC_VALLEY_LIKE_CPP => Some(Self::Av(AvObjectivesStateLikeCpp::new_like_cpp())),
            BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP => {
                Some(Self::Sota(SotaObjectivesStateLikeCpp::new(BgTeamLikeCpp::Alliance)))
            }
            BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP => Some(Self::Ioc(IocObjectivesStateLikeCpp::default())),
            _ => None,
        }
    }

    /// Advance active objective timers and resource ticks by `diff_ms`.
    pub fn tick_like_cpp(
        &mut self,
        bg: &mut BgMatchStateLikeCpp,
        diff_ms: u32,
        now_secs: i64,
    ) {
        if bg.status == BgMatchStatusLikeCpp::WaitLeave {
            return;
        }
        match self {
            Self::Wsg(wsg) => wsg.tick_like_cpp(diff_ms),
            Self::Ab(ab) => ab.tick_like_cpp(bg, diff_ms),
            Self::Ey(ey) => ey.tick_like_cpp(bg, diff_ms),
            Self::Av(av) => {
                let _ = av.tick_like_cpp(diff_ms, bg, now_secs);
            }
            Self::Sota(sota) => {
                let _ = sota.tick_like_cpp(bg, diff_ms, now_secs);
            }
            Self::Ioc(ioc) => ioc.tick_like_cpp(bg, diff_ms),
        }
    }
}

/// Snapshot emitted once when a Battleground transitions to `WaitLeave`
/// (`Battleground::EndBattleground`, `Battleground.cpp:642-805`).
#[derive(Debug, Clone)]
pub struct BgMatchEndEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub winner: BgTeamLikeCpp,
    pub duration_secs: i32,
    pub team_scores: [u32; 2],
    pub winner_bonus_honor: u32,
    pub loser_bonus_honor: u32,
    pub players: HashMap<ObjectGuid, BgPlayerScoreLikeCpp>,
}

/// Snapshot of an active or recently finished Battleground instance.
#[derive(Debug, Clone)]
pub struct BgMatchRuntimeSnapshotLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub status: BgMatchStatusLikeCpp,
    pub winner: Option<BgTeamLikeCpp>,
    pub team_scores: [u32; 2],
    pub end_broadcast_dispatched: bool,
    pub autoclose_remaining_ms: u32,
}

fn ensure_bg_match_mut(
    matches: &mut HashMap<(u16, u32), BgMatchStateLikeCpp>,
    map_id: u16,
    instance_id: u32,
    now_secs: i64,
) -> &mut BgMatchStateLikeCpp {
    matches
        .entry((map_id, instance_id))
        .or_insert_with(|| BgMatchStateLikeCpp::new(map_id, instance_id, now_secs))
}

/// Advance all live Battleground objective engines, emit once-per-match end events
/// for newly completed matches, and retire expired `WaitLeave` instances after
/// `TIME_AUTOCLOSE_BATTLEGROUND` (`120_000 ms`).
#[must_use]
pub fn tick_global_bg_matches_like_cpp(diff_ms: u32) -> Vec<BgMatchEndEventLikeCpp> {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return Vec::new();
    };
    let now_secs = unix_now();
    let mut newly_ended = Vec::new();
    let mut expired_keys = Vec::new();

    for (&key, bg) in &mut reg.matches {
        if bg.status != BgMatchStatusLikeCpp::WaitLeave {
            if let Some(mut objectives) = bg.objectives.take() {
                objectives.tick_like_cpp(bg, diff_ms, now_secs);
                bg.objectives = Some(objectives);
            }
        }
        if bg.status == BgMatchStatusLikeCpp::WaitLeave {
            if !bg.end_broadcast_dispatched {
                bg.end_broadcast_dispatched = true;
                bg.autoclose_remaining_ms = BG_TIME_AUTOCLOSE_MS_LIKE_CPP;
                if let Some(winner) = bg.winner {
                    let duration = bg
                        .ended_at_secs
                        .unwrap_or(now_secs)
                        .saturating_sub(bg.started_at_secs)
                        .clamp(0, i32::MAX as i64) as i32;
                    newly_ended.push(BgMatchEndEventLikeCpp {
                        map_id: bg.map_id,
                        instance_id: bg.instance_id,
                        winner,
                        duration_secs: duration,
                        team_scores: bg.team_scores,
                        winner_bonus_honor: BG_WINNER_BONUS_HONOR_LIKE_CPP,
                        loser_bonus_honor: BG_LOSER_BONUS_HONOR_LIKE_CPP,
                        players: bg.players.clone(),
                    });
                }
            } else {
                bg.autoclose_remaining_ms = bg.autoclose_remaining_ms.saturating_sub(diff_ms);
                if bg.autoclose_remaining_ms == 0 {
                    expired_keys.push(key);
                }
            }
        }
    }

    for key in expired_keys {
        reg.matches.remove(&key);
    }
    newly_ended
}

/// Inspect a live Battleground match's current status/scores/timers.
#[must_use]
pub fn bg_runtime_match_snapshot_like_cpp(
    map_id: u16,
    instance_id: u32,
) -> Option<BgMatchRuntimeSnapshotLikeCpp> {
    let reg = BG_MATCH_REGISTRY.lock().ok()?;
    let bg = reg.matches.get(&(map_id, instance_id))?;
    Some(BgMatchRuntimeSnapshotLikeCpp {
        map_id: bg.map_id,
        instance_id: bg.instance_id,
        status: bg.status,
        winner: bg.winner,
        team_scores: bg.team_scores,
        end_broadcast_dispatched: bg.end_broadcast_dispatched,
        autoclose_remaining_ms: bg.autoclose_remaining_ms,
    })
}

/// Interactive Warsong Gulch flag click (pickup enemy flag or return own dropped flag).
pub fn bg_runtime_wsg_interact_flag_like_cpp(
    instance_id: u32,
    player_guid: ObjectGuid,
    player_team: BgTeamLikeCpp,
    flag_owner_team: BgTeamLikeCpp,
) -> Result<Option<u32>, &'static str> {
    let mut reg = BG_MATCH_REGISTRY
        .lock()
        .map_err(|_| "BG match registry poisoned")?;
    let bg = ensure_bg_match_mut(&mut reg.matches, BG_MAP_WARSONG_GULCH_LIKE_CPP, instance_id, unix_now());
    let Some(mut obj) = bg.objectives.take() else {
        return Err("WSG objective state missing");
    };
    let res = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Wsg(wsg) => {
            wsg.interact_flag_like_cpp(bg, player_guid, player_team, flag_owner_team)
        }
        _ => Err("not a WSG instance"),
    };
    bg.objectives = Some(obj);
    res
}

/// Interactive Warsong Gulch flag capture in own flag room (reaches `WaitLeave` at 3 captures).
pub fn bg_runtime_wsg_capture_flag_like_cpp(
    instance_id: u32,
    carrier_guid: ObjectGuid,
    carrier_team: BgTeamLikeCpp,
) -> bool {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let bg = ensure_bg_match_mut(&mut reg.matches, BG_MAP_WARSONG_GULCH_LIKE_CPP, instance_id, unix_now());
    let Some(mut obj) = bg.objectives.take() else {
        return false;
    };
    let captured = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Wsg(wsg) => {
            wsg.try_capture_flag_like_cpp(bg, carrier_guid, carrier_team)
        }
        _ => false,
    };
    bg.objectives = Some(obj);
    captured
}

/// Drop held Warsong Gulch enemy flag (on carrier death/stealth/leave).
pub fn bg_runtime_wsg_drop_flag_like_cpp(
    instance_id: u32,
    carrier_guid: ObjectGuid,
) -> Option<BgTeamLikeCpp> {
    let mut reg = BG_MATCH_REGISTRY.lock().ok()?;
    let bg = reg
        .matches
        .get_mut(&(BG_MAP_WARSONG_GULCH_LIKE_CPP, instance_id))?;
    match bg.objectives.as_mut()? {
        BgObjectivesRuntimeLikeCpp::Wsg(wsg) => wsg.drop_flag_carried_by_like_cpp(carrier_guid),
        _ => None,
    }
}

/// Interactive Arathi Basin node banner click (`BattlegroundAB::EventPlayerClickedOnFlag`).
pub fn bg_runtime_ab_interact_node_like_cpp(
    instance_id: u32,
    node_index: usize,
    player_guid: ObjectGuid,
    player_team: BgTeamLikeCpp,
) -> bool {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let bg = ensure_bg_match_mut(&mut reg.matches, BG_MAP_ARATHI_BASIN_LIKE_CPP, instance_id, unix_now());
    let Some(mut obj) = bg.objectives.take() else {
        return false;
    };
    let ok = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Ab(ab) => {
            ab.interact_node_like_cpp(bg, node_index, player_guid, player_team)
        }
        _ => false,
    };
    bg.objectives = Some(obj);
    ok
}

/// Set an Eye of the Storm tower owner (`0..4`).
pub fn bg_runtime_ey_set_tower_owner_like_cpp(
    instance_id: u32,
    tower_index: usize,
    owner: Option<BgTeamLikeCpp>,
) -> bool {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let bg = ensure_bg_match_mut(&mut reg.matches, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, instance_id, unix_now());
    match bg.objectives.as_mut() {
        Some(BgObjectivesRuntimeLikeCpp::Ey(ey)) => {
            ey.set_tower_owner_like_cpp(tower_index, owner);
            true
        }
        _ => false,
    }
}

/// Interactive Alterac Valley node click (assault or defend graveyard/tower).
pub fn bg_runtime_av_interact_node_like_cpp(
    instance_id: u32,
    node: AvNodeLikeCpp,
    player_guid: ObjectGuid,
    player_team: BgTeamLikeCpp,
) -> bool {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let now = unix_now();
    let bg = ensure_bg_match_mut(&mut reg.matches, BG_MAP_ALTERAC_VALLEY_LIKE_CPP, instance_id, now);
    let Some(mut obj) = bg.objectives.take() else {
        return false;
    };
    let ok = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Av(av) => {
            av.assault_node_like_cpp(node, player_team, player_guid, bg, now)
                || av.defend_node_like_cpp(node, player_team, player_guid, bg, now)
        }
        _ => false,
    };
    bg.objectives = Some(obj);
    ok
}

/// Alterac Valley faction general killed (Vanndar Stormpike / Drek'Thar) -> immediate win.
pub fn bg_runtime_av_boss_killed_like_cpp(
    instance_id: u32,
    killed_boss_team: BgTeamLikeCpp,
) -> Option<BgTeamLikeCpp> {
    let mut reg = BG_MATCH_REGISTRY.lock().ok()?;
    let now = unix_now();
    let bg = ensure_bg_match_mut(&mut reg.matches, BG_MAP_ALTERAC_VALLEY_LIKE_CPP, instance_id, now);
    let mut obj = bg.objectives.take()?;
    let winner = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Av(av) => {
            Some(av.on_boss_killed_like_cpp(killed_boss_team, bg, now))
        }
        _ => None,
    };
    bg.objectives = Some(obj);
    winner
}

/// Interactive Isle of Conquest node click (`BattlegroundIC::EventPlayerClickedOnFlag`).
pub fn bg_runtime_ioc_interact_node_like_cpp(
    instance_id: u32,
    node: IocNodeLikeCpp,
    player_guid: ObjectGuid,
    player_team: BgTeamLikeCpp,
) -> bool {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let now = unix_now();
    let bg = ensure_bg_match_mut(&mut reg.matches, BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, instance_id, now);
    let Some(mut obj) = bg.objectives.take() else {
        return false;
    };
    let ok = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Ioc(ioc) => {
            ioc.click_node_banner_like_cpp(bg, node, player_guid, player_team)
        }
        _ => false,
    };
    bg.objectives = Some(obj);
    ok
}

/// Strand of the Ancients gate breach / destruction helper.
pub fn bg_runtime_sota_destroy_gate_like_cpp(
    instance_id: u32,
    gate: SotaGateLikeCpp,
    attacker_guid: ObjectGuid,
) -> bool {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let now = unix_now();
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
        instance_id,
        now,
    );
    let Some(mut obj) = bg.objectives.take() else {
        return false;
    };
    let ok = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Sota(sota) => {
            sota.destroy_gate_like_cpp(bg, gate, attacker_guid)
        }
        _ => false,
    };
    bg.objectives = Some(obj);
    ok
}

/// Force-end a Battleground instance with `winner` (e.g., Arena/boss/script win).
pub fn bg_runtime_end_match_like_cpp(
    map_id: u16,
    instance_id: u32,
    winner: BgTeamLikeCpp,
) -> bool {
    if !crate::is_non_arena_battleground_map_like_cpp(map_id) {
        return false;
    }
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let now = unix_now();
    let bg = ensure_bg_match_mut(&mut reg.matches, map_id, instance_id, now);
    if bg.status == BgMatchStatusLikeCpp::WaitLeave {
        return false;
    }
    bg.end_match(
        winner,
        BG_WINNER_BONUS_HONOR_LIKE_CPP,
        BG_LOSER_BONUS_HONOR_LIKE_CPP,
        now,
    );
    true
}
