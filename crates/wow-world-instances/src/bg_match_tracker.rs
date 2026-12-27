// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.16 WotLK 3.4.3 Battleground live match state, objective scoring,
//! and scoreboard tracker (`Battleground.cpp`, `BattlegroundWS.cpp`, `BattlegroundAB.cpp`,
//! `BattlegroundEY.cpp`, L16 / #48).

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use wow_core::ObjectGuid;
use wow_packet::packets::pvp_log::{PvpMatchHonorData, PvpMatchPlayerStat};
use wow_world_core::session::connection_identity::unix_now;

/// Known WotLK 3.4.3 Battleground map IDs.
pub const BG_MAP_ALTERAC_VALLEY_LIKE_CPP: u16 = 30;
pub const BG_MAP_WARSONG_GULCH_LIKE_CPP: u16 = 489;
pub const BG_MAP_ARATHI_BASIN_LIKE_CPP: u16 = 529;
pub const BG_MAP_EYE_OF_THE_STORM_LIKE_CPP: u16 = 566;
pub const BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP: u16 = 607;
pub const BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP: u16 = 628;

/// C++ WotLK Battleground win thresholds (`BattlegroundWS.h`, `BattlegroundAB.h`, `BattlegroundEY.h`).
pub const BG_WSG_MAX_TEAM_SCORE_LIKE_CPP: u32 = 3;
pub const BG_AB_MAX_TEAM_SCORE_LIKE_CPP: u32 = 1600;
pub const BG_EY_MAX_TEAM_SCORE_LIKE_CPP: u32 = 1600;
/// C++ 3.4.3 `BG_AV_SCORE_INITIAL_POINTS` (`BattlegroundAV.h:29`).
pub const BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP: u32 = 700;
/// C++ 3.4.3 `MAX_REINFORCEMENTS` (`BattlegroundIC.h:189`).
pub const BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP: u32 = 400;

/// C++ `PVPStat` IDs for WotLK Battlegrounds (`PvpStat.db2`, `BattlegroundAV.h`, `BattlegroundSA.h`, `BattlegroundIC.h`).
pub const PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP: i32 = 42;
pub const PVP_STAT_WSG_FLAG_RETURNS_LIKE_CPP: i32 = 43;
pub const PVP_STAT_AB_BASES_ASSAULTED_LIKE_CPP: i32 = 44;
pub const PVP_STAT_AB_BASES_DEFENDED_LIKE_CPP: i32 = 45;
pub const PVP_STAT_AV_TOWERS_ASSAULTED_LIKE_CPP: i32 = 61;
pub const PVP_STAT_AV_GRAVEYARDS_ASSAULTED_LIKE_CPP: i32 = 63;
pub const PVP_STAT_AV_TOWERS_DEFENDED_LIKE_CPP: i32 = 64;
pub const PVP_STAT_AV_GRAVEYARDS_DEFENDED_LIKE_CPP: i32 = 65;
pub const PVP_STAT_AV_MINES_CAPTURED_LIKE_CPP: i32 = 82;
pub const PVP_STAT_EY_FLAG_CAPTURES_LIKE_CPP: i32 = 183;
pub const PVP_STAT_SA_GATES_DESTROYED_LIKE_CPP: i32 = 231;
pub const PVP_STAT_SA_DEMOLISHERS_DESTROYED_LIKE_CPP: i32 = 232;
pub const PVP_STAT_IC_BASES_ASSAULTED_LIKE_CPP: i32 = 245;
pub const PVP_STAT_IC_BASES_DEFENDED_LIKE_CPP: i32 = 246;

