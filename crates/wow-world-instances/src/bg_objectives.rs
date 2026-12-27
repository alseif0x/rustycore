// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.25 WotLK 3.4.3 Battleground interactive objective mechanics
//! (`BattlegroundWS.h/.cpp`, `BattlegroundAB.h/.cpp`, `BattlegroundEY.h/.cpp`,
//! L16 / #48):
//! - **Warsong Gulch (`WsgObjectivesStateLikeCpp`):** flag pickup, drop, 10s
//!   auto-return, friendly return (`PVP_STAT_WSG_FLAG_RETURNS`), enemy flag
//!   capture (`PVP_STAT_WSG_FLAG_CAPTURES`), and 23s flag respawn timer.
//! - **Arathi Basin (`AbObjectivesStateLikeCpp`):** 5 capture nodes, assault
//!   (`PVP_STAT_AB_BASES_ASSAULTED`), defend (`PVP_STAT_AB_BASES_DEFENDED`),
//!   60s contested capture timer, and 2s resource tick (`[0, 2, 3, 4, 7, 60]`).
//! - **Eye of the Storm (`EyObjectivesStateLikeCpp`):** 4 control towers, 2s
//!   resource tick (`[1, 2, 5, 10]`), and neutral center flag pickup/drop/capture
//!   awarding `[75, 85, 100, 500]` points + `PVP_STAT_EY_FLAG_CAPTURES`.

use wow_core::ObjectGuid;
use wow_world_core::session::connection_identity::unix_now;

use crate::bg_match_tracker::{
    BgMatchStateLikeCpp, BgTeamLikeCpp, PVP_STAT_AB_BASES_ASSAULTED_LIKE_CPP,
    PVP_STAT_AB_BASES_DEFENDED_LIKE_CPP, PVP_STAT_EY_FLAG_CAPTURES_LIKE_CPP,
    PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP, PVP_STAT_WSG_FLAG_RETURNS_LIKE_CPP,
};

/// C++ `BattlegroundWS.h` constants.
pub const BG_WS_FLAG_RESPAWN_TIME_MS_LIKE_CPP: u32 = 23_000;
pub const BG_WS_FLAG_DROP_TIME_MS_LIKE_CPP: u32 = 10_000;
pub const BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP: u32 = 23333;
pub const BG_WS_SPELL_SILVERWING_FLAG_LIKE_CPP: u32 = 23335;
pub const BG_WS_SPELL_FOCUSED_ASSAULT_LIKE_CPP: u32 = 46392;
pub const BG_WS_SPELL_BRUTAL_ASSAULT_LIKE_CPP: u32 = 46393;

/// C++ `BattlegroundAB.h` constants (`3.4.3` WotLK Classic values).
pub const BG_AB_NODE_COUNT_LIKE_CPP: usize = 5;
pub const BG_AB_CAPTURE_TIME_MS_LIKE_CPP: u32 = 60_000;
pub const BG_AB_TICK_INTERVAL_MS_LIKE_CPP: u32 = 2_000;
pub const BG_AB_TICK_POINTS_LIKE_CPP: [u32; 6] = [0, 2, 3, 4, 7, 60];

/// C++ `BattlegroundEY.h` constants (`3.4.3` WotLK Classic values).
pub const BG_EY_TOWER_COUNT_LIKE_CPP: usize = 4;
pub const BG_EY_TICK_INTERVAL_MS_LIKE_CPP: u32 = 2_000;
pub const BG_EY_TICK_POINTS_LIKE_CPP: [u32; 4] = [1, 2, 5, 10];
pub const BG_EY_FLAG_CAPTURE_POINTS_LIKE_CPP: [u32; 4] = [75, 85, 100, 500];
pub const BG_EY_FLAG_RESPAWN_TIME_MS_LIKE_CPP: u32 = 10_000;

/// C++ `BG_WS_FlagState` (`BattlegroundWS.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WsgFlagStateLikeCpp {
    #[default]
    AtBase,
    OnPlayer(ObjectGuid),
    OnGround {
        drop_timer_ms: u32,
    },
    WaitRespawn {
        respawn_timer_ms: u32,
    },
}

/// Warsong Gulch interactive flag state machine (`BattlegroundWS.cpp`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WsgObjectivesStateLikeCpp {
    /// Indexed by `BgTeamLikeCpp::index()` (`0 = Horde flag`, `1 = Alliance flag`).
    pub flags: [WsgFlagStateLikeCpp; 2],
}

