// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.36 WotLK 3.4.3 Wintergrasp OutdoorPvP / Battlefield core
//! engine (`BattlefieldWG.h`, `BattlefieldWG.cpp`, L16 / #48).

use std::collections::{HashMap, HashSet};

use wow_core::ObjectGuid;

use crate::bg_match_tracker::BgTeamLikeCpp;

/// C++ `BATTLEFIELD_WG_MAPID` (`BattlefieldWG.h:92`, Northrend).
pub const WG_MAP_ID_LIKE_CPP: u16 = 571;
/// C++ Wintergrasp Zone ID (`4197`).
pub const WG_ZONE_ID_LIKE_CPP: u32 = 4197;
/// C++ `CONFIG_WINTERGRASP_BATTLETIME` default (`30 minutes`).
pub const WG_DEFAULT_BATTLE_TIME_MS_LIKE_CPP: u32 = 30 * 60 * 1_000;
/// C++ `CONFIG_WINTERGRASP_NOBATTLETIME` default (`150 minutes`).
pub const WG_DEFAULT_NO_WAR_TIME_MS_LIKE_CPP: u32 = 150 * 60 * 1_000;
/// C++ `BattlefieldWG::UpdatedDestroyedTowerCount` (`BattlefieldWG.cpp:1178-1180`):
/// destroying all 3 southern attacker towers subtracts 10 minutes (`600_000 ms`).
pub const WG_ALL_SOUTH_TOWERS_TIME_REDUCTION_MS_LIKE_CPP: u32 = 10 * 60 * 1_000;
/// C++ `WG_MAX_WORKSHOP` (`BattlefieldWG.cpp:73`).
pub const WG_WORKSHOP_COUNT_LIKE_CPP: usize = 6;
/// C++ vehicles granted per owned workshop (`4`).
pub const WG_VEHICLES_PER_WORKSHOP_LIKE_CPP: u32 = 4;
/// C++ `SPELL_TENACITY` (`BattlefieldWG.h:42`), capped at 20 stacks.
pub const WG_SPELL_TENACITY_LIKE_CPP: u32 = 58_549;
pub const WG_SPELL_TENACITY_VEHICLE_LIKE_CPP: u32 = 59_911;
/// C++ `SPELL_ESSENCE_OF_WINTERGRASP` (`BattlefieldWG.h:69`).
pub const WG_SPELL_ESSENCE_OF_WINTERGRASP_LIKE_CPP: u32 = 58_045;
pub const WG_SPELL_CORPORAL_LIKE_CPP: u32 = 33_280;
pub const WG_SPELL_FIRST_LIEUTENANT_LIKE_CPP: u32 = 55_629;
pub const WG_TENACITY_MAX_STACKS_LIKE_CPP: u32 = 20;

/// C++ `WintergraspWorkshopIds` (`BattlefieldWG.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum WgWorkshopLikeCpp {
    KeepWest = 0,
    KeepEast = 1,
    SunkenRingNe = 2,
    BrokenTempleNw = 3,
    EastsparkSe = 4,
    WestsparkSw = 5,
}

/// C++ `WintergraspTower` (`BattlefieldWG.h`): 4 Keep towers + 3 Southern attacker towers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub enum WgTowerLikeCpp {
    KeepNw = 0,
    KeepNe = 1,
    KeepSw = 2,
    KeepSe = 3,
    SouthWest = 4,
    SouthCenter = 5,
    SouthEast = 6,
}

impl WgTowerLikeCpp {
    #[must_use]
    pub const fn is_southern_attacker_tower(self) -> bool {
        matches!(self, Self::SouthWest | Self::SouthCenter | Self::SouthEast)
    }
}

/// C++ Wintergrasp player rank (`BattlefieldWG.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[repr(u8)]
pub enum WgPlayerRankLikeCpp {
    #[default]
    Recruit = 0,
    Corporal = 1,
    FirstLieutenant = 2,
}

