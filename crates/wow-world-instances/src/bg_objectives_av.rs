// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.29 WotLK 3.4.3 Alterac Valley (`BattlegroundAV.h/.cpp`, L16 / #48)
//! interactive reinforcement, graveyard, tower/bunker, mine, captain, and boss
//! objective state machine.

use wow_core::ObjectGuid;

use crate::bg_match_tracker::{
    BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP, BG_LOSER_BONUS_HONOR_LIKE_CPP,
    BG_WINNER_BONUS_HONOR_LIKE_CPP, BgMatchStateLikeCpp, BgTeamLikeCpp,
    PVP_STAT_AV_GRAVEYARDS_ASSAULTED_LIKE_CPP, PVP_STAT_AV_GRAVEYARDS_DEFENDED_LIKE_CPP,
    PVP_STAT_AV_MINES_CAPTURED_LIKE_CPP, PVP_STAT_AV_TOWERS_ASSAULTED_LIKE_CPP,
    PVP_STAT_AV_TOWERS_DEFENDED_LIKE_CPP,
};

/// C++ `BG_AV_CAPTIME` (`BattlegroundAV.h:26`: 4 minutes).
pub const BG_AV_CAP_TIME_MS_LIKE_CPP: u32 = 240_000;
/// C++ `BG_AV_SNOWFALL_FIRSTCAP` (`BattlegroundAV.h:27`: 5 minutes).
pub const BG_AV_SNOWFALL_FIRST_CAP_MS_LIKE_CPP: u32 = 300_000;
/// C++ `SEND_MSG_NEAR_LOSE` (`BattlegroundAV.h:30`).
pub const BG_AV_NEAR_LOSE_THRESHOLD_LIKE_CPP: u32 = 120;
/// C++ `BG_AV_RES_CAPTAIN` (`BattlegroundAV.h:37`).
pub const BG_AV_RES_CAPTAIN_LIKE_CPP: i32 = 100;
/// C++ `BG_AV_RES_TOWER` (`BattlegroundAV.h:41`).
pub const BG_AV_RES_TOWER_LIKE_CPP: i32 = 75;
/// C++ `AV_MINE_TICK_TIMER` (`BattlegroundAV.h:119`: 45 seconds).
pub const BG_AV_MINE_TICK_TIMER_MS_LIKE_CPP: u32 = 45_000;
/// C++ `AV_MINE_RECLAIM_TIMER` (`BattlegroundAV.h:120`: 20 minutes).
pub const BG_AV_MINE_RECLAIM_TIMER_MS_LIKE_CPP: u32 = 1_200_000;
/// C++ `BG_AV_NODES_MAX` (`BattlegroundAV.h:188`).
pub const BG_AV_NODE_COUNT_LIKE_CPP: usize = 15;

/// C++ `BG_AV_Nodes` (`BattlegroundAV.h:170-189`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum AvNodeLikeCpp {
    FirstAidStation = 0,
    StormpikeGrave = 1,
    StoneheartGrave = 2,
    SnowfallGrave = 3,
    IcebloodGrave = 4,
    FrostwolfGrave = 5,
    FrostwolfHut = 6,
    DunbaldarSouth = 7,
    DunbaldarNorth = 8,
    IcewingBunker = 9,
    StoneheartBunker = 10,
    IcebloodTower = 11,
    TowerPoint = 12,
    FrostwolfEastTower = 13,
    FrostwolfWestTower = 14,
}

impl AvNodeLikeCpp {
    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn is_tower(self) -> bool {
        (self as usize) >= (Self::DunbaldarSouth as usize)
    }

    #[must_use]
    pub const fn from_index(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::FirstAidStation),
            1 => Some(Self::StormpikeGrave),
            2 => Some(Self::StoneheartGrave),
            3 => Some(Self::SnowfallGrave),
            4 => Some(Self::IcebloodGrave),
            5 => Some(Self::FrostwolfGrave),
            6 => Some(Self::FrostwolfHut),
            7 => Some(Self::DunbaldarSouth),
            8 => Some(Self::DunbaldarNorth),
            9 => Some(Self::IcewingBunker),
            10 => Some(Self::StoneheartBunker),
            11 => Some(Self::IcebloodTower),
            12 => Some(Self::TowerPoint),
            13 => Some(Self::FrostwolfEastTower),
            14 => Some(Self::FrostwolfWestTower),
            _ => None,
        }
    }
}

/// C++ `BG_AV_States` (`BattlegroundAV.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AvNodeStateLikeCpp {
    Neutral,
    Controlled,
    Assaulted,
    Destroyed,
}

