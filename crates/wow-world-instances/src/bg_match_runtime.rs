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
use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;
use wow_world_core::session::SessionCore;
use wow_world_core::session::connection_identity::unix_now;

use crate::bg_match_tracker::{
    ArenaMatchMetaLikeCpp, BG_ARENA_MAX_DURATION_MS_LIKE_CPP, BG_LOSER_BONUS_HONOR_LIKE_CPP,
    BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BG_MATCH_REGISTRY, BG_TIME_AUTOCLOSE_MS_LIKE_CPP,
    BG_WINNER_BONUS_HONOR_LIKE_CPP, BgMatchStateLikeCpp, BgMatchStatusLikeCpp,
    BgPlayerScoreLikeCpp, BgTeamLikeCpp,
};
use crate::bg_objectives::{
    AbObjectivesStateLikeCpp, EyObjectivesStateLikeCpp, WsgObjectivesStateLikeCpp,
};
use crate::bg_objectives_av::{AvNodeLikeCpp, AvObjectivesStateLikeCpp};
use crate::bg_objectives_sota_ioc::{
    IocNodeLikeCpp, IocNodeStateLikeCpp, IocObjectivesStateLikeCpp, SotaGateLikeCpp,
    SotaGraveyardLikeCpp, SotaObjectivesStateLikeCpp, SotaPhaseLikeCpp,
};
use crate::bg_prep_and_triggers::{
    BG_OFFLINE_MAX_TIME_SECS_LIKE_CPP, BgPrepStateLikeCpp, BgPrepTickEventsLikeCpp,
    install_global_bg_under_map_rescue_hook_like_cpp, tick_bg_prep_and_offline_queue_like_cpp,
};
use crate::pvp_spawn_runtime::{PvpMapSpawnActionLikeCpp, enqueue_pvp_map_spawn_action_like_cpp};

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
            BG_MAP_ALTERAC_VALLEY_LIKE_CPP => {
                Some(Self::Av(AvObjectivesStateLikeCpp::new_like_cpp()))
            }
            BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP => Some(Self::Sota(
                SotaObjectivesStateLikeCpp::new(BgTeamLikeCpp::Alliance),
            )),
            BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP => {
                Some(Self::Ioc(IocObjectivesStateLikeCpp::default()))
            }
            _ => None,
        }
    }

    /// Advance active objective timers and resource ticks by `diff_ms`, collecting
    /// any map-level siege vehicle / GO spawn actions to apply outside `BG_MATCH_REGISTRY`.
    pub fn tick_like_cpp(
        &mut self,
        bg: &mut BgMatchStateLikeCpp,
        diff_ms: u32,
        now_secs: i64,
        spawn_actions: &mut Vec<PvpMapSpawnActionLikeCpp>,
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
                let prev_phase = sota.phase;
                let _ = sota.tick_like_cpp(bg, diff_ms, now_secs);
                if sota.phase != prev_phase {
                    match sota.phase {
                        SotaPhaseLikeCpp::Round1 | SotaPhaseLikeCpp::Round2 => {
                            spawn_actions.push(
                                PvpMapSpawnActionLikeCpp::SpawnSotaBeachDemolishers {
                                    instance_id: bg.instance_id,
                                    attackers: sota.attackers,
                                },
                            );
                        }
                        SotaPhaseLikeCpp::SecondWarmup => {
                            spawn_actions.push(PvpMapSpawnActionLikeCpp::DespawnAllVehicles {
                                map_id: bg.map_id,
                                instance_id: bg.instance_id,
                            });
                            spawn_actions.push(PvpMapSpawnActionLikeCpp::ResetSotaRoundGos {
                                instance_id: bg.instance_id,
                            });
                        }
                        _ => {}
                    }
                }
            }
            Self::Ioc(ioc) => {
                let prev_docks = ioc.nodes[IocNodeLikeCpp::Docks as usize].state;
                let prev_workshop = ioc.nodes[IocNodeLikeCpp::Workshop as usize].state;
                ioc.tick_like_cpp(bg, diff_ms);
                for (node, prev_state) in [
                    (IocNodeLikeCpp::Docks, prev_docks),
                    (IocNodeLikeCpp::Workshop, prev_workshop),
                ] {
                    let cur_state = ioc.nodes[node as usize].state;
                    if cur_state != prev_state {
                        let new_owner = match cur_state {
                            IocNodeStateLikeCpp::ControlledAlliance => {
                                Some(BgTeamLikeCpp::Alliance)
                            }
                            IocNodeStateLikeCpp::ControlledHorde => Some(BgTeamLikeCpp::Horde),
                            _ => None,
                        };
                        if let Some(new_owner) = new_owner {
                            spawn_actions.push(PvpMapSpawnActionLikeCpp::IocNodeCaptured {
                                instance_id: bg.instance_id,
                                node,
                                new_owner,
                            });
                        }
                    }
                }
            }
        }
    }
}