impl WsgObjectivesStateLikeCpp {
    /// Player clicks a flag (`flag_owner_team`'s flag).
    /// - Enemy flag (`AtBase` or `OnGround`): player picks it up (`OnPlayer`).
    /// - Own dropped flag (`OnGround`): player returns it (`AtBase`) + `FLAG_RETURNS` stat.
    /// Returns `Some(flag_carrier_spell_id)` on pickup, or `None` otherwise.
    pub fn interact_flag_like_cpp(
        &mut self,
        bg: &mut BgMatchStateLikeCpp,
        player_guid: ObjectGuid,
        player_team: BgTeamLikeCpp,
        flag_owner_team: BgTeamLikeCpp,
    ) -> Result<Option<u32>, &'static str> {
        let idx = flag_owner_team.index();
        if player_team == flag_owner_team {
            // Own flag can only be returned while OnGround.
            if matches!(self.flags[idx], WsgFlagStateLikeCpp::OnGround { .. }) {
                self.flags[idx] = WsgFlagStateLikeCpp::AtBase;
                let _ = bg.record_objective_and_score(
                    player_guid,
                    player_team,
                    PVP_STAT_WSG_FLAG_RETURNS_LIKE_CPP,
                    1,
                    0,
                    unix_now(),
                );
                return Ok(None);
            }
            return Err("own flag is not dropped");
        }

        // Enemy flag pickup from base or ground.
        match self.flags[idx] {
            WsgFlagStateLikeCpp::AtBase | WsgFlagStateLikeCpp::OnGround { .. } => {
                self.flags[idx] = WsgFlagStateLikeCpp::OnPlayer(player_guid);
                let spell_id = match flag_owner_team {
                    BgTeamLikeCpp::Horde => BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP,
                    BgTeamLikeCpp::Alliance => BG_WS_SPELL_SILVERWING_FLAG_LIKE_CPP,
                };
                Ok(Some(spell_id))
            }
            _ => Err("enemy flag cannot be picked up in current state"),
        }
    }

    /// Carrier drops held enemy flag (death, stealth, immunity, or manual drop).
    pub fn drop_flag_carried_by_like_cpp(
        &mut self,
        carrier_guid: ObjectGuid,
    ) -> Option<BgTeamLikeCpp> {
        for team in [BgTeamLikeCpp::Horde, BgTeamLikeCpp::Alliance] {
            if self.flags[team.index()] == WsgFlagStateLikeCpp::OnPlayer(carrier_guid) {
                self.flags[team.index()] = WsgFlagStateLikeCpp::OnGround {
                    drop_timer_ms: BG_WS_FLAG_DROP_TIME_MS_LIKE_CPP,
                };
                return Some(team);
            }
        }
        None
    }

    /// Carrier enters own flag room to capture the enemy flag (`BattlegroundWS::EventPlayerCapturedFlag`).
    /// Requires: player carries enemy flag AND own team's flag is `AtBase`.
    pub fn try_capture_flag_like_cpp(
        &mut self,
        bg: &mut BgMatchStateLikeCpp,
        carrier_guid: ObjectGuid,
        carrier_team: BgTeamLikeCpp,
    ) -> bool {
        let enemy_team = match carrier_team {
            BgTeamLikeCpp::Horde => BgTeamLikeCpp::Alliance,
            BgTeamLikeCpp::Alliance => BgTeamLikeCpp::Horde,
        };
        if self.flags[enemy_team.index()] != WsgFlagStateLikeCpp::OnPlayer(carrier_guid) {
            return false;
        }
        if self.flags[carrier_team.index()] != WsgFlagStateLikeCpp::AtBase {
            return false;
        }
        self.flags[enemy_team.index()] = WsgFlagStateLikeCpp::WaitRespawn {
            respawn_timer_ms: BG_WS_FLAG_RESPAWN_TIME_MS_LIKE_CPP,
        };
        let _ = bg.record_objective_and_score(
            carrier_guid,
            carrier_team,
            PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP,
            1,
            1,
            unix_now(),
        );
        true
    }

    /// Advance WSG drop auto-return (10s) and respawn (23s) timers by `diff_ms`.
    pub fn tick_like_cpp(&mut self, diff_ms: u32) {
        for flag in &mut self.flags {
            match flag {
                WsgFlagStateLikeCpp::OnGround { drop_timer_ms } => {
                    *drop_timer_ms = drop_timer_ms.saturating_sub(diff_ms);
                    if *drop_timer_ms == 0 {
                        *flag = WsgFlagStateLikeCpp::AtBase;
                    }
                }
                WsgFlagStateLikeCpp::WaitRespawn { respawn_timer_ms } => {
                    *respawn_timer_ms = respawn_timer_ms.saturating_sub(diff_ms);
                    if *respawn_timer_ms == 0 {
                        *flag = WsgFlagStateLikeCpp::AtBase;
                    }
                }
                WsgFlagStateLikeCpp::AtBase | WsgFlagStateLikeCpp::OnPlayer(_) => {}
            }
        }
    }
}