/// Per-node runtime record (`BG_AV_NodeInfo`, `BattlegroundAV.h:1577-1586`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvNodeInfoLikeCpp {
    pub state: AvNodeStateLikeCpp,
    pub total_owner: Option<BgTeamLikeCpp>,
    pub owner: Option<BgTeamLikeCpp>,
    pub prev_owner: Option<BgTeamLikeCpp>,
    pub timer_ms: u32,
    pub is_tower: bool,
}

/// C++ `AV_NORTH_MINE` (`0`) / `AV_SOUTH_MINE` (`1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum AvMineLikeCpp {
    North = 0,
    South = 1,
}

fn opposite_team(team: BgTeamLikeCpp) -> BgTeamLikeCpp {
    match team {
        BgTeamLikeCpp::Alliance => BgTeamLikeCpp::Horde,
        BgTeamLikeCpp::Horde => BgTeamLikeCpp::Alliance,
    }
}

/// Canonical Alterac Valley objective & reinforcement state (`BattlegroundAV`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvObjectivesStateLikeCpp {
    /// Remaining reinforcements indexed by `BgTeamLikeCpp::index()` (`0=Horde, 1=Alliance`).
    pub reinforcements: [u32; 2],
    pub informed_near_lose: [bool; 2],
    pub captain_alive: [bool; 2],
    pub mine_owner: [Option<BgTeamLikeCpp>; 2],
    pub mine_reclaim_timer_ms: [u32; 2],
    pub mine_tick_timer_ms: u32,
    pub nodes: [AvNodeInfoLikeCpp; BG_AV_NODE_COUNT_LIKE_CPP],
}

impl AvObjectivesStateLikeCpp {
    /// Initialize a fresh Alterac Valley match (`BattlegroundAV::Reset`, `BattlegroundAV.cpp:1445-1466`).
    #[must_use]
    pub fn new_like_cpp() -> Self {
        let mut nodes = [AvNodeInfoLikeCpp {
            state: AvNodeStateLikeCpp::Neutral,
            total_owner: None,
            owner: None,
            prev_owner: None,
            timer_ms: 0,
            is_tower: false,
        }; BG_AV_NODE_COUNT_LIKE_CPP];

        // Alliance graveyards (`0..=2`) and towers (`7..=10`).
        for idx in 0..=2 {
            nodes[idx] = AvNodeInfoLikeCpp {
                state: AvNodeStateLikeCpp::Controlled,
                total_owner: Some(BgTeamLikeCpp::Alliance),
                owner: Some(BgTeamLikeCpp::Alliance),
                prev_owner: Some(BgTeamLikeCpp::Alliance),
                timer_ms: 0,
                is_tower: false,
            };
        }
        for idx in 7..=10 {
            nodes[idx] = AvNodeInfoLikeCpp {
                state: AvNodeStateLikeCpp::Controlled,
                total_owner: Some(BgTeamLikeCpp::Alliance),
                owner: Some(BgTeamLikeCpp::Alliance),
                prev_owner: Some(BgTeamLikeCpp::Alliance),
                timer_ms: 0,
                is_tower: true,
            };
        }
        // Horde graveyards (`4..=6`) and towers (`11..=14`).
        for idx in 4..=6 {
            nodes[idx] = AvNodeInfoLikeCpp {
                state: AvNodeStateLikeCpp::Controlled,
                total_owner: Some(BgTeamLikeCpp::Horde),
                owner: Some(BgTeamLikeCpp::Horde),
                prev_owner: Some(BgTeamLikeCpp::Horde),
                timer_ms: 0,
                is_tower: false,
            };
        }
        for idx in 11..=14 {
            nodes[idx] = AvNodeInfoLikeCpp {
                state: AvNodeStateLikeCpp::Controlled,
                total_owner: Some(BgTeamLikeCpp::Horde),
                owner: Some(BgTeamLikeCpp::Horde),
                prev_owner: Some(BgTeamLikeCpp::Horde),
                timer_ms: 0,
                is_tower: true,
            };
        }
        // Snowfall Graveyard (`3`) starts neutral (`BattlegroundAV.cpp:1464`).

        Self {
            reinforcements: [
                BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP,
                BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP,
            ],
            informed_near_lose: [false, false],
            captain_alive: [true, true],
            mine_owner: [None, None],
            mine_reclaim_timer_ms: [0, 0],
            mine_tick_timer_ms: BG_AV_MINE_TICK_TIMER_MS_LIKE_CPP,
            nodes,
        }
    }