/// Snapshot emitted once when a Battleground or Arena transitions to `WaitLeave`
/// (`Battleground::EndBattleground` / `Arena::EndBattleground`, `Battleground.cpp:642-805`,
/// `Arena.cpp:146-289`).
#[derive(Debug, Clone)]
pub struct BgMatchEndEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    /// `Some(team)` for decisive victory; `None` for Arena 47m timeout / simultaneous draw.
    pub winner: Option<BgTeamLikeCpp>,
    pub duration_secs: i32,
    pub team_scores: [u32; 2],
    pub winner_bonus_honor: u32,
    pub loser_bonus_honor: u32,
    pub players: HashMap<ObjectGuid, BgPlayerScoreLikeCpp>,
    pub arena: Option<ArenaMatchMetaLikeCpp>,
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
    wow_world_core::session::register_bg_flag_drop_hook_like_cpp(
        drop_bg_flags_for_player_from_core_like_cpp,
    );
    install_global_bg_under_map_rescue_hook_like_cpp();
    matches
        .entry((map_id, instance_id))
        .or_insert_with(|| BgMatchStateLikeCpp::new(map_id, instance_id, now_secs))
}

static BG_TICK_WORLD_STATE_DELTAS: LazyLock<Mutex<Vec<(u16, u32, Vec<(u32, i32)>)>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

/// Drain WorldState `(variable_id, new_value)` deltas accumulated during the most recent
/// [`tick_global_bg_matches_like_cpp`] pass for broadcast strictly outside locks.
#[must_use]
pub fn drain_bg_tick_world_state_deltas_like_cpp() -> Vec<(u16, u32, Vec<(u32, i32)>)> {
    BG_TICK_WORLD_STATE_DELTAS
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
}

static BG_PREP_TICK_EVENTS: LazyLock<Mutex<BgPrepTickEventsLikeCpp>> =
    LazyLock::new(|| Mutex::new(BgPrepTickEventsLikeCpp::default()));

#[must_use]
pub fn drain_bg_prep_tick_events_like_cpp() -> BgPrepTickEventsLikeCpp {
    BG_PREP_TICK_EVENTS
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
}
pub fn bg_match_begin_wait_join_prep_like_cpp(
    map_id: u16,
    instance_id: u32,
    door_guids: Vec<ObjectGuid>,
) {
    if !crate::is_battleground_or_arena_map_like_cpp(map_id) {
        return;
    }
    if !door_guids.is_empty() {
        crate::pvp_spawn_runtime::register_bg_prep_doors_like_cpp(map_id, instance_id, door_guids);
    }
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock() {
        let bg = ensure_bg_match_mut(&mut reg.matches, map_id, instance_id, unix_now());
        bg.status = BgMatchStatusLikeCpp::WaitJoin;
        bg.prep = BgPrepStateLikeCpp::new_wait_join_like_cpp(bg.arena.is_some());
    }
}
pub fn bg_match_mark_player_offline_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
    now_secs: i64,
) {
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock()
        && let Some(bg) = reg.matches.get_mut(&(map_id, instance_id))
    {
        bg.prep.offline_remove_at_secs.insert(
            player_guid,
            now_secs.saturating_add(BG_OFFLINE_MAX_TIME_SECS_LIKE_CPP),
        );
    }
}
pub fn bg_match_mark_player_online_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
) {
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock()
        && let Some(bg) = reg.matches.get_mut(&(map_id, instance_id))
    {
        bg.prep.offline_remove_at_secs.remove(&player_guid);
    }
}