/// Arathi Basin node ownership state (`BattlegroundAB.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AbNodeStateLikeCpp {
    #[default]
    Neutral,
    Contested {
        assaulting_team: BgTeamLikeCpp,
        timer_ms: u32,
        previous_owner: Option<BgTeamLikeCpp>,
    },
    Occupied(BgTeamLikeCpp),
}

/// Arathi Basin 5-node capture & resource tick engine (`BattlegroundAB.cpp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbObjectivesStateLikeCpp {
    pub nodes: [AbNodeStateLikeCpp; BG_AB_NODE_COUNT_LIKE_CPP],
    pub tick_accumulator_ms: u32,
}

impl Default for AbObjectivesStateLikeCpp {
    fn default() -> Self {
        Self {
            nodes: [AbNodeStateLikeCpp::Neutral; BG_AB_NODE_COUNT_LIKE_CPP],
            tick_accumulator_ms: 0,
        }
    }
}

impl AbObjectivesStateLikeCpp {
    /// Player clicks an AB node banner (`BattlegroundAB::EventPlayerClickedOnFlag`).
    pub fn interact_node_like_cpp(
        &mut self,
        bg: &mut BgMatchStateLikeCpp,
        node_index: usize,
        player_guid: ObjectGuid,
        player_team: BgTeamLikeCpp,
    ) -> bool {
        let Some(node) = self.nodes.get_mut(node_index) else {
            return false;
        };
        match *node {
            AbNodeStateLikeCpp::Neutral => {
                *node = AbNodeStateLikeCpp::Contested {
                    assaulting_team: player_team,
                    timer_ms: BG_AB_CAPTURE_TIME_MS_LIKE_CPP,
                    previous_owner: None,
                };
                let _ = bg.record_objective_and_score(
                    player_guid,
                    player_team,
                    PVP_STAT_AB_BASES_ASSAULTED_LIKE_CPP,
                    1,
                    0,
                    unix_now(),
                );
                true
            }
            AbNodeStateLikeCpp::Occupied(owner) if owner != player_team => {
                *node = AbNodeStateLikeCpp::Contested {
                    assaulting_team: player_team,
                    timer_ms: BG_AB_CAPTURE_TIME_MS_LIKE_CPP,
                    previous_owner: Some(owner),
                };
                let _ = bg.record_objective_and_score(
                    player_guid,
                    player_team,
                    PVP_STAT_AB_BASES_ASSAULTED_LIKE_CPP,
                    1,
                    0,
                    unix_now(),
                );
                true
            }
            AbNodeStateLikeCpp::Contested {
                assaulting_team,
                previous_owner,
                ..
            } if assaulting_team != player_team => {
                if previous_owner == Some(player_team) {
                    // Defending team reclaims its own contested base immediately!
                    *node = AbNodeStateLikeCpp::Occupied(player_team);
                    let _ = bg.record_objective_and_score(
                        player_guid,
                        player_team,
                        PVP_STAT_AB_BASES_DEFENDED_LIKE_CPP,
                        1,
                        0,
                        unix_now(),
                    );
                } else {
                    // Neutral node contested by enemy -> now contested by player_team.
                    *node = AbNodeStateLikeCpp::Contested {
                        assaulting_team: player_team,
                        timer_ms: BG_AB_CAPTURE_TIME_MS_LIKE_CPP,
                        previous_owner: None,
                    };
                    let _ = bg.record_objective_and_score(
                        player_guid,
                        player_team,
                        PVP_STAT_AB_BASES_ASSAULTED_LIKE_CPP,
                        1,
                        0,
                        unix_now(),
                    );
                }
                true
            }
            _ => false,
        }
    }

    #[must_use]
    pub fn occupied_count_like_cpp(&self, team: BgTeamLikeCpp) -> usize {
        self.nodes
            .iter()
            .filter(|&&n| n == AbNodeStateLikeCpp::Occupied(team))
            .count()
    }