/// Outcome of a Wintergrasp battle conclusion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgBattleOutcomeLikeCpp {
    pub winner: BgTeamLikeCpp,
    pub captured_by_relic: bool,
    pub broken_south_towers: u8,
    pub broken_keep_towers: u8,
}

/// Canonical Wintergrasp OutdoorPvP Battlefield state (`BattlefieldWG`, `BattlefieldWG.h/.cpp`).
#[derive(Debug, Clone)]
pub struct WintergraspStateLikeCpp {
    pub defender: BgTeamLikeCpp,
    pub war_time: bool,
    pub timer_ms: u32,
    pub battle_duration_ms: u32,
    pub no_war_duration_ms: u32,
    pub workshops: [BgTeamLikeCpp; WG_WORKSHOP_COUNT_LIKE_CPP],
    pub towers_destroyed: [bool; 7],
    pub vault_gate_destroyed: bool,
    pub south_tower_time_penalty_applied: bool,
    pub players_in_war: [HashSet<ObjectGuid>; 2],
    pub player_kills: HashMap<ObjectGuid, u32>,
    pub tenacity_team: Option<BgTeamLikeCpp>,
    pub tenacity_stacks: u32,
}

impl WintergraspStateLikeCpp {
    #[must_use]
    pub fn new(initial_defender: BgTeamLikeCpp) -> Self {
        let mut s = Self {
            defender: initial_defender,
            war_time: false,
            timer_ms: WG_DEFAULT_NO_WAR_TIME_MS_LIKE_CPP,
            battle_duration_ms: WG_DEFAULT_BATTLE_TIME_MS_LIKE_CPP,
            no_war_duration_ms: WG_DEFAULT_NO_WAR_TIME_MS_LIKE_CPP,
            workshops: [initial_defender; WG_WORKSHOP_COUNT_LIKE_CPP],
            towers_destroyed: [false; 7],
            vault_gate_destroyed: false,
            south_tower_time_penalty_applied: false,
            players_in_war: [HashSet::new(), HashSet::new()],
            player_kills: HashMap::new(),
            tenacity_team: None,
            tenacity_stacks: 0,
        };
        s.reset_battle_objectives_like_cpp();
        s
    }

    #[must_use]
    pub const fn attacker(&self) -> BgTeamLikeCpp {
        other_team(self.defender)
    }

    fn reset_battle_objectives_like_cpp(&mut self) {
        let att = self.attacker();
        // C++ BattlefieldWG.cpp:481-485: Keep workshops belong to defender; southern workshops start attacker.
        self.workshops[WgWorkshopLikeCpp::KeepWest as usize] = self.defender;
        self.workshops[WgWorkshopLikeCpp::KeepEast as usize] = self.defender;
        self.workshops[WgWorkshopLikeCpp::SunkenRingNe as usize] = self.defender;
        self.workshops[WgWorkshopLikeCpp::BrokenTempleNw as usize] = self.defender;
        self.workshops[WgWorkshopLikeCpp::EastsparkSe as usize] = att;
        self.workshops[WgWorkshopLikeCpp::WestsparkSw as usize] = att;
        self.towers_destroyed = [false; 7];
        self.vault_gate_destroyed = false;
        self.south_tower_time_penalty_applied = false;
        self.player_kills.clear();
    }

    /// Start Wintergrasp battle immediately (`BattlefieldWG::OnBattleStart`).
    pub fn start_battle_like_cpp(&mut self) {
        self.war_time = true;
        self.timer_ms = self.battle_duration_ms;
        self.reset_battle_objectives_like_cpp();
        self.recompute_tenacity_like_cpp();
    }

    /// Max siege vehicles allowed for `team` (`4 * owned_workshops`, `BattlefieldWG.cpp`).
    #[must_use]
    pub fn max_vehicles_for_team_like_cpp(&self, team: BgTeamLikeCpp) -> u32 {
        let owned = self
            .workshops
            .iter()
            .filter(|&&owner| owner == team)
            .count() as u32;
        owned * WG_VEHICLES_PER_WORKSHOP_LIKE_CPP
    }