/// Default end-of-match bonus honor (WotLK 3.4.3 baseline).
pub const BG_WINNER_BONUS_HONOR_LIKE_CPP: u32 = 124;
pub const BG_LOSER_BONUS_HONOR_LIKE_CPP: u32 = 41;
/// C++ `TIME_AUTOCLOSE_BATTLEGROUND` (`Battleground.h:132`, 2 minutes).
pub const BG_TIME_AUTOCLOSE_MS_LIKE_CPP: u32 = 120_000;
/// C++ Arena maximum match duration before timeout draw (`Battleground.cpp:181-189`, 47 minutes).
pub const BG_ARENA_MAX_DURATION_MS_LIKE_CPP: u32 = 47 * 60 * 1_000;
/// C++ `SPELL_LAST_MAN_STANDING` (`Arena.cpp:253`, awarded on 5v5 win with 1 alive winner).
pub const SPELL_LAST_MAN_STANDING_LIKE_CPP: i32 = 26_549;
/// C++ `SOUND_HORDE_WINS` (`Battleground.h:67`).
pub const BG_SOUND_HORDE_WINS_LIKE_CPP: u32 = 8_454;
/// C++ `SOUND_ALLIANCE_WINS` (`Battleground.h:68`).
pub const BG_SOUND_ALLIANCE_WINS_LIKE_CPP: u32 = 8_455;

/// C++ `BattlegroundStatus` (`BattlegroundDefines.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum BgMatchStatusLikeCpp {
    #[default]
    WaitJoin = 1,
    InProgress = 2,
    WaitLeave = 3,
}

/// Faction slot matching `PVPMatchPlayerStatistics::Faction` (`0 = Horde`, `1 = Alliance`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum BgTeamLikeCpp {
    Horde = 0,
    Alliance = 1,
}

impl BgTeamLikeCpp {
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn from_faction_slot(slot: u8) -> Self {
        if slot == 1 {
            Self::Alliance
        } else {
            Self::Horde
        }
    }
}

/// Canonical per-player Battleground scoreboard row (`BattlegroundScore`, `BattlegroundScore.h`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BgPlayerScoreLikeCpp {
    pub team: Option<BgTeamLikeCpp>,
    pub killing_blows: u32,
    pub deaths: u32,
    pub honorable_kills: u32,
    pub bonus_honor: u32,
    pub damage_done: u32,
    pub healing_done: u32,
    pub bg_specific_stats: HashMap<i32, i32>,
    /// Alive state inside an Arena match (`Arena::CheckWinConditions`, `Arena.cpp:138-144`).
    pub alive: bool,
    /// Set when a participant leaves an Arena match early (`Arena::RemovePlayerAtLeave`).
    pub left_match: bool,
}

impl Default for BgPlayerScoreLikeCpp {
    fn default() -> Self {
        Self {
            team: None,
            killing_blows: 0,
            deaths: 0,
            honorable_kills: 0,
            bonus_honor: 0,
            damage_done: 0,
            healing_done: 0,
            bg_specific_stats: HashMap::new(),
            alive: true,
            left_match: false,
        }
    }
}

/// Arena-specific match metadata (`Arena.h`, `Arena.cpp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaMatchMetaLikeCpp {
    pub is_rated: bool,
    pub arena_type: u8,
    /// Arena team IDs indexed by `BgTeamLikeCpp::index()` (`[0] = Horde/Green`, `[1] = Alliance/Gold`).
    pub team_ids: [u32; 2],
    /// Elapsed match duration in ms (`Battleground.cpp:181-189`, draw at `47m`).
    pub elapsed_ms: u32,
    /// Participants already penalized via `Arena::RemovePlayerAtLeave` before match end.
    pub penalized_leavers: Vec<ObjectGuid>,
}

/// Snapshot returned by [`bg_match_mark_player_left_like_cpp`] when a participant deserts
/// an in-progress rated Arena match (`Arena::RemovePlayerAtLeave`, `Arena.cpp:110-136`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaEarlyLeaveInfoLikeCpp {
    pub loser_team_id: u32,
    pub opponent_team_id: u32,
    pub leaver_guid: ObjectGuid,
    pub opponent_participants: Vec<ObjectGuid>,
}