    /// C++ `BattlegroundAV::UpdateScore(team, points)` (`BattlegroundAV.cpp:257-281`).
    /// Returns `Some(winner)` if `team` reached 0 reinforcements.
    pub fn update_reinforcements_like_cpp(
        &mut self,
        team: BgTeamLikeCpp,
        delta: i32,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        let idx = team.index();
        let next = (self.reinforcements[idx] as i32).saturating_add(delta);
        if next <= 0 {
            self.reinforcements[idx] = 0;
            match_state.team_scores[idx] = 0;
            let winner = opposite_team(team);
            match_state.end_match(
                winner,
                BG_WINNER_BONUS_HONOR_LIKE_CPP,
                BG_LOSER_BONUS_HONOR_LIKE_CPP,
                now_secs,
            );
            return Some(winner);
        }
        self.reinforcements[idx] = next as u32;
        match_state.team_scores[idx] = next as u32;
        if delta < 0
            && !self.informed_near_lose[idx]
            && self.reinforcements[idx] < BG_AV_NEAR_LOSE_THRESHOLD_LIKE_CPP
        {
            self.informed_near_lose[idx] = true;
        }
        None
    }

    /// C++ `BattlegroundAV::HandleKillPlayer` (`BattlegroundAV.cpp:58-65`): `-1` reinforcement.
    pub fn on_player_killed_like_cpp(
        &mut self,
        victim_team: BgTeamLikeCpp,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        self.update_reinforcements_like_cpp(victim_team, -1, match_state, now_secs)
    }

    /// C++ `BattlegroundAV::HandleKillUnit` captain kill (`BattlegroundAV.cpp:105-136`): `-100` reinforcements.
    pub fn on_captain_killed_like_cpp(
        &mut self,
        captain_team: BgTeamLikeCpp,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        let idx = captain_team.index();
        if !self.captain_alive[idx] {
            return None;
        }
        self.captain_alive[idx] = false;
        self.update_reinforcements_like_cpp(
            captain_team,
            -BG_AV_RES_CAPTAIN_LIKE_CPP,
            match_state,
            now_secs,
        )
    }