    /// Advance node capture timers (60s) and 2s resource ticks (`[0, 2, 3, 4, 7, 60]`).
    pub fn tick_like_cpp(&mut self, bg: &mut BgMatchStateLikeCpp, diff_ms: u32) {
        for node in &mut self.nodes {
            if let AbNodeStateLikeCpp::Contested {
                assaulting_team,
                timer_ms,
                ..
            } = node
            {
                *timer_ms = timer_ms.saturating_sub(diff_ms);
                if *timer_ms == 0 {
                    *node = AbNodeStateLikeCpp::Occupied(*assaulting_team);
                }
            }
        }
        self.tick_accumulator_ms = self.tick_accumulator_ms.saturating_add(diff_ms);
        while self.tick_accumulator_ms >= BG_AB_TICK_INTERVAL_MS_LIKE_CPP {
            self.tick_accumulator_ms -= BG_AB_TICK_INTERVAL_MS_LIKE_CPP;
            for team in [BgTeamLikeCpp::Horde, BgTeamLikeCpp::Alliance] {
                let held = self.occupied_count_like_cpp(team).min(5);
                let pts = BG_AB_TICK_POINTS_LIKE_CPP[held];
                if pts > 0 {
                    let _ = bg.add_team_score_like_cpp(team, pts, unix_now());
                }
            }
        }
    }
}

/// Eye of the Storm center flag state (`BattlegroundEY.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EyFlagStateLikeCpp {
    #[default]
    AtCenter,
    OnPlayer {
        carrier: ObjectGuid,
        team: BgTeamLikeCpp,
    },
    OnGround {
        drop_timer_ms: u32,
    },
    WaitRespawn {
        respawn_timer_ms: u32,
    },
}

/// Eye of the Storm 4-tower + neutral center flag engine (`BattlegroundEY.cpp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EyObjectivesStateLikeCpp {
    pub towers: [Option<BgTeamLikeCpp>; BG_EY_TOWER_COUNT_LIKE_CPP],
    pub flag: EyFlagStateLikeCpp,
    pub tick_accumulator_ms: u32,
}

impl Default for EyObjectivesStateLikeCpp {
    fn default() -> Self {
        Self {
            towers: [None; BG_EY_TOWER_COUNT_LIKE_CPP],
            flag: EyFlagStateLikeCpp::AtCenter,
            tick_accumulator_ms: 0,
        }
    }
}

impl EyObjectivesStateLikeCpp {
    pub fn set_tower_owner_like_cpp(&mut self, tower_index: usize, owner: Option<BgTeamLikeCpp>) {
        if let Some(slot) = self.towers.get_mut(tower_index) {
            *slot = owner;
        }
    }

    #[must_use]
    pub fn controlled_towers_like_cpp(&self, team: BgTeamLikeCpp) -> usize {
        self.towers.iter().filter(|&&t| t == Some(team)).count()
    }

    pub fn pickup_flag_like_cpp(&mut self, carrier: ObjectGuid, team: BgTeamLikeCpp) -> bool {
        if matches!(
            self.flag,
            EyFlagStateLikeCpp::AtCenter | EyFlagStateLikeCpp::OnGround { .. }
        ) {
            self.flag = EyFlagStateLikeCpp::OnPlayer { carrier, team };
            return true;
        }
        false
    }

    pub fn drop_flag_like_cpp(&mut self, carrier: ObjectGuid) -> bool {
        if matches!(self.flag, EyFlagStateLikeCpp::OnPlayer { carrier: c, .. } if c == carrier) {
            self.flag = EyFlagStateLikeCpp::OnGround {
                drop_timer_ms: BG_WS_FLAG_DROP_TIME_MS_LIKE_CPP,
            };
            return true;
        }
        false
    }

    /// Capture neutral center flag at a friendly controlled tower (`[75, 85, 100, 500]` points).
    pub fn try_capture_flag_at_tower_like_cpp(
        &mut self,
        bg: &mut BgMatchStateLikeCpp,
        tower_index: usize,
        carrier: ObjectGuid,
    ) -> Option<u32> {
        let EyFlagStateLikeCpp::OnPlayer {
            carrier: held_by,
            team,
        } = self.flag
        else {
            return None;
        };
        if held_by != carrier || self.towers.get(tower_index).copied().flatten() != Some(team) {
            return None;
        }
        let towers_held = self.controlled_towers_like_cpp(team);
        if towers_held == 0 {
            return None;
        }
        let points = BG_EY_FLAG_CAPTURE_POINTS_LIKE_CPP[(towers_held - 1).min(3)];
        self.flag = EyFlagStateLikeCpp::WaitRespawn {
            respawn_timer_ms: BG_EY_FLAG_RESPAWN_TIME_MS_LIKE_CPP,
        };
        let _ = bg.record_objective_and_score(
            carrier,
            team,
            PVP_STAT_EY_FLAG_CAPTURES_LIKE_CPP,
            1,
            points,
            unix_now(),
        );
        Some(points)
    }