impl BgPlayerScoreLikeCpp {
    /// Convert into `PvpMatchHonorData` for `SMSG_PVP_LOG_DATA`.
    #[must_use]
    pub fn to_pvp_match_honor_data_like_cpp(&self) -> PvpMatchHonorData {
        PvpMatchHonorData {
            honor_kills: self.honorable_kills,
            deaths: self.deaths,
            contribution_points: self.bonus_honor,
        }
    }

    /// Convert BG-specific objective stats into sorted `Vec<PvpMatchPlayerStat>`.
    #[must_use]
    pub fn to_pvp_match_stats_like_cpp(&self) -> Vec<PvpMatchPlayerStat> {
        let mut entries: Vec<(i32, i32)> = self
            .bg_specific_stats
            .iter()
            .map(|(&k, &v)| (k, v))
            .collect();
        entries.sort_by_key(|(id, _)| *id);
        entries
            .into_iter()
            .map(|(pvp_stat_id, pvp_stat_value)| PvpMatchPlayerStat {
                pvp_stat_id,
                pvp_stat_value,
            })
            .collect()
    }
}

/// Canonical per-instance Battleground match state (`Battleground`, `Battleground.h`).
#[derive(Debug, Clone)]
pub struct BgMatchStateLikeCpp {
    pub map_id: u16,
    pub instance_id: u32,
    pub status: BgMatchStatusLikeCpp,
    pub started_at_secs: i64,
    pub ended_at_secs: Option<i64>,
    pub winner: Option<BgTeamLikeCpp>,
    pub team_scores: [u32; 2],
    pub players: HashMap<ObjectGuid, BgPlayerScoreLikeCpp>,
    pub objectives: Option<crate::bg_match_runtime::BgObjectivesRuntimeLikeCpp>,
    pub arena: Option<ArenaMatchMetaLikeCpp>,
    pub end_broadcast_dispatched: bool,
    pub autoclose_remaining_ms: u32,
    pub prep: crate::bg_prep_and_triggers::BgPrepStateLikeCpp,
}

impl BgMatchStateLikeCpp {
    #[must_use]
    pub fn new(map_id: u16, instance_id: u32, now_secs: i64) -> Self {
        let initial_scores = match map_id {
            BG_MAP_ALTERAC_VALLEY_LIKE_CPP => [
                BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP,
                BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP,
            ],
            BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP => [
                BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP,
                BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP,
            ],
            _ => [0, 0],
        };
        let arena = crate::is_arena_map_like_cpp(map_id).then(|| ArenaMatchMetaLikeCpp {
            is_rated: false,
            arena_type: 2,
            team_ids: [0, 0],
            elapsed_ms: 0,
            penalized_leavers: Vec::new(),
        });
        Self {
            map_id,
            instance_id,
            status: BgMatchStatusLikeCpp::InProgress,
            started_at_secs: now_secs,
            ended_at_secs: None,
            winner: None,
            team_scores: initial_scores,
            players: HashMap::new(),
            objectives: crate::bg_match_runtime::BgObjectivesRuntimeLikeCpp::for_map_id_like_cpp(
                map_id,
            ),
            arena,
            end_broadcast_dispatched: false,
            autoclose_remaining_ms: BG_TIME_AUTOCLOSE_MS_LIKE_CPP,
            prep: crate::bg_prep_and_triggers::BgPrepStateLikeCpp::started_like_cpp(),
        }
    }

    /// Win threshold for additive-score battlegrounds (WSG / AB / EotS).
    #[must_use]
    pub const fn win_score_threshold_like_cpp(map_id: u16) -> Option<u32> {
        match map_id {
            BG_MAP_WARSONG_GULCH_LIKE_CPP => Some(BG_WSG_MAX_TEAM_SCORE_LIKE_CPP),
            BG_MAP_ARATHI_BASIN_LIKE_CPP => Some(BG_AB_MAX_TEAM_SCORE_LIKE_CPP),
            BG_MAP_EYE_OF_THE_STORM_LIKE_CPP => Some(BG_EY_MAX_TEAM_SCORE_LIKE_CPP),
            _ => None,
        }
    }