    /// Capture a field workshop (`SunkenRingNe`, `BrokenTempleNw`, `EastsparkSe`, `WestsparkSw`).
    /// Keep workshops (`KeepWest`, `KeepEast`) cannot be captured mid-battle.
    pub fn capture_workshop_like_cpp(
        &mut self,
        workshop: WgWorkshopLikeCpp,
        new_owner: BgTeamLikeCpp,
    ) -> bool {
        if !self.war_time
            || matches!(
                workshop,
                WgWorkshopLikeCpp::KeepWest | WgWorkshopLikeCpp::KeepEast
            )
        {
            return false;
        }
        let slot = &mut self.workshops[workshop as usize];
        if *slot == new_owner {
            return false;
        }
        *slot = new_owner;
        true
    }

    /// Destroy a Wintergrasp tower (`BattlefieldWG::UpdatedDestroyedTowerCount`, lines 1152-1182).
    /// Destroying all 3 southern attacker towers subtracts 10 minutes (`600_000 ms`) from battle time.
    pub fn destroy_tower_like_cpp(&mut self, tower: WgTowerLikeCpp) -> bool {
        if !self.war_time {
            return false;
        }
        let idx = tower as usize;
        if self.towers_destroyed[idx] {
            return false;
        }
        self.towers_destroyed[idx] = true;
        if tower.is_southern_attacker_tower()
            && !self.south_tower_time_penalty_applied
            && self.broken_south_towers() == 3
        {
            self.south_tower_time_penalty_applied = true;
            self.timer_ms = self
                .timer_ms
                .saturating_sub(WG_ALL_SOUTH_TOWERS_TIME_REDUCTION_MS_LIKE_CPP);
        }
        true
    }

    #[must_use]
    pub fn broken_south_towers(&self) -> u8 {
        [
            WgTowerLikeCpp::SouthWest,
            WgTowerLikeCpp::SouthCenter,
            WgTowerLikeCpp::SouthEast,
        ]
        .iter()
        .filter(|&&t| self.towers_destroyed[t as usize])
        .count() as u8
    }

    #[must_use]
    pub fn broken_keep_towers(&self) -> u8 {
        [
            WgTowerLikeCpp::KeepNw,
            WgTowerLikeCpp::KeepNe,
            WgTowerLikeCpp::KeepSw,
            WgTowerLikeCpp::KeepSe,
        ]
        .iter()
        .filter(|&&t| self.towers_destroyed[t as usize])
        .count() as u8
    }

    pub fn breach_vault_gate_like_cpp(&mut self) -> bool {
        if !self.war_time || self.vault_gate_destroyed {
            return false;
        }
        self.vault_gate_destroyed = true;
        true
    }