/// Advance all live Battleground objective engines, emit once-per-match end events
/// for newly completed matches, and retire expired `WaitLeave` instances after
/// `TIME_AUTOCLOSE_BATTLEGROUND` (`120_000 ms`).
#[must_use]
pub fn tick_global_bg_matches_like_cpp(diff_ms: u32) -> Vec<BgMatchEndEventLikeCpp> {
    let mut spawn_actions = Vec::new();
    let mut ws_deltas: Vec<(u16, u32, Vec<(u32, i32)>)> = Vec::new();
    let mut prep_events = BgPrepTickEventsLikeCpp::default();
    let newly_ended = {
        let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
            return Vec::new();
        };
        let now_secs = unix_now();
        let mut newly_ended = Vec::new();
        let mut expired_keys = Vec::new();

        for (&key, bg) in &mut reg.matches {
            let was_in_progress = bg.status == BgMatchStatusLikeCpp::InProgress;
            tick_bg_prep_and_offline_queue_like_cpp(
                bg,
                diff_ms,
                now_secs,
                &mut spawn_actions,
                &mut prep_events,
            );
            if was_in_progress && bg.status == BgMatchStatusLikeCpp::InProgress {
                let prev_ws = crate::bg_world_states::bg_world_states_from_match_like_cpp(bg);
                if let Some(mut objectives) = bg.objectives.take() {
                    objectives.tick_like_cpp(bg, diff_ms, now_secs, &mut spawn_actions);
                    bg.objectives = Some(objectives);
                }
                if !prev_ws.is_empty() {
                    let next_ws = crate::bg_world_states::bg_world_states_from_match_like_cpp(bg);
                    let changed =
                        crate::bg_world_states::diff_bg_world_states_like_cpp(&prev_ws, &next_ws);
                    if !changed.is_empty() {
                        ws_deltas.push((bg.map_id, bg.instance_id, changed));
                    }
                }
                if let Some(arena) = bg.arena.as_mut() {
                    arena.elapsed_ms = arena.elapsed_ms.saturating_add(diff_ms);
                    if arena.elapsed_ms >= BG_ARENA_MAX_DURATION_MS_LIKE_CPP {
                        bg.end_arena_match_like_cpp(None, now_secs);
                    }
                }
            }
            if bg.status == BgMatchStatusLikeCpp::WaitLeave {
                if !bg.end_broadcast_dispatched {
                    bg.end_broadcast_dispatched = true;
                    bg.autoclose_remaining_ms = BG_TIME_AUTOCLOSE_MS_LIKE_CPP;
                    let is_arena = bg.arena.is_some();
                    if is_arena || bg.winner.is_some() {
                        let duration =
                            bg.ended_at_secs
                                .unwrap_or(now_secs)
                                .saturating_sub(bg.started_at_secs)
                                .clamp(0, i32::MAX as i64) as i32;
                        newly_ended.push(BgMatchEndEventLikeCpp {
                            map_id: bg.map_id,
                            instance_id: bg.instance_id,
                            winner: bg.winner,
                            duration_secs: duration,
                            team_scores: bg.team_scores,
                            winner_bonus_honor: if is_arena {
                                0
                            } else {
                                BG_WINNER_BONUS_HONOR_LIKE_CPP
                            },
                            loser_bonus_honor: if is_arena {
                                0
                            } else {
                                BG_LOSER_BONUS_HONOR_LIKE_CPP
                            },
                            players: bg.players.clone(),
                            arena: bg.arena.clone(),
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
            spawn_actions.push(PvpMapSpawnActionLikeCpp::DespawnAllVehicles {
                map_id: key.0,
                instance_id: key.1,
            });
        }
        newly_ended
    };

    for action in spawn_actions {
        enqueue_pvp_map_spawn_action_like_cpp(action);
    }
    if !ws_deltas.is_empty()
        && let Ok(mut pending) = BG_TICK_WORLD_STATE_DELTAS.lock()
    {
        pending.extend(ws_deltas);
    }
    if !prep_events.is_empty_like_cpp()
        && let Ok(mut pending) = BG_PREP_TICK_EVENTS.lock()
    {
        pending.extend_from_like_cpp(prep_events);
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
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        instance_id,
        unix_now(),
    );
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
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        instance_id,
        unix_now(),
    );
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
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_ARATHI_BASIN_LIKE_CPP,
        instance_id,
        unix_now(),
    );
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
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
        instance_id,
        unix_now(),
    );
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
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_ALTERAC_VALLEY_LIKE_CPP,
        instance_id,
        now,
    );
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
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_ALTERAC_VALLEY_LIKE_CPP,
        instance_id,
        now,
    );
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
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP,
        instance_id,
        now,
    );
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