    pub fn ensure_player(
        &mut self,
        guid: ObjectGuid,
        team: Option<BgTeamLikeCpp>,
    ) -> &mut BgPlayerScoreLikeCpp {
        let entry = self.players.entry(guid).or_default();
        if entry.team.is_none() && team.is_some() {
            entry.team = team;
        }
        entry
    }

    pub fn record_damage_done(
        &mut self,
        guid: ObjectGuid,
        team: Option<BgTeamLikeCpp>,
        damage: u32,
    ) {
        if self.status == BgMatchStatusLikeCpp::WaitLeave || damage == 0 {
            return;
        }
        let row = self.ensure_player(guid, team);
        row.damage_done = row.damage_done.saturating_add(damage);
    }

    pub fn record_healing_done(
        &mut self,
        guid: ObjectGuid,
        team: Option<BgTeamLikeCpp>,
        healing: u32,
    ) {
        if self.status == BgMatchStatusLikeCpp::WaitLeave || healing == 0 {
            return;
        }
        let row = self.ensure_player(guid, team);
        row.healing_done = row.healing_done.saturating_add(healing);
    }

    pub fn record_kill(
        &mut self,
        killer_guid: ObjectGuid,
        killer_team: Option<BgTeamLikeCpp>,
        victim_guid: ObjectGuid,
        victim_team: Option<BgTeamLikeCpp>,
        bonus_honor: u32,
    ) {
        if self.status == BgMatchStatusLikeCpp::WaitLeave {
            return;
        }
        let is_arena = self.arena.is_some();
        if !killer_guid.is_empty() && killer_guid != victim_guid {
            let killer = self.ensure_player(killer_guid, killer_team);
            killer.killing_blows = killer.killing_blows.saturating_add(1);
            if !is_arena {
                killer.honorable_kills = killer.honorable_kills.saturating_add(1);
                killer.bonus_honor = killer.bonus_honor.saturating_add(bonus_honor);
            }
        }
        if !victim_guid.is_empty() {
            let victim = self.ensure_player(victim_guid, victim_team);
            victim.deaths = victim.deaths.saturating_add(1);
            victim.alive = false;
        }
        if is_arena {
            self.check_arena_win_conditions_like_cpp(unix_now());
        }
    }

    /// C++ `Arena::CheckWinConditions` (`Arena.cpp:138-144`): ends the match when either
    /// team has zero alive remaining participants while both teams were represented.
    pub fn check_arena_win_conditions_like_cpp(
        &mut self,
        now_secs: i64,
    ) -> Option<Option<BgTeamLikeCpp>> {
        if self.status == BgMatchStatusLikeCpp::WaitLeave || self.arena.is_none() {
            return None;
        }
        let mut total = [0usize; 2];
        let mut alive = [0usize; 2];
        for score in self.players.values() {
            let Some(team) = score.team else {
                continue;
            };
            let idx = team.index();
            total[idx] += 1;
            if score.alive && !score.left_match {
                alive[idx] += 1;
            }
        }
        if total[0] == 0 || total[1] == 0 {
            return None;
        }
        let outcome = match (
            alive[BgTeamLikeCpp::Alliance.index()],
            alive[BgTeamLikeCpp::Horde.index()],
        ) {
            (0, h) if h > 0 => Some(BgTeamLikeCpp::Horde),
            (a, 0) if a > 0 => Some(BgTeamLikeCpp::Alliance),
            (0, 0) => None,
            _ => return None,
        };
        self.end_arena_match_like_cpp(outcome, now_secs);
        Some(outcome)
    }