    /// Attacker interacts with the Titan Relic inside the Keep Vault (`BattlefieldWG::ProcessEvent`).
    pub fn activate_titan_relic_like_cpp(
        &mut self,
        actor_team: BgTeamLikeCpp,
    ) -> Result<WgBattleOutcomeLikeCpp, &'static str> {
        if !self.war_time {
            return Err("battle not active");
        }
        if actor_team != self.attacker() {
            return Err("only attackers may capture the Titan Relic");
        }
        if !self.vault_gate_destroyed {
            return Err("Wintergrasp Fortress vault gate is still intact");
        }
        let outcome = WgBattleOutcomeLikeCpp {
            winner: actor_team,
            captured_by_relic: true,
            broken_south_towers: self.broken_south_towers(),
            broken_keep_towers: self.broken_keep_towers(),
        };
        self.defender = actor_team;
        self.war_time = false;
        self.timer_ms = self.no_war_duration_ms;
        self.tenacity_team = None;
        self.tenacity_stacks = 0;
        Ok(outcome)
    }

    /// Register/remove player participation in the war zone and refresh Tenacity stacks.
    pub fn set_player_in_war_like_cpp(
        &mut self,
        guid: ObjectGuid,
        team: BgTeamLikeCpp,
        in_war: bool,
    ) {
        if in_war {
            self.players_in_war[team.index()].insert(guid);
        } else {
            self.players_in_war[team.index()].remove(&guid);
        }
        self.recompute_tenacity_like_cpp();
    }

    /// Record a PvP kill and return the player's updated Wintergrasp rank
    /// (`5` kills -> Corporal, `15` kills -> First Lieutenant).
    pub fn record_player_kill_like_cpp(&mut self, killer: ObjectGuid) -> WgPlayerRankLikeCpp {
        let kills = self.player_kills.entry(killer).or_insert(0);
        *kills = kills.saturating_add(1);
        if *kills >= 15 {
            WgPlayerRankLikeCpp::FirstLieutenant
        } else if *kills >= 5 {
            WgPlayerRankLikeCpp::Corporal
        } else {
            WgPlayerRankLikeCpp::Recruit
        }
    }

    /// Exact C++ `BattlefieldWG::UpdateTenacity` (`BattlefieldWG.cpp:1250-1263`).
    pub fn recompute_tenacity_like_cpp(&mut self) -> (Option<BgTeamLikeCpp>, u32) {
        let alliance = self.players_in_war[BgTeamLikeCpp::Alliance.index()].len() as u32;
        let horde = self.players_in_war[BgTeamLikeCpp::Horde.index()].len() as u32;
        let (team, stacks) = compute_wintergrasp_tenacity_like_cpp(alliance, horde);
        self.tenacity_team = team;
        self.tenacity_stacks = stacks;
        (team, stacks)
    }

    /// Advance Wintergrasp war / cooldown timer (`BattlefieldWG::Update`).
    /// Returns `Some(outcome)` when a battle ends by timeout (defender holds).
    pub fn tick_like_cpp(&mut self, diff_ms: u32) -> Option<WgBattleOutcomeLikeCpp> {
        if diff_ms >= self.timer_ms {
            if self.war_time {
                let outcome = WgBattleOutcomeLikeCpp {
                    winner: self.defender,
                    captured_by_relic: false,
                    broken_south_towers: self.broken_south_towers(),
                    broken_keep_towers: self.broken_keep_towers(),
                };
                self.war_time = false;
                self.timer_ms = self.no_war_duration_ms;
                self.tenacity_team = None;
                self.tenacity_stacks = 0;
                return Some(outcome);
            }
            self.start_battle_like_cpp();
            None
        } else {
            self.timer_ms -= diff_ms;
            None
        }
    }
}

/// Pure C++ `BattlefieldWG::UpdateTenacity` stack formula (`BattlefieldWG.cpp:1256-1262`),
/// capped at `20` stacks (`WG_TENACITY_MAX_STACKS_LIKE_CPP`).
#[must_use]
pub fn compute_wintergrasp_tenacity_like_cpp(
    alliance_players: u32,
    horde_players: u32,
) -> (Option<BgTeamLikeCpp>, u32) {
    if alliance_players == 0 || horde_players == 0 || alliance_players == horde_players {
        return (None, 0);
    }
    if alliance_players < horde_players {
        let stacks = ((horde_players / alliance_players).saturating_sub(1) * 4)
            .min(WG_TENACITY_MAX_STACKS_LIKE_CPP);
        ((stacks > 0).then_some(BgTeamLikeCpp::Alliance), stacks)
    } else {
        let stacks = ((alliance_players / horde_players).saturating_sub(1) * 4)
            .min(WG_TENACITY_MAX_STACKS_LIKE_CPP);
        ((stacks > 0).then_some(BgTeamLikeCpp::Horde), stacks)
    }
}