/// Route a destroyed `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING` GameObject (`GameObject::SetDestructibleState`,
/// `GameObject.cpp:3638-3640`) to the matching SotA (`607`), IoC (`628`), or Wintergrasp (`571`)
/// gate/tower destruction handler.
pub fn bg_runtime_destroy_destructible_go_like_cpp(
    map_id: u16,
    instance_id: u32,
    go_entry: u32,
    attacker_guid: ObjectGuid,
) -> bool {
    match map_id {
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP => {
            let gate = match go_entry {
                190_722 => SotaGateLikeCpp::Green,
                190_723 => SotaGateLikeCpp::Purple,
                190_724 => SotaGateLikeCpp::Blue,
                190_726 => SotaGateLikeCpp::Red,
                190_727 => SotaGateLikeCpp::Yellow,
                192_549 => SotaGateLikeCpp::Ancient,
                _ => return false,
            };
            bg_runtime_sota_destroy_gate_like_cpp(instance_id, gate, attacker_guid)
        }
        BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP => {
            let (defending_team, slot) = match go_entry {
                195_699 => (BgTeamLikeCpp::Alliance, 0),
                195_698 => (BgTeamLikeCpp::Alliance, 1),
                195_700 => (BgTeamLikeCpp::Alliance, 2),
                195_494 => (BgTeamLikeCpp::Horde, 0),
                195_496 => (BgTeamLikeCpp::Horde, 1),
                195_495 => (BgTeamLikeCpp::Horde, 2),
                _ => return false,
            };
            let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
                return false;
            };
            let bg = ensure_bg_match_mut(
                &mut reg.matches,
                BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP,
                instance_id,
                unix_now(),
            );
            let Some(BgObjectivesRuntimeLikeCpp::Ioc(ioc)) = bg.objectives.as_mut() else {
                return false;
            };
            ioc.destroy_keep_gate_like_cpp(defending_team, slot)
        }
        crate::wintergrasp::WG_MAP_ID_LIKE_CPP => match go_entry {
            191_810 => crate::outdoor_pvp_runtime::wg_runtime_breach_vault_like_cpp(),
            190_356 => crate::outdoor_pvp_runtime::with_global_outdoor_pvp_mut_like_cpp(|s| {
                s.wintergrasp
                    .destroy_tower_like_cpp(crate::wintergrasp::WgTowerLikeCpp::SouthWest)
            })
            .unwrap_or(false),
            190_357 => crate::outdoor_pvp_runtime::with_global_outdoor_pvp_mut_like_cpp(|s| {
                s.wintergrasp
                    .destroy_tower_like_cpp(crate::wintergrasp::WgTowerLikeCpp::SouthCenter)
            })
            .unwrap_or(false),
            190_358 => crate::outdoor_pvp_runtime::with_global_outdoor_pvp_mut_like_cpp(|s| {
                s.wintergrasp
                    .destroy_tower_like_cpp(crate::wintergrasp::WgTowerLikeCpp::SouthEast)
            })
            .unwrap_or(false),
            190_221 => crate::outdoor_pvp_runtime::with_global_outdoor_pvp_mut_like_cpp(|s| {
                s.wintergrasp
                    .destroy_tower_like_cpp(crate::wintergrasp::WgTowerLikeCpp::KeepNw)
            })
            .unwrap_or(false),
            190_373 => crate::outdoor_pvp_runtime::with_global_outdoor_pvp_mut_like_cpp(|s| {
                s.wintergrasp
                    .destroy_tower_like_cpp(crate::wintergrasp::WgTowerLikeCpp::KeepNe)
            })
            .unwrap_or(false),
            190_377 => crate::outdoor_pvp_runtime::with_global_outdoor_pvp_mut_like_cpp(|s| {
                s.wintergrasp
                    .destroy_tower_like_cpp(crate::wintergrasp::WgTowerLikeCpp::KeepSw)
            })
            .unwrap_or(false),
            190_378 => crate::outdoor_pvp_runtime::with_global_outdoor_pvp_mut_like_cpp(|s| {
                s.wintergrasp
                    .destroy_tower_like_cpp(crate::wintergrasp::WgTowerLikeCpp::KeepSe)
            })
            .unwrap_or(false),
            _ => false,
        },
        _ => false,
    }
}