    /// C++ `Arena::EndBattleground` (`Arena.cpp:146-289`): transitions Arena to `WaitLeave`
    /// with `winner = Some(team)` or `None` (timeout/simultaneous draw), awarding 0 BG honor.
    pub fn end_arena_match_like_cpp(&mut self, winner: Option<BgTeamLikeCpp>, now_secs: i64) {
        if self.status == BgMatchStatusLikeCpp::WaitLeave {
            return;
        }
        self.status = BgMatchStatusLikeCpp::WaitLeave;
        self.winner = winner;
        self.ended_at_secs = Some(now_secs);
    }

    /// Record a BG objective stat (`PvpStat`) and advance team score; automatically
    /// ends the match when the C++ win threshold is reached (`Battleground::EndBattleground`).
    pub fn record_objective_and_score(
        &mut self,
        player_guid: ObjectGuid,
        team: BgTeamLikeCpp,
        pvp_stat_id: i32,
        stat_delta: i32,
        team_score_delta: u32,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        if self.status == BgMatchStatusLikeCpp::WaitLeave {
            return self.winner;
        }
        let row = self.ensure_player(player_guid, Some(team));
        if pvp_stat_id != 0 && stat_delta != 0 {
            let entry = row.bg_specific_stats.entry(pvp_stat_id).or_insert(0);
            *entry = entry.saturating_add(stat_delta);
        }
        if team_score_delta > 0 {
            return self.add_team_score_like_cpp(team, team_score_delta, now_secs);
        }
        None
    }

    /// Advance a team's match score (used by periodic AB/EotS resource ticks and
    /// objective completions), automatically ending the match at the C++ threshold.
    pub fn add_team_score_like_cpp(
        &mut self,
        team: BgTeamLikeCpp,
        team_score_delta: u32,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        if self.status == BgMatchStatusLikeCpp::WaitLeave || team_score_delta == 0 {
            return self.winner;
        }
        let slot = team.index();
        self.team_scores[slot] = self.team_scores[slot].saturating_add(team_score_delta);
        if let Some(threshold) = Self::win_score_threshold_like_cpp(self.map_id)
            && self.team_scores[slot] >= threshold
        {
            self.team_scores[slot] = threshold;
            self.end_match(
                team,
                BG_WINNER_BONUS_HONOR_LIKE_CPP,
                BG_LOSER_BONUS_HONOR_LIKE_CPP,
                now_secs,
            );
            return Some(team);
        }
        None
    }

