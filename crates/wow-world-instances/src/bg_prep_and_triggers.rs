// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.240 Battleground/Arena prep countdown (`_ProcessJoin`, `BG_STARTING_EVENT_1..4`),
//! offline queue (`_ProcessOfflineQueue`, 300s), Arena `HandlePlayerUnderMap` rescue coordinates,
//! and `Battleground::HandleAreaTrigger` exploit teleports / Dalaran Sewers / Back Door Job.

use std::collections::HashMap;

use wow_core::{ObjectGuid, Position};
use wow_world_core::session::SessionCore;

use crate::bg_match_runtime::BgObjectivesRuntimeLikeCpp;
use crate::bg_match_tracker::{
    BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MATCH_REGISTRY, BgMatchStateLikeCpp, BgMatchStatusLikeCpp,
    BgTeamLikeCpp, bg_match_player_score_snapshot_like_cpp,
};
use crate::bg_teleport::bg_team_start_position_like_cpp;
use crate::pvp_spawn_runtime::PvpMapSpawnActionLikeCpp;

pub const BG_COUNTDOWN_MAX_SECS_LIKE_CPP: i32 = 120;
pub const ARENA_COUNTDOWN_MAX_SECS_LIKE_CPP: i32 = 60;
pub const BG_COUNTDOWN_PACKET_INTERVAL_MS_LIKE_CPP: u32 = 10_000;
pub const BG_OFFLINE_MAX_TIME_SECS_LIKE_CPP: i64 = 300;
pub const SPELL_ARENA_PREPARATION_LIKE_CPP: i32 = 32_727;
pub const SPELL_BG_PREPARATION_LIKE_CPP: i32 = 44_521;
pub const SPELL_BACK_DOOR_JOB_ACHIEVEMENT_LIKE_CPP: i32 = 68_502;
pub const SPELL_WARL_DEMONIC_CIRCLE_LIKE_CPP: i32 = 48_018;
pub const BG_STARTING_EVENT_1_LIKE_CPP: u8 = 0x01;
pub const BG_STARTING_EVENT_2_LIKE_CPP: u8 = 0x02;
pub const BG_STARTING_EVENT_3_LIKE_CPP: u8 = 0x04;
pub const BG_STARTING_EVENT_4_LIKE_CPP: u8 = 0x08;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BgPrepStateLikeCpp {
    pub events_mask: u8,
    pub start_delay_ms: i32,
    pub elapsed_prep_ms: u32,
    pub countdown_timer_ms: u32,
    pub reset_stat_timer_ms: u32,
    pub offline_remove_at_secs: HashMap<ObjectGuid, i64>,
}

impl BgPrepStateLikeCpp {
    #[must_use]
    pub fn started_like_cpp() -> Self {
        Self {
            events_mask: 0x0F,
            ..Self::default()
        }
    }