/// Strand of the Ancients gate breach / destruction helper (enqueues GO state open sync).
pub fn bg_runtime_sota_destroy_gate_like_cpp(
    instance_id: u32,
    gate: SotaGateLikeCpp,
    attacker_guid: ObjectGuid,
) -> bool {
    let ok = {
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
    };
    if ok {
        enqueue_pvp_map_spawn_action_like_cpp(PvpMapSpawnActionLikeCpp::SyncSotaGateGo {
            instance_id,
            gate,
            open: true,
        });
    }
    ok
}

/// Strand of the Ancients East/West Graveyard workshop capture helper
/// (`BattlegroundSA::EventPlayerClickedOnFlag`, spawning 2 workshop Demolishers).
pub fn bg_runtime_sota_capture_graveyard_like_cpp(
    instance_id: u32,
    graveyard: SotaGraveyardLikeCpp,
    capturing_team: BgTeamLikeCpp,
) -> bool {
    let ok = {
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
                sota.capture_graveyard_like_cpp(graveyard, capturing_team)
            }
            _ => false,
        };
        bg.objectives = Some(obj);
        ok
    };
    if ok
        && matches!(
            graveyard,
            SotaGraveyardLikeCpp::RightEast | SotaGraveyardLikeCpp::LeftWest
        )
    {
        enqueue_pvp_map_spawn_action_like_cpp(
            PvpMapSpawnActionLikeCpp::SpawnSotaWorkshopDemolishers {
                instance_id,
                attackers: capturing_team,
                source_node_id: (graveyard as u8).saturating_add(1),
            },
        );
    }
    ok
}

/// Force-end a Battleground or Arena instance with `winner` (e.g., Arena/boss/script win).
pub fn bg_runtime_end_match_like_cpp(map_id: u16, instance_id: u32, winner: BgTeamLikeCpp) -> bool {
    if !crate::is_battleground_or_arena_map_like_cpp(map_id) {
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
    if bg.arena.is_some() {
        bg.end_arena_match_like_cpp(Some(winner), now);
    } else {
        bg.end_match(
            winner,
            BG_WINNER_BONUS_HONOR_LIKE_CPP,
            BG_LOSER_BONUS_HONOR_LIKE_CPP,
            now,
        );
    }
    true
}

/// Interactive Eye of the Storm center flag pickup (`BattlegroundEY::EventPlayerClickedOnFlag`).
pub fn bg_runtime_ey_pickup_flag_like_cpp(
    instance_id: u32,
    carrier_guid: ObjectGuid,
    carrier_team: BgTeamLikeCpp,
) -> bool {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
        instance_id,
        unix_now(),
    );
    match bg.objectives.as_mut() {
        Some(BgObjectivesRuntimeLikeCpp::Ey(ey)) => {
            ey.pickup_flag_like_cpp(carrier_guid, carrier_team)
        }
        _ => false,
    }
}

/// Drop held Eye of the Storm neutral flag (on carrier death/stealth/leave).
pub fn bg_runtime_ey_drop_flag_like_cpp(instance_id: u32, carrier_guid: ObjectGuid) -> bool {
    let Ok(mut reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    let Some(bg) = reg
        .matches
        .get_mut(&(BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, instance_id))
    else {
        return false;
    };
    match bg.objectives.as_mut() {
        Some(BgObjectivesRuntimeLikeCpp::Ey(ey)) => ey.drop_flag_like_cpp(carrier_guid),
        _ => false,
    }
}

/// Capture Eye of the Storm center flag at a friendly controlled tower (`0..4`).
pub fn bg_runtime_ey_capture_flag_like_cpp(
    instance_id: u32,
    tower_index: usize,
    carrier_guid: ObjectGuid,
) -> Option<u32> {
    let mut reg = BG_MATCH_REGISTRY.lock().ok()?;
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
        instance_id,
        unix_now(),
    );
    let mut obj = bg.objectives.take()?;
    let pts = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Ey(ey) => {
            ey.try_capture_flag_at_tower_like_cpp(bg, tower_index, carrier_guid)
        }
        _ => None,
    };
    bg.objectives = Some(obj);
    pts
}