    /// C++ `Battleground::EndBattleground`: sets `WaitLeave`, records `winner`,
    /// and rewards winner/loser bonus honor to all recorded participants.
    pub fn end_match(
        &mut self,
        winner: BgTeamLikeCpp,
        winner_bonus_honor: u32,
        loser_bonus_honor: u32,
        now_secs: i64,
    ) {
        if self.status == BgMatchStatusLikeCpp::WaitLeave {
            return;
        }
        self.status = BgMatchStatusLikeCpp::WaitLeave;
        self.winner = Some(winner);
        self.ended_at_secs = Some(now_secs);
        for score in self.players.values_mut() {
            let bonus = if score.team == Some(winner) {
                winner_bonus_honor
            } else {
                loser_bonus_honor
            };
            score.bonus_honor = score.bonus_honor.saturating_add(bonus);
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct BgMatchRegistry {
    pub(crate) matches: HashMap<(u16, u32), BgMatchStateLikeCpp>,
}

pub(crate) static BG_MATCH_REGISTRY: LazyLock<Mutex<BgMatchRegistry>> =
    LazyLock::new(|| Mutex::new(BgMatchRegistry::default()));

fn bg_match_player_is_in_progress_probe_like_cpp(player_guid: ObjectGuid) -> bool {
    let Ok(reg) = BG_MATCH_REGISTRY.lock() else {
        return false;
    };
    reg.matches.values().any(|m| {
        m.status == BgMatchStatusLikeCpp::InProgress
            && m.players
                .get(&player_guid)
                .is_some_and(|row| !row.left_match)
    })
}

fn ensure_bg_in_progress_probe_registered_like_cpp() {
    wow_world_core::combat_res_probe::register_player_in_progress_bg_probe_like_cpp(
        bg_match_player_is_in_progress_probe_like_cpp,
    );
}

/// Register a player and their assigned Battleground team in `BG_MATCH_REGISTRY`
/// on `Battleground::AddPlayer` (`Battleground.cpp:989`) so `CMSG_PVP_LOG_DATA`
/// reports their assigned team even before damage or kills occur.
pub fn bg_match_register_player_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
    team: BgTeamLikeCpp,
) {
    ensure_bg_in_progress_probe_registered_like_cpp();
    if !crate::is_battleground_or_arena_map_like_cpp(map_id) {
        return;
    }
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock() {
        let now = unix_now();
        let entry = reg
            .matches
            .entry((map_id, instance_id))
            .or_insert_with(|| BgMatchStateLikeCpp::new(map_id, instance_id, now));
        let row = entry.players.entry(player_guid).or_default();
        row.team = Some(team);
        row.alive = true;
        row.left_match = false;
    }
}

/// Register a player entering an Arena match (`Arena::AddPlayer`, `Arena.cpp:42-65`),
/// recording rated/skirmish metadata and rated Arena team IDs.
pub fn bg_match_register_arena_player_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
    team: BgTeamLikeCpp,
    is_rated: bool,
    arena_type: u8,
    arena_team_id: u32,
) {
    ensure_bg_in_progress_probe_registered_like_cpp();
    crate::bg_prep_and_triggers::install_global_bg_under_map_rescue_hook_like_cpp();
    if !crate::is_arena_map_like_cpp(map_id) {
        return;
    }
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock() {
        let now = unix_now();
        let entry = reg
            .matches
            .entry((map_id, instance_id))
            .or_insert_with(|| BgMatchStateLikeCpp::new(map_id, instance_id, now));
        let meta = entry.arena.get_or_insert(ArenaMatchMetaLikeCpp {
            is_rated,
            arena_type,
            team_ids: [0, 0],
            elapsed_ms: 0,
            penalized_leavers: Vec::new(),
        });
        meta.is_rated |= is_rated;
        if arena_type != 0 {
            meta.arena_type = arena_type;
        }
        if arena_team_id != 0 {
            meta.team_ids[team.index()] = arena_team_id;
        }
        let row = entry.players.entry(player_guid).or_default();
        row.team = Some(team);
        row.alive = true;
        row.left_match = false;
    }
}

/// C++ `Arena::RemovePlayerAtLeave` (`Arena.cpp:110-136`): mark a participant left/dead,
/// re-evaluate `CheckWinConditions`, and return rated early-leave details if the match was
/// still `InProgress` and rated.
#[must_use]
pub fn bg_match_mark_player_left_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
) -> Option<ArenaEarlyLeaveInfoLikeCpp> {
    if !crate::is_arena_map_like_cpp(map_id) {
        return None;
    }
    let mut reg = BG_MATCH_REGISTRY.lock().ok()?;
    let entry = reg.matches.get_mut(&(map_id, instance_id))?;
    let was_in_progress = entry.status == BgMatchStatusLikeCpp::InProgress;
    let player_team = {
        let row = entry.players.get_mut(&player_guid)?;
        row.left_match = true;
        row.alive = false;
        row.team
    };
    let early_leave = if was_in_progress
        && let Some(team) = player_team
        && let Some(meta) = entry.arena.as_mut()
        && meta.is_rated
    {
        let loser_team_id = meta.team_ids[team.index()];
        let opp_slot = 1 - team.index();
        let opp_team_id = meta.team_ids[opp_slot];
        if loser_team_id != 0 && opp_team_id != 0 && !meta.penalized_leavers.contains(&player_guid)
        {
            meta.penalized_leavers.push(player_guid);
            let opp_team = if opp_slot == BgTeamLikeCpp::Alliance.index() {
                BgTeamLikeCpp::Alliance
            } else {
                BgTeamLikeCpp::Horde
            };
            let opponent_participants: Vec<ObjectGuid> = entry
                .players
                .iter()
                .filter_map(|(&g, s)| (s.team == Some(opp_team)).then_some(g))
                .collect();
            Some(ArenaEarlyLeaveInfoLikeCpp {
                loser_team_id,
                opponent_team_id: opp_team_id,
                leaver_guid: player_guid,
                opponent_participants,
            })
        } else {
            None
        }
    } else {
        None
    };
    entry.check_arena_win_conditions_like_cpp(unix_now());
    early_leave
}