    /// C++ `BattlegroundAV::HandleKillUnit` faction general kill (`Vanndar` / `Drek'Thar`).
    pub fn on_boss_killed_like_cpp(
        &mut self,
        boss_team: BgTeamLikeCpp,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> BgTeamLikeCpp {
        let winner = opposite_team(boss_team);
        match_state.end_match(
            winner,
            BG_WINNER_BONUS_HONOR_LIKE_CPP,
            BG_LOSER_BONUS_HONOR_LIKE_CPP,
            now_secs,
        );
        winner
    }

    /// C++ `BattlegroundAV::EventPlayerAssaultsPoint` (`BattlegroundAV.cpp:933-1020`).
    pub fn assault_node_like_cpp(
        &mut self,
        node: AvNodeLikeCpp,
        attacker_team: BgTeamLikeCpp,
        player_guid: ObjectGuid,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> bool {
        let info = &mut self.nodes[node.index()];
        if info.state == AvNodeStateLikeCpp::Destroyed
            || info.owner == Some(attacker_team)
            || info.total_owner == Some(attacker_team)
        {
            return false;
        }
        let first_snowfall_cap =
            node == AvNodeLikeCpp::SnowfallGrave && info.total_owner.is_none();
        info.prev_owner = info.owner;
        info.owner = Some(attacker_team);
        info.state = AvNodeStateLikeCpp::Assaulted;
        info.timer_ms = if first_snowfall_cap {
            BG_AV_SNOWFALL_FIRST_CAP_MS_LIKE_CPP
        } else {
            BG_AV_CAP_TIME_MS_LIKE_CPP
        };
        let stat_id = if info.is_tower {
            PVP_STAT_AV_TOWERS_ASSAULTED_LIKE_CPP
        } else {
            PVP_STAT_AV_GRAVEYARDS_ASSAULTED_LIKE_CPP
        };
        let _ = match_state.record_objective_and_score(
            player_guid,
            attacker_team,
            stat_id,
            1,
            0,
            now_secs,
        );
        true
    }

    /// C++ `BattlegroundAV::EventPlayerDefendsPoint` (`BattlegroundAV.cpp:867-931`).
    pub fn defend_node_like_cpp(
        &mut self,
        node: AvNodeLikeCpp,
        defender_team: BgTeamLikeCpp,
        player_guid: ObjectGuid,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> bool {
        let info = &mut self.nodes[node.index()];
        if info.state != AvNodeStateLikeCpp::Assaulted || info.owner == Some(defender_team) {
            return false;
        }
        if info.total_owner.is_none() {
            // Neutral Snowfall contested flip delegates to assault (`BattlegroundAV.cpp:877-882`).
            return self.assault_node_like_cpp(
                node,
                defender_team,
                player_guid,
                match_state,
                now_secs,
            );
        }
        if info.prev_owner != Some(defender_team) {
            return false;
        }
        info.owner = Some(defender_team);
        info.total_owner = Some(defender_team);
        info.state = AvNodeStateLikeCpp::Controlled;
        info.timer_ms = 0;
        let stat_id = if info.is_tower {
            PVP_STAT_AV_TOWERS_DEFENDED_LIKE_CPP
        } else {
            PVP_STAT_AV_GRAVEYARDS_DEFENDED_LIKE_CPP
        };
        let _ = match_state.record_objective_and_score(
            player_guid,
            defender_team,
            stat_id,
            1,
            0,
            now_secs,
        );
        true
    }

    /// C++ `BattlegroundAV::ChangeMineOwner` (`BattlegroundAV.cpp:610-650`).
    pub fn capture_mine_like_cpp(
        &mut self,
        mine: AvMineLikeCpp,
        team: BgTeamLikeCpp,
        player_guid: ObjectGuid,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> bool {
        let idx = mine as usize;
        if self.mine_owner[idx] == Some(team) {
            return false;
        }
        self.mine_owner[idx] = Some(team);
        self.mine_reclaim_timer_ms[idx] = BG_AV_MINE_RECLAIM_TIMER_MS_LIKE_CPP;
        let _ = match_state.record_objective_and_score(
            player_guid,
            team,
            PVP_STAT_AV_MINES_CAPTURED_LIKE_CPP,
            1,
            0,
            now_secs,
        );
        true
    }

    /// C++ `BattlegroundAV::PostUpdateImpl(diff)` (`BattlegroundAV.cpp:360-416`).
    pub fn tick_like_cpp(
        &mut self,
        diff_ms: u32,
        match_state: &mut BgMatchStateLikeCpp,
        now_secs: i64,
    ) -> Option<BgTeamLikeCpp> {
        let mut mine_tick_fired = false;
        if self.mine_tick_timer_ms > diff_ms {
            self.mine_tick_timer_ms -= diff_ms;
        } else {
            mine_tick_fired = true;
            self.mine_tick_timer_ms = BG_AV_MINE_TICK_TIMER_MS_LIKE_CPP;
        }

        for mine_idx in 0..2 {
            if let Some(owner) = self.mine_owner[mine_idx] {
                if mine_tick_fired {
                    let _ = self.update_reinforcements_like_cpp(owner, 1, match_state, now_secs);
                }
                if self.mine_reclaim_timer_ms[mine_idx] > diff_ms {
                    self.mine_reclaim_timer_ms[mine_idx] -= diff_ms;
                } else {
                    self.mine_owner[mine_idx] = None;
                    self.mine_reclaim_timer_ms[mine_idx] = 0;
                }
            }
        }

        for idx in 0..BG_AV_NODE_COUNT_LIKE_CPP {
            if self.nodes[idx].state != AvNodeStateLikeCpp::Assaulted {
                continue;
            }
            if self.nodes[idx].timer_ms > diff_ms {
                self.nodes[idx].timer_ms -= diff_ms;
                continue;
            }
            self.nodes[idx].timer_ms = 0;
            let owner = self.nodes[idx].owner;
            if self.nodes[idx].is_tower {
                self.nodes[idx].state = AvNodeStateLikeCpp::Destroyed;
                self.nodes[idx].total_owner = owner;
                if let Some(capturing_team) = owner {
                    let losing_team = opposite_team(capturing_team);
                    if let Some(winner) = self.update_reinforcements_like_cpp(
                        losing_team,
                        -BG_AV_RES_TOWER_LIKE_CPP,
                        match_state,
                        now_secs,
                    ) {
                        return Some(winner);
                    }
                }
            } else {
                self.nodes[idx].state = AvNodeStateLikeCpp::Controlled;
                self.nodes[idx].total_owner = owner;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bg_match_tracker::{BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BgMatchStatusLikeCpp};

    #[test]
    fn av_reinforcements_towers_mines_captains_and_boss_match_cpp_343() {
        let mut av = AvObjectivesStateLikeCpp::new_like_cpp();
        let mut match_state = BgMatchStateLikeCpp::new(
            BG_MAP_ALTERAC_VALLEY_LIKE_CPP,
            99,
            1000,
        );
        let ally = ObjectGuid::create_player(1, 10);
        let horde = ObjectGuid::create_player(1, 20);

        assert_eq!(av.reinforcements[BgTeamLikeCpp::Alliance.index()], 700);
        assert_eq!(av.reinforcements[BgTeamLikeCpp::Horde.index()], 700);
        assert_eq!(
            av.nodes[AvNodeLikeCpp::SnowfallGrave.index()].state,
            AvNodeStateLikeCpp::Neutral
        );

        // Snowfall first assault uses 5:00 timer (300_000 ms).
        assert!(av.assault_node_like_cpp(
            AvNodeLikeCpp::SnowfallGrave,
            BgTeamLikeCpp::Alliance,
            ally,
            &mut match_state,
            1010,
        ));
        assert_eq!(
            av.nodes[AvNodeLikeCpp::SnowfallGrave.index()].timer_ms,
            BG_AV_SNOWFALL_FIRST_CAP_MS_LIKE_CPP
        );
        av.tick_like_cpp(BG_AV_SNOWFALL_FIRST_CAP_MS_LIKE_CPP, &mut match_state, 1310);
        assert_eq!(
            av.nodes[AvNodeLikeCpp::SnowfallGrave.index()].state,
            AvNodeStateLikeCpp::Controlled
        );
        assert_eq!(
            av.nodes[AvNodeLikeCpp::SnowfallGrave.index()].total_owner,
            Some(BgTeamLikeCpp::Alliance)
        );

        // Alliance assaults Horde Iceblood Tower -> 4:00 cap -> Destroyed (-75 Horde).
        assert!(av.assault_node_like_cpp(
            AvNodeLikeCpp::IcebloodTower,
            BgTeamLikeCpp::Alliance,
            ally,
            &mut match_state,
            1320,
        ));
        assert_eq!(
            av.nodes[AvNodeLikeCpp::IcebloodTower.index()].timer_ms,
            BG_AV_CAP_TIME_MS_LIKE_CPP
        );
        av.tick_like_cpp(BG_AV_CAP_TIME_MS_LIKE_CPP, &mut match_state, 1560);
        assert_eq!(
            av.nodes[AvNodeLikeCpp::IcebloodTower.index()].state,
            AvNodeStateLikeCpp::Destroyed
        );
        assert_eq!(av.reinforcements[BgTeamLikeCpp::Horde.index()], 625);

        // Horde assaults Dun Baldar South, Alliance defends before cap.
        assert!(av.assault_node_like_cpp(
            AvNodeLikeCpp::DunbaldarSouth,
            BgTeamLikeCpp::Horde,
            horde,
            &mut match_state,
            1570,
        ));
        assert!(av.defend_node_like_cpp(
            AvNodeLikeCpp::DunbaldarSouth,
            BgTeamLikeCpp::Alliance,
            ally,
            &mut match_state,
            1580,
        ));
        assert_eq!(
            av.nodes[AvNodeLikeCpp::DunbaldarSouth.index()].state,
            AvNodeStateLikeCpp::Controlled
        );

        // Kill Horde Captain Galvangar -> -100 Horde reinforcements (idempotent on 2nd call).
        assert!(av
            .on_captain_killed_like_cpp(BgTeamLikeCpp::Horde, &mut match_state, 1600)
            .is_none());
        assert_eq!(av.reinforcements[BgTeamLikeCpp::Horde.index()], 525);
        assert!(av
            .on_captain_killed_like_cpp(BgTeamLikeCpp::Horde, &mut match_state, 1601)
            .is_none());
        assert_eq!(av.reinforcements[BgTeamLikeCpp::Horde.index()], 525);

        // North Mine captured by Alliance -> +1 Alliance reinforcement on 45s tick.
        assert!(av.capture_mine_like_cpp(
            AvMineLikeCpp::North,
            BgTeamLikeCpp::Alliance,
            ally,
            &mut match_state,
            1610,
        ));
        av.tick_like_cpp(BG_AV_MINE_TICK_TIMER_MS_LIKE_CPP, &mut match_state, 1655);
        assert_eq!(av.reinforcements[BgTeamLikeCpp::Alliance.index()], 701);

        // Killing Horde Boss Drek'Thar immediately awards Alliance victory.
        let winner = av.on_boss_killed_like_cpp(BgTeamLikeCpp::Horde, &mut match_state, 1700);
        assert_eq!(winner, BgTeamLikeCpp::Alliance);
        assert_eq!(match_state.status, BgMatchStatusLikeCpp::WaitLeave);
        assert_eq!(match_state.winner, Some(BgTeamLikeCpp::Alliance));
    }
}