/// Activate the Strand of the Ancients Titan Relic (`192829`, `BattlegroundSA::EventPlayerUsedGO`).
pub fn bg_runtime_sota_activate_titan_relic_like_cpp(
    instance_id: u32,
    actor_team: BgTeamLikeCpp,
) -> Result<Option<BgTeamLikeCpp>, &'static str> {
    let mut reg = BG_MATCH_REGISTRY
        .lock()
        .map_err(|_| "BG match registry poisoned")?;
    let now = unix_now();
    let bg = ensure_bg_match_mut(
        &mut reg.matches,
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
        instance_id,
        now,
    );
    let Some(mut obj) = bg.objectives.take() else {
        return Err("SotA objective state missing");
    };
    let res = match &mut obj {
        BgObjectivesRuntimeLikeCpp::Sota(sota) => {
            sota.activate_titan_relic_like_cpp(bg, actor_team, now)
        }
        _ => Err("not a SotA instance"),
    };
    bg.objectives = Some(obj);
    res
}

/// Drop any held WSG (`23333`/`23335`) or EotS (`34976`) Battleground flag for `player_guid`,
/// remove carrier auras strictly outside `BG_MATCH_REGISTRY`, and broadcast updated
/// `SMSG_UPDATE_WORLD_STATE` packets to BG occupants (`BattlegroundWS::EventPlayerDroppedFlag`).
pub fn drop_bg_flags_for_player_from_core_like_cpp(
    core: &SessionCore,
    player_guid: ObjectGuid,
) -> bool {
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    if !matches!(
        map_id,
        BG_MAP_WARSONG_GULCH_LIKE_CPP | BG_MAP_EYE_OF_THE_STORM_LIKE_CPP
    ) {
        return false;
    }
    let prev_ws = crate::bg_world_states::bg_world_states_snapshot_like_cpp(map_id, instance_id);
    let dropped = match map_id {
        BG_MAP_WARSONG_GULCH_LIKE_CPP => {
            bg_runtime_wsg_drop_flag_like_cpp(instance_id, player_guid).is_some()
        }
        BG_MAP_EYE_OF_THE_STORM_LIKE_CPP => {
            bg_runtime_ey_drop_flag_like_cpp(instance_id, player_guid)
        }
        _ => false,
    };
    if !dropped {
        return false;
    }

    let aura_packets: Vec<Vec<u8>> = core
        .mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
            let mut out = Vec::new();
            for spell_id in [
                crate::bg_objectives::BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP as i32,
                crate::bg_objectives::BG_WS_SPELL_SILVERWING_FLAG_LIKE_CPP as i32,
                crate::bg_world_states::BG_EY_SPELL_NETHERSTORM_FLAG_LIKE_CPP as i32,
            ] {
                if let Some(bytes) =
                    crate::bg_world_states::remove_simple_player_aura_like_cpp(player, spell_id)
                {
                    out.push(bytes);
                }
            }
            out
        })
        .unwrap_or_default();
    let local_guid = core.player_guid();
    for bytes in aura_packets {
        if local_guid == Some(player_guid) {
            core.send_raw_packet(&bytes);
        } else {
            let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                core,
                player_guid,
                bytes,
            );
        }
    }

    let next_ws = crate::bg_world_states::bg_world_states_snapshot_like_cpp(map_id, instance_id);
    let deltas = crate::bg_world_states::diff_bg_world_states_like_cpp(&prev_ws, &next_ws);
    crate::bg_world_states::broadcast_bg_world_state_updates_from_core_like_cpp(
        core,
        map_id,
        instance_id,
        &deltas,
    );
    true
}