/// Record damage dealt by a player inside a Battleground or Arena instance.
pub fn bg_match_record_damage_done_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
    team: Option<BgTeamLikeCpp>,
    damage: u32,
) {
    if !crate::is_battleground_or_arena_map_like_cpp(map_id) || damage == 0 {
        return;
    }
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock() {
        let now = unix_now();
        reg.matches
            .entry((map_id, instance_id))
            .or_insert_with(|| BgMatchStateLikeCpp::new(map_id, instance_id, now))
            .record_damage_done(player_guid, team, damage);
    }
}

/// Record healing done by a player inside a Battleground or Arena instance.
pub fn bg_match_record_healing_done_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
    team: Option<BgTeamLikeCpp>,
    healing: u32,
) {
    if !crate::is_battleground_or_arena_map_like_cpp(map_id) || healing == 0 {
        return;
    }
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock() {
        let now = unix_now();
        reg.matches
            .entry((map_id, instance_id))
            .or_insert_with(|| BgMatchStateLikeCpp::new(map_id, instance_id, now))
            .record_healing_done(player_guid, team, healing);
    }
}

/// Record a PvP kill/death inside a Battleground or Arena instance.
pub fn bg_match_record_kill_like_cpp(
    map_id: u16,
    instance_id: u32,
    killer_guid: ObjectGuid,
    killer_team: Option<BgTeamLikeCpp>,
    victim_guid: ObjectGuid,
    victim_team: Option<BgTeamLikeCpp>,
    bonus_honor: u32,
) {
    if !crate::is_battleground_or_arena_map_like_cpp(map_id) {
        return;
    }
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock() {
        let now = unix_now();
        reg.matches
            .entry((map_id, instance_id))
            .or_insert_with(|| BgMatchStateLikeCpp::new(map_id, instance_id, now))
            .record_kill(
                killer_guid,
                killer_team,
                victim_guid,
                victim_team,
                bonus_honor,
            );
    }
}

/// Record a BG objective capture/assault/defense and check automatic win threshold.
pub fn bg_match_record_objective_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
    team: BgTeamLikeCpp,
    pvp_stat_id: i32,
    stat_delta: i32,
    team_score_delta: u32,
) -> Option<BgTeamLikeCpp> {
    if !crate::is_non_arena_battleground_map_like_cpp(map_id) {
        return None;
    }
    let mut reg = BG_MATCH_REGISTRY.lock().ok()?;
    let now = unix_now();
    reg.matches
        .entry((map_id, instance_id))
        .or_insert_with(|| BgMatchStateLikeCpp::new(map_id, instance_id, now))
        .record_objective_and_score(
            player_guid,
            team,
            pvp_stat_id,
            stat_delta,
            team_score_delta,
            now,
        )
}

/// Snapshot a player's live Battleground score row for `SMSG_PVP_LOG_DATA`.
#[must_use]
pub fn bg_match_player_score_snapshot_like_cpp(
    map_id: u16,
    instance_id: u32,
    player_guid: ObjectGuid,
) -> BgPlayerScoreLikeCpp {
    BG_MATCH_REGISTRY
        .lock()
        .ok()
        .and_then(|reg| {
            reg.matches
                .get(&(map_id, instance_id))
                .and_then(|m| m.players.get(&player_guid))
                .cloned()
        })
        .unwrap_or_default()
}