    /// Advance EotS flag timers and 2s tower resource ticks (`[1, 2, 5, 10]`).
    pub fn tick_like_cpp(&mut self, bg: &mut BgMatchStateLikeCpp, diff_ms: u32) {
        match &mut self.flag {
            EyFlagStateLikeCpp::OnGround { drop_timer_ms } => {
                *drop_timer_ms = drop_timer_ms.saturating_sub(diff_ms);
                if *drop_timer_ms == 0 {
                    self.flag = EyFlagStateLikeCpp::AtCenter;
                }
            }
            EyFlagStateLikeCpp::WaitRespawn { respawn_timer_ms } => {
                *respawn_timer_ms = respawn_timer_ms.saturating_sub(diff_ms);
                if *respawn_timer_ms == 0 {
                    self.flag = EyFlagStateLikeCpp::AtCenter;
                }
            }
            EyFlagStateLikeCpp::AtCenter | EyFlagStateLikeCpp::OnPlayer { .. } => {}
        }
        self.tick_accumulator_ms = self.tick_accumulator_ms.saturating_add(diff_ms);
        while self.tick_accumulator_ms >= BG_EY_TICK_INTERVAL_MS_LIKE_CPP {
            self.tick_accumulator_ms -= BG_EY_TICK_INTERVAL_MS_LIKE_CPP;
            for team in [BgTeamLikeCpp::Horde, BgTeamLikeCpp::Alliance] {
                let held = self.controlled_towers_like_cpp(team);
                if held > 0 {
                    let pts = BG_EY_TICK_POINTS_LIKE_CPP[(held - 1).min(3)];
                    let _ = bg.add_team_score_like_cpp(team, pts, unix_now());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bg_match_tracker::{
        BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
        BG_MAP_WARSONG_GULCH_LIKE_CPP, BgMatchStatusLikeCpp,
    };

    #[test]
    fn wsg_pickup_drop_return_capture_and_respawn_match_cpp() {
        let mut bg = BgMatchStateLikeCpp::new(BG_MAP_WARSONG_GULCH_LIKE_CPP, 1, 100);
        bg.status = BgMatchStatusLikeCpp::InProgress;
        let mut wsg = WsgObjectivesStateLikeCpp::default();
        let alliance = ObjectGuid::create_player(1, 10);
        let horde = ObjectGuid::create_player(1, 20);

        // Alliance picks up Horde flag -> Warsong Flag spell 23333.
        let spell = wsg
            .interact_flag_like_cpp(
                &mut bg,
                alliance,
                BgTeamLikeCpp::Alliance,
                BgTeamLikeCpp::Horde,
            )
            .unwrap();
        assert_eq!(spell, Some(BG_WS_SPELL_WARSONG_FLAG_LIKE_CPP));

        // Horde picks up Alliance flag -> Alliance cannot capture while own flag is away!
        wsg.interact_flag_like_cpp(
            &mut bg,
            horde,
            BgTeamLikeCpp::Horde,
            BgTeamLikeCpp::Alliance,
        )
        .unwrap();
        assert!(!wsg.try_capture_flag_like_cpp(&mut bg, alliance, BgTeamLikeCpp::Alliance));

        // Horde drops Alliance flag, Alliance returns it -> FLAG_RETURNS = 1, flag back AtBase.
        assert_eq!(
            wsg.drop_flag_carried_by_like_cpp(horde),
            Some(BgTeamLikeCpp::Alliance)
        );
        wsg.interact_flag_like_cpp(
            &mut bg,
            alliance,
            BgTeamLikeCpp::Alliance,
            BgTeamLikeCpp::Alliance,
        )
        .unwrap();
        assert_eq!(
            wsg.flags[BgTeamLikeCpp::Alliance.index()],
            WsgFlagStateLikeCpp::AtBase
        );

        // Now Alliance captures Horde flag -> score 1, FLAG_CAPTURES = 1, 23s respawn.
        assert!(wsg.try_capture_flag_like_cpp(&mut bg, alliance, BgTeamLikeCpp::Alliance));
        assert_eq!(bg.team_scores[BgTeamLikeCpp::Alliance.index()], 1);
        assert_eq!(
            bg.players[&alliance].bg_specific_stats[&PVP_STAT_WSG_FLAG_CAPTURES_LIKE_CPP],
            1
        );
        assert_eq!(
            bg.players[&alliance].bg_specific_stats[&PVP_STAT_WSG_FLAG_RETURNS_LIKE_CPP],
            1
        );
        wsg.tick_like_cpp(BG_WS_FLAG_RESPAWN_TIME_MS_LIKE_CPP);
        assert_eq!(
            wsg.flags[BgTeamLikeCpp::Horde.index()],
            WsgFlagStateLikeCpp::AtBase
        );
    }

    #[test]
    fn ab_assault_defend_capture_and_2s_ticks_match_cpp() {
        let mut bg = BgMatchStateLikeCpp::new(BG_MAP_ARATHI_BASIN_LIKE_CPP, 2, 100);
        bg.status = BgMatchStatusLikeCpp::InProgress;
        let mut ab = AbObjectivesStateLikeCpp::default();
        let horde = ObjectGuid::create_player(1, 30);
        let ally = ObjectGuid::create_player(1, 31);

        // Horde assaults node 0 (Stables), waits 60s -> Occupied(Horde).
        assert!(ab.interact_node_like_cpp(&mut bg, 0, horde, BgTeamLikeCpp::Horde));
        ab.tick_like_cpp(&mut bg, BG_AB_CAPTURE_TIME_MS_LIKE_CPP);
        assert_eq!(
            ab.nodes[0],
            AbNodeStateLikeCpp::Occupied(BgTeamLikeCpp::Horde)
        );

        // Alliance assaults node 0, then Horde defends -> immediately back to Occupied(Horde) + DEFENDED stat.
        assert!(ab.interact_node_like_cpp(&mut bg, 0, ally, BgTeamLikeCpp::Alliance));
        assert!(ab.interact_node_like_cpp(&mut bg, 0, horde, BgTeamLikeCpp::Horde));
        assert_eq!(
            ab.nodes[0],
            AbNodeStateLikeCpp::Occupied(BgTeamLikeCpp::Horde)
        );
        assert_eq!(
            bg.players[&horde].bg_specific_stats[&PVP_STAT_AB_BASES_DEFENDED_LIKE_CPP],
            1
        );

        // Give Horde all 5 bases -> 2s tick adds 60 points.
        let before = bg.team_scores[BgTeamLikeCpp::Horde.index()];
        ab.nodes = [AbNodeStateLikeCpp::Occupied(BgTeamLikeCpp::Horde); BG_AB_NODE_COUNT_LIKE_CPP];
        ab.tick_like_cpp(&mut bg, BG_AB_TICK_INTERVAL_MS_LIKE_CPP);
        assert_eq!(bg.team_scores[BgTeamLikeCpp::Horde.index()], before + 60);
    }

    #[test]
    fn eots_towers_and_center_flag_capture_scaling_match_cpp() {
        let mut bg = BgMatchStateLikeCpp::new(BG_MAP_EYE_OF_THE_STORM_LIKE_CPP, 3, 100);
        bg.status = BgMatchStatusLikeCpp::InProgress;
        let mut ey = EyObjectivesStateLikeCpp::default();
        let ally = ObjectGuid::create_player(1, 40);

        // Alliance controls 3 towers -> 2s tick adds 5 points, flag capture adds 100 points.
        ey.set_tower_owner_like_cpp(0, Some(BgTeamLikeCpp::Alliance));
        ey.set_tower_owner_like_cpp(1, Some(BgTeamLikeCpp::Alliance));
        ey.set_tower_owner_like_cpp(2, Some(BgTeamLikeCpp::Alliance));
        ey.tick_like_cpp(&mut bg, BG_EY_TICK_INTERVAL_MS_LIKE_CPP);
        assert_eq!(bg.team_scores[BgTeamLikeCpp::Alliance.index()], 5);

        assert!(ey.pickup_flag_like_cpp(ally, BgTeamLikeCpp::Alliance));
        assert_eq!(
            ey.try_capture_flag_at_tower_like_cpp(&mut bg, 0, ally),
            Some(100)
        );
        assert_eq!(bg.team_scores[BgTeamLikeCpp::Alliance.index()], 105);
        assert_eq!(
            bg.players[&ally].bg_specific_stats[&PVP_STAT_EY_FLAG_CAPTURES_LIKE_CPP],
            1
        );
    }
}