    #[must_use]
    pub fn new_wait_join_like_cpp(is_arena: bool) -> Self {
        Self {
            start_delay_ms: if is_arena { 60_000 } else { 120_000 },
            countdown_timer_ms: BG_COUNTDOWN_PACKET_INTERVAL_MS_LIKE_CPP,
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgStartTimerBroadcastLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub total_time_secs: i32,
    pub time_left_secs: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BgMatchStartedEventLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub is_arena: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BgPrepTickEventsLikeCpp {
    pub start_timers: Vec<BgStartTimerBroadcastLikeCpp>,
    pub started_matches: Vec<BgMatchStartedEventLikeCpp>,
    pub offline_removed: Vec<(u16, u32, ObjectGuid)>,
    pub reset_powers_maps: Vec<(u16, u32)>,
}

impl BgPrepTickEventsLikeCpp {
    pub(crate) fn is_empty_like_cpp(&self) -> bool {
        self.start_timers.is_empty()
            && self.started_matches.is_empty()
            && self.offline_removed.is_empty()
            && self.reset_powers_maps.is_empty()
    }

    pub(crate) fn extend_from_like_cpp(&mut self, other: Self) {
        self.start_timers.extend(other.start_timers);
        self.started_matches.extend(other.started_matches);
        self.offline_removed.extend(other.offline_removed);
        self.reset_powers_maps.extend(other.reset_powers_maps);
    }
}

/// C++ `Battleground::_ProcessOfflineQueue` (`:268-284`) and `_ProcessJoin` (`:333-459`).
pub fn tick_bg_prep_and_offline_queue_like_cpp(
    bg: &mut BgMatchStateLikeCpp,
    diff_ms: u32,
    now_secs: i64,
    spawn_actions: &mut Vec<PvpMapSpawnActionLikeCpp>,
    out: &mut BgPrepTickEventsLikeCpp,
) {
    let (map_id, instance_id) = (bg.map_id, bg.instance_id);
    if bg.status != BgMatchStatusLikeCpp::WaitLeave && !bg.prep.offline_remove_at_secs.is_empty() {
        let expired: Vec<ObjectGuid> = bg
            .prep
            .offline_remove_at_secs
            .iter()
            .filter_map(|(&g, &at)| (at <= now_secs).then_some(g))
            .collect();
        if !expired.is_empty() {
            for &g in &expired {
                bg.prep.offline_remove_at_secs.remove(&g);
                if let Some(row) = bg.players.get_mut(&g) {
                    (row.left_match, row.alive) = (true, false);
                }
                out.offline_removed.push((map_id, instance_id, g));
            }
            if bg.arena.is_some() {
                let _ = bg.check_arena_win_conditions_like_cpp(now_secs);
            }
            for g in expired {
                bg.players.remove(&g);
            }
        }
    }
    if bg.status != BgMatchStatusLikeCpp::WaitJoin {
        return;
    }

    let is_arena = bg.arena.is_some();
    let p = &mut bg.prep;
    let diff_i32 = diff_ms.min(i32::MAX as u32) as i32;
    p.elapsed_prep_ms = p.elapsed_prep_ms.saturating_add(diff_ms);
    p.start_delay_ms = p.start_delay_ms.saturating_sub(diff_i32);
    p.countdown_timer_ms = p.countdown_timer_ms.saturating_add(diff_ms);
    p.reset_stat_timer_ms = p.reset_stat_timer_ms.saturating_add(diff_ms);

    if p.reset_stat_timer_ms > 5_000 {
        p.reset_stat_timer_ms = 0;
        out.reset_powers_maps.push((map_id, instance_id));
    }
    if p.countdown_timer_ms >= BG_COUNTDOWN_PACKET_INTERVAL_MS_LIKE_CPP {
        p.countdown_timer_ms = 0;
        let total = if is_arena { 60 } else { 120 };
        let time_left_secs = (total - (p.elapsed_prep_ms / 1_000) as i32).max(0);
        out.start_timers.push(BgStartTimerBroadcastLikeCpp {
            map_id,
            instance_id,
            total_time_secs: total,
            time_left_secs,
        });
    }

    let t2 = if is_arena { 30_000 } else { 60_000 };
    let t3 = if is_arena { 15_000 } else { 30_000 };
    let door = |open| PvpMapSpawnActionLikeCpp::SyncBgDoors {
        map_id,
        instance_id,
        open,
    };
    if (p.events_mask & BG_STARTING_EVENT_1_LIKE_CPP) == 0 {
        p.events_mask |= BG_STARTING_EVENT_1_LIKE_CPP;
        spawn_actions.push(door(false));
        p.start_delay_ms = if is_arena { 60_000 } else { 120_000 };
    } else if p.start_delay_ms <= t2 && (p.events_mask & BG_STARTING_EVENT_2_LIKE_CPP) == 0 {
        p.events_mask |= BG_STARTING_EVENT_2_LIKE_CPP;
    } else if p.start_delay_ms <= t3 && (p.events_mask & BG_STARTING_EVENT_3_LIKE_CPP) == 0 {
        p.events_mask |= BG_STARTING_EVENT_3_LIKE_CPP;
    } else if p.start_delay_ms <= 0 && (p.events_mask & BG_STARTING_EVENT_4_LIKE_CPP) == 0 {
        p.events_mask |= BG_STARTING_EVENT_4_LIKE_CPP;
        p.start_delay_ms = 0;
        spawn_actions.push(door(true));
        bg.status = BgMatchStatusLikeCpp::InProgress;
        out.started_matches.push(BgMatchStartedEventLikeCpp {
            map_id,
            instance_id,
            is_arena,
        });
        if is_arena {
            let _ = bg.check_arena_win_conditions_like_cpp(now_secs);
        }
    }
}

/// C++ Arena `HandlePlayerUnderMap` rescue coordinates (`Battleground{NA,BE,RL,DS,RV}.cpp`).
#[must_use]
pub fn bg_arena_under_map_rescue_pos_like_cpp(map_id: u16, orientation: f32) -> Option<Position> {
    match map_id {
        559 => Some(Position::new(4055.5044, 2919.6606, 13.611241, orientation)),
        562 => Some(Position::new(6238.93, 262.96347, 0.889519, orientation)),
        572 => Some(Position::new(1285.8105, 1667.8969, 39.95764, orientation)),
        617 => Some(Position::new(1299.046, 784.825, 9.338, 2.422)),
        618 => Some(Position::new(763.5, -284.0, 28.276, 2.422)),
        _ => None,
    }
}

pub fn install_global_bg_under_map_rescue_hook_like_cpp() {
    wow_world_entities::install_bg_under_map_rescue_hook_like_cpp(|map_id, _, _, o| {
        bg_arena_under_map_rescue_pos_like_cpp(map_id, o)
    });
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BgAreaTriggerActionLikeCpp {
    None,
    ExploitTeleport(Position),
    RemoveAuraSpell(i32),
    CastSelfSpell(i32),
}

pub(crate) fn bg_team_from_core(core: &SessionCore, map_id: u16, inst_id: u32) -> BgTeamLikeCpp {
    if let Some(pg) = core.player_guid()
        && let Some(team) = bg_match_player_score_snapshot_like_cpp(map_id, inst_id, pg).team
    {
        return team;
    }
    const ALLY: &[u8] = &[1, 3, 4, 7, 11, 22, 25];
    let ally = core
        .with_owned_player_like_cpp(|p| ALLY.contains(&p.unit().data().race))
        .unwrap_or(false);
    if ally {
        BgTeamLikeCpp::Alliance
    } else {
        BgTeamLikeCpp::Horde
    }
}

/// C++ `Battleground::HandleAreaTrigger` overrides for EotS, AB, AV, IoC, and Dalaran Sewers.
#[must_use]
pub fn handle_bg_area_trigger_like_cpp(
    map_id: u16,
    instance_id: u32,
    team: BgTeamLikeCpp,
    trigger_id: u32,
    entered: bool,
) -> BgAreaTriggerActionLikeCpp {
    use BgAreaTriggerActionLikeCpp as Act;
    let (status, ally_breached, horde_breached) = {
        let Ok(reg) = BG_MATCH_REGISTRY.lock() else {
            return Act::None;
        };
        let Some(bg) = reg.matches.get(&(map_id, instance_id)) else {
            return Act::None;
        };
        let (ab, hb) = match bg.objectives.as_ref() {
            Some(BgObjectivesRuntimeLikeCpp::Ioc(ioc)) => (
                ioc.is_keep_breached(BgTeamLikeCpp::Alliance),
                ioc.is_keep_breached(BgTeamLikeCpp::Horde),
            ),
            _ => (false, false),
        };
        (bg.status, ab, hb)
    };
    let wj = status == BgMatchStatusLikeCpp::WaitJoin;
    let exit_exploit = wj
        && !entered
        && matches!(
            (map_id, trigger_id),
            (BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, 4530 | 4531)
                | (BG_MAP_ARATHI_BASIN_LIKE_CPP, 6634 | 6635)
                | (BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, 9176 | 9178)
        );
    let av_exploit = wj
        && entered
        && map_id == BG_MAP_ALTERAC_VALLEY_LIKE_CPP
        && matches!(trigger_id, 6632 | 6633);
    if exit_exploit || av_exploit {
        return Act::ExploitTeleport(bg_team_start_position_like_cpp(u32::from(map_id), team));
    }
    if map_id == BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP
        && entered
        && ((trigger_id == 5555 && team == BgTeamLikeCpp::Horde && !ally_breached)
            || (trigger_id == 5535 && team == BgTeamLikeCpp::Alliance && !horde_breached))
    {
        return Act::CastSelfSpell(SPELL_BACK_DOOR_JOB_ACHIEVEMENT_LIKE_CPP);
    }
    if map_id == 617
        && status == BgMatchStatusLikeCpp::InProgress
        && matches!(trigger_id, 5347 | 5348)
    {
        return Act::RemoveAuraSpell(SPELL_WARL_DEMONIC_CIRCLE_LIKE_CPP);
    }
    Act::None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bg_match_runtime::{
        bg_match_begin_wait_join_prep_like_cpp, bg_runtime_destroy_destructible_go_like_cpp,
    };
    use crate::bg_match_tracker::{
        BG_MAP_WARSONG_GULCH_LIKE_CPP, bg_match_clear_instance_like_cpp,
    };
    use BgAreaTriggerActionLikeCpp as Act;

    #[test]
    fn prep_countdown_doors_timers_and_offline_eviction_match_cpp() {
        let mut bg = BgMatchStateLikeCpp::new(BG_MAP_WARSONG_GULCH_LIKE_CPP, 240_001, 1_000);
        bg.status = BgMatchStatusLikeCpp::WaitJoin;
        bg.prep = BgPrepStateLikeCpp::new_wait_join_like_cpp(false);
        let (mut spawns, mut out) = (Vec::new(), BgPrepTickEventsLikeCpp::default());
        tick_bg_prep_and_offline_queue_like_cpp(&mut bg, 100, 1_000, &mut spawns, &mut out);
        assert_eq!(bg.prep.events_mask, 0x01);
        assert_eq!(out.start_timers[0].total_time_secs, 120);
        for (step, exp) in [(60_000, 0x03), (30_000, 0x07), (30_000, 0x0F)] {
            tick_bg_prep_and_offline_queue_like_cpp(&mut bg, step, 1_120, &mut spawns, &mut out);
            assert_eq!(bg.prep.events_mask, exp);
        }
        assert_eq!(bg.status, BgMatchStatusLikeCpp::InProgress);
        assert_eq!((spawns.len(), out.started_matches.len()), (2, 1));
        assert!(!out.reset_powers_maps.is_empty());

        let mut arena = BgMatchStateLikeCpp::new(559, 240_002, 2_000);
        let a = ObjectGuid::create_player(1, 24_001);
        let h = ObjectGuid::create_player(1, 24_002);
        arena.ensure_player(a, Some(BgTeamLikeCpp::Alliance));
        arena.ensure_player(h, Some(BgTeamLikeCpp::Horde));
        arena.prep.offline_remove_at_secs.insert(a, 2_300);
        tick_bg_prep_and_offline_queue_like_cpp(&mut arena, 1_000, 2_299, &mut spawns, &mut out);
        assert!(out.offline_removed.is_empty());
        tick_bg_prep_and_offline_queue_like_cpp(&mut arena, 1_000, 2_300, &mut spawns, &mut out);
        assert_eq!(out.offline_removed, vec![(559, 240_002, a)]);
        assert!(!arena.players.contains_key(&a) && arena.winner == Some(BgTeamLikeCpp::Horde));
    }

    #[test]
    fn arena_under_map_rescue_and_bg_area_triggers_match_cpp() {
        let p559 = Position::new(4055.5044, 2919.6606, 13.611241, 1.5);
        assert_eq!(bg_arena_under_map_rescue_pos_like_cpp(559, 1.5), Some(p559));
        let p617 = Position::new(1299.046, 784.825, 9.338, 2.422);
        assert_eq!(bg_arena_under_map_rescue_pos_like_cpp(617, 0.2), Some(p617));
        assert_eq!(bg_arena_under_map_rescue_pos_like_cpp(489, 0.0), None);
        let (h, al) = (BgTeamLikeCpp::Horde, BgTeamLikeCpp::Alliance);
        for (m, i, t, tr, e) in [
            (566, 240_007, h, 4530, false),
            (529, 240_003, al, 6634, false),
            (30, 240_004, h, 6633, true),
        ] {
            bg_match_begin_wait_join_prep_like_cpp(m, i, Vec::new());
            let act = handle_bg_area_trigger_like_cpp(m, i, t, tr, e);
            assert!(matches!(act, Act::ExploitTeleport(_)));
            bg_match_clear_instance_like_cpp(m, i);
        }
        bg_match_begin_wait_join_prep_like_cpp(628, 240_005, Vec::new());
        let bd = handle_bg_area_trigger_like_cpp(628, 240_005, h, 5555, true);
        assert_eq!(bd, Act::CastSelfSpell(68_502));
        let g = ObjectGuid::create_player(1, 24_005);
        assert!(bg_runtime_destroy_destructible_go_like_cpp(
            628, 240_005, 195_699, g
        ));
        assert_eq!(
            handle_bg_area_trigger_like_cpp(628, 240_005, h, 5555, true),
            Act::None
        );
        bg_match_clear_instance_like_cpp(628, 240_005);
        crate::bg_match_register_arena_player_like_cpp(617, 240_006, g, al, false, 2, 0);
        let ds = handle_bg_area_trigger_like_cpp(617, 240_006, al, 5347, true);
        assert_eq!(ds, Act::RemoveAuraSpell(48_018));
        bg_match_clear_instance_like_cpp(617, 240_006);
    }
}