/// Clear a finished Battleground instance from the canonical registry.
pub fn bg_match_clear_instance_like_cpp(map_id: u16, instance_id: u32) {
    if let Ok(mut reg) = BG_MATCH_REGISTRY.lock() {
        reg.matches.remove(&(map_id, instance_id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wsg_flag_captures_track_stats_and_trigger_cpp_win_condition_and_bonus_honor() {
        let mut match_state = BgMatchStateLikeCpp::new(BG_MAP_WARSONG_GULCH_LIKE_CPP, 99, 1_000);
        let ally = ObjectGuid::create_player(1, 101);
        let horde = ObjectGuid::create_player(1, 202);

        match_state.record_damage_done(ally, Some(BgTeamLikeCpp::Alliance), 12_500);
        match_state.record_healing_done(horde, Some(BgTeamLikeCpp::Horde), 8_400);
        match_state.record_kill(
            ally,
            Some(BgTeamLikeCpp::Alliance),
            horde,
            Some(BgTeamLikeCpp::Horde),
            20,
        );

        assert_eq!(
            match_state.record_objective_and_score(
                ally,
                BgTeamLikeCpp::Alliance,
                PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP,
                1,
                1,
                1_030,
            ),
            None
        );
        assert_eq!(
            match_state.record_objective_and_score(
                ally,
                BgTeamLikeCpp::Alliance,
                PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP,
                1,
                1,
                1_060,
            ),
            None
        );
        assert_eq!(
            match_state.record_objective_and_score(
                ally,
                BgTeamLikeCpp::Alliance,
                PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP,
                1,
                1,
                1_090,
            ),
            Some(BgTeamLikeCpp::Alliance)
        );

        assert_eq!(match_state.status, BgMatchStatusLikeCpp::WaitLeave);
        assert_eq!(match_state.winner, Some(BgTeamLikeCpp::Alliance));
        assert_eq!(match_state.team_scores[BgTeamLikeCpp::Alliance.index()], 3);

        let ally_row = match_state.players.get(&ally).unwrap();
        assert_eq!(ally_row.killing_blows, 1);
        assert_eq!(ally_row.damage_done, 12_500);
        assert_eq!(ally_row.bonus_honor, 20 + BG_WINNER_BONUS_HONOR_LIKE_CPP);
        assert_eq!(
            ally_row.to_pvp_match_stats_like_cpp(),
            vec![PvpMatchPlayerStat {
                pvp_stat_id: PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP,
                pvp_stat_value: 3,
            }]
        );

        let horde_row = match_state.players.get(&horde).unwrap();
        assert_eq!(horde_row.deaths, 1);
        assert_eq!(horde_row.healing_done, 8_400);
        assert_eq!(horde_row.bonus_honor, BG_LOSER_BONUS_HONOR_LIKE_CPP);
    }

    #[test]
    fn arathi_basin_win_threshold_caps_at_1600_resources() {
        let mut match_state = BgMatchStateLikeCpp::new(BG_MAP_ARATHI_BASIN_LIKE_CPP, 100, 2_000);
        let horde = ObjectGuid::create_player(1, 303);
        let winner = match_state.record_objective_and_score(
            horde,
            BgTeamLikeCpp::Horde,
            PVP_STAT_AB_BASES_ASSAULTED_LIKE_CPP,
            1,
            1_650,
            2_300,
        );
        assert_eq!(winner, Some(BgTeamLikeCpp::Horde));
        assert_eq!(
            match_state.team_scores[BgTeamLikeCpp::Horde.index()],
            BG_AB_MAX_TEAM_SCORE_LIKE_CPP
        );
    }
}