#[inline]
const fn other_team(team: BgTeamLikeCpp) -> BgTeamLikeCpp {
    match team {
        BgTeamLikeCpp::Alliance => BgTeamLikeCpp::Horde,
        BgTeamLikeCpp::Horde => BgTeamLikeCpp::Alliance,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wintergrasp_tenacity_workshops_south_towers_and_relic_capture_match_cpp() {
        // Tenacity formula: 10 Alliance vs 30 Horde -> ((30/10)-1)*4 = 8 stacks on Alliance.
        assert_eq!(
            compute_wintergrasp_tenacity_like_cpp(10, 30),
            (Some(BgTeamLikeCpp::Alliance), 8)
        );
        // Capped at 20 stacks even at 1 vs 100.
        assert_eq!(
            compute_wintergrasp_tenacity_like_cpp(100, 1),
            (Some(BgTeamLikeCpp::Horde), WG_TENACITY_MAX_STACKS_LIKE_CPP)
        );

        let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
        assert!(!wg.war_time);
        // Cooldown expires -> battle starts with 30m timer; Alliance has 4 workshops (16 veh), Horde has 2 (8 veh).
        assert_eq!(wg.tick_like_cpp(WG_DEFAULT_NO_WAR_TIME_MS_LIKE_CPP), None);
        assert!(wg.war_time);
        assert_eq!(wg.timer_ms, WG_DEFAULT_BATTLE_TIME_MS_LIKE_CPP);
        assert_eq!(
            wg.max_vehicles_for_team_like_cpp(BgTeamLikeCpp::Alliance),
            16
        );
        assert_eq!(wg.max_vehicles_for_team_like_cpp(BgTeamLikeCpp::Horde), 8);

        // Horde captures Sunken Ring NE workshop -> 12 vs 12 vehicles; Keep workshops remain locked.
        assert!(!wg.capture_workshop_like_cpp(WgWorkshopLikeCpp::KeepWest, BgTeamLikeCpp::Horde));
        assert!(
            wg.capture_workshop_like_cpp(WgWorkshopLikeCpp::SunkenRingNe, BgTeamLikeCpp::Horde)
        );
        assert_eq!(
            wg.max_vehicles_for_team_like_cpp(BgTeamLikeCpp::Alliance),
            12
        );
        assert_eq!(wg.max_vehicles_for_team_like_cpp(BgTeamLikeCpp::Horde), 12);

        // Destroying all 3 southern towers subtracts 10 minutes (600_000 ms) from battle timer.
        assert!(wg.destroy_tower_like_cpp(WgTowerLikeCpp::SouthWest));
        assert!(wg.destroy_tower_like_cpp(WgTowerLikeCpp::SouthCenter));
        assert_eq!(wg.timer_ms, WG_DEFAULT_BATTLE_TIME_MS_LIKE_CPP);
        assert!(wg.destroy_tower_like_cpp(WgTowerLikeCpp::SouthEast));
        assert_eq!(
            wg.timer_ms,
            WG_DEFAULT_BATTLE_TIME_MS_LIKE_CPP - WG_ALL_SOUTH_TOWERS_TIME_REDUCTION_MS_LIKE_CPP
        );

        // Titan Relic blocked until Vault Gate is breached; then Horde captures & becomes defender.
        assert!(
            wg.activate_titan_relic_like_cpp(BgTeamLikeCpp::Horde)
                .is_err()
        );
        assert!(wg.breach_vault_gate_like_cpp());
        let outcome = wg
            .activate_titan_relic_like_cpp(BgTeamLikeCpp::Horde)
            .expect("Horde relic win");
        assert_eq!(outcome.winner, BgTeamLikeCpp::Horde);
        assert!(outcome.captured_by_relic);
        assert_eq!(outcome.broken_south_towers, 3);
        assert_eq!(wg.defender, BgTeamLikeCpp::Horde);
        assert!(!wg.war_time);
    }
}
