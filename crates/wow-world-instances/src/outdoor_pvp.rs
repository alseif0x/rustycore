// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.46 Classic & TBC 3.4.3 `OutdoorPvP` zone controllers
//! (`src/server/scripts/OutdoorPvP/OutdoorPvP{HP,ZM,TF,NA,SI}.{h,cpp}`, L16 / #48):
//! - Hellfire Peninsula (`OutdoorPvPHP`): Overlook, Stadium, Broken Hill -> `32071`/`32049`
//! - Zangarmarsh (`OutdoorPvPZM`): East/West Beacons + Twin Spire Graveyard -> `33779`
//! - Terokkar Forest (`OutdoorPvPTF`): 5 Spirit Towers + 6h lock -> `33377`
//! - Nagrand / Halaa (`OutdoorPvPNA`): 15 Guards + Wyvern Roosts + 1h window -> `33795`
//! - Silithus (`OutdoorPvPSI`): 200 Silithyst turn-ins (`4162`/`4168`) -> `30754`

use crate::bg_match_tracker::BgTeamLikeCpp;

// ── Hellfire Peninsula (`OutdoorPvPHP.h/.cpp`) ───────────────────────────────

pub const OPVP_HP_BUFF_ZONES_LIKE_CPP: &[u32] = &[3483, 3563, 3562, 3713, 3714, 3836];
pub const OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP: u32 = 32_071;
pub const OPVP_HP_SPELL_HORDE_BUFF_LIKE_CPP: u32 = 32_049;
pub const OPVP_HP_SPELL_ALLIANCE_KILL_REWARD_LIKE_CPP: u32 = 32_155;
pub const OPVP_HP_SPELL_HORDE_KILL_REWARD_LIKE_CPP: u32 = 32_158;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HpTowerLikeCpp {
    BrokenHill = 0,
    Overlook = 1,
    Stadium = 2,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutdoorPvpHellfireStateLikeCpp {
    pub towers: [Option<BgTeamLikeCpp>; 3],
    pub controller: Option<BgTeamLikeCpp>,
}

impl OutdoorPvpHellfireStateLikeCpp {
    /// Set tower controller; returns newly gained zone-wide buff `(team, spell_id)` when all 3 match.
    pub fn set_tower_owner_like_cpp(
        &mut self,
        tower: HpTowerLikeCpp,
        owner: Option<BgTeamLikeCpp>,
    ) -> Option<(BgTeamLikeCpp, u32)> {
        self.towers[tower as usize] = owner;
        let prev = self.controller;
        let alliance = self
            .towers
            .iter()
            .filter(|t| **t == Some(BgTeamLikeCpp::Alliance))
            .count();
        let horde = self
            .towers
            .iter()
            .filter(|t| **t == Some(BgTeamLikeCpp::Horde))
            .count();
        self.controller = if alliance == 3 {
            Some(BgTeamLikeCpp::Alliance)
        } else if horde == 3 {
            Some(BgTeamLikeCpp::Horde)
        } else {
            None
        };
        if self.controller != prev {
            self.controller
                .map(|team| (team, Self::buff_spell_for_team(team)))
        } else {
            None
        }
    }

    #[must_use]
    pub const fn buff_spell_for_team(team: BgTeamLikeCpp) -> u32 {
        match team {
            BgTeamLikeCpp::Alliance => OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP,
            BgTeamLikeCpp::Horde => OPVP_HP_SPELL_HORDE_BUFF_LIKE_CPP,
        }
    }

    #[must_use]
    pub fn kill_reward_spell_like_cpp(killer_team: BgTeamLikeCpp) -> u32 {
        match killer_team {
            BgTeamLikeCpp::Alliance => OPVP_HP_SPELL_ALLIANCE_KILL_REWARD_LIKE_CPP,
            BgTeamLikeCpp::Horde => OPVP_HP_SPELL_HORDE_KILL_REWARD_LIKE_CPP,
        }
    }
}

// ── Zangarmarsh (`OutdoorPvPZM.h/.cpp`) ──────────────────────────────────────

pub const OPVP_ZM_BUFF_ZONES_LIKE_CPP: &[u32] = &[3521, 3607, 3717, 3715, 3716];
pub const OPVP_ZM_SPELL_CAPTURE_BUFF_LIKE_CPP: u32 = 33_779;
pub const OPVP_ZM_SPELL_BATTLE_STANDARD_ALLIANCE_LIKE_CPP: u32 = 32_430;
pub const OPVP_ZM_SPELL_BATTLE_STANDARD_HORDE_LIKE_CPP: u32 = 32_431;
pub const OPVP_ZM_NPC_ALLIANCE_FIELD_SCOUT_LIKE_CPP: u32 = 18_581;
pub const OPVP_ZM_NPC_HORDE_FIELD_SCOUT_LIKE_CPP: u32 = 18_564;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZmBeaconLikeCpp {
    East = 0,
    West = 1,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutdoorPvpZangarmarshStateLikeCpp {
    pub beacons: [Option<BgTeamLikeCpp>; 2],
    pub graveyard_controller: Option<BgTeamLikeCpp>,
}

impl OutdoorPvpZangarmarshStateLikeCpp {
    pub fn set_beacon_owner_like_cpp(
        &mut self,
        beacon: ZmBeaconLikeCpp,
        owner: Option<BgTeamLikeCpp>,
    ) {
        self.beacons[beacon as usize] = owner;
    }

    /// True when `team` controls both East & West Beacons and is eligible to claim a Field Scout Battle Standard.
    #[must_use]
    pub fn can_issue_battle_standard_like_cpp(&self, team: BgTeamLikeCpp) -> bool {
        self.beacons[0] == Some(team) && self.beacons[1] == Some(team)
    }

    #[must_use]
    pub const fn battle_standard_spell_like_cpp(team: BgTeamLikeCpp) -> u32 {
        match team {
            BgTeamLikeCpp::Alliance => OPVP_ZM_SPELL_BATTLE_STANDARD_ALLIANCE_LIKE_CPP,
            BgTeamLikeCpp::Horde => OPVP_ZM_SPELL_BATTLE_STANDARD_HORDE_LIKE_CPP,
        }
    }

    /// Attempt to capture Twin Spire Graveyard with a Field Scout Battle Standard.
    pub fn capture_graveyard_with_standard_like_cpp(&mut self, team: BgTeamLikeCpp) -> bool {
        if !self.can_issue_battle_standard_like_cpp(team) || self.graveyard_controller == Some(team)
        {
            return false;
        }
        self.graveyard_controller = Some(team);
        true
    }
}

// ── Terokkar Forest (`OutdoorPvPTF.h/.cpp`) ──────────────────────────────────

pub const OPVP_TF_BUFF_ZONES_LIKE_CPP: &[u32] = &[3519, 3791, 3789, 3792, 3790];
pub const OPVP_TF_SPELL_BLESSING_OF_AUCHINDOUN_LIKE_CPP: u32 = 33_377;
pub const OPVP_TF_LOCK_TIME_MS_LIKE_CPP: u32 = 6 * 3600 * 1000;
pub const OPVP_TF_TOWER_COUNT_LIKE_CPP: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TfTowerLikeCpp {
    NorthWest = 0,
    North = 1,
    NorthEast = 2,
    SouthEast = 3,
    South = 4,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutdoorPvpTerokkarStateLikeCpp {
    pub towers: [Option<BgTeamLikeCpp>; OPVP_TF_TOWER_COUNT_LIKE_CPP],
    pub locked_controller: Option<BgTeamLikeCpp>,
    pub lock_remaining_ms: u32,
}

impl OutdoorPvpTerokkarStateLikeCpp {
    /// Capture one of the 5 Spirit Towers. Ignored while the Bone Wastes are locked.
    /// Returns `Some(team)` when the 5th tower triggers the 6-hour lock + Blessing of Auchindoun.
    pub fn set_tower_owner_like_cpp(
        &mut self,
        tower: TfTowerLikeCpp,
        owner: Option<BgTeamLikeCpp>,
    ) -> Option<BgTeamLikeCpp> {
        if self.locked_controller.is_some() {
            return None;
        }
        self.towers[tower as usize] = owner;
        if let Some(team) = owner
            && self.towers.iter().all(|t| *t == Some(team))
        {
            self.locked_controller = Some(team);
            self.lock_remaining_ms = OPVP_TF_LOCK_TIME_MS_LIKE_CPP;
            return Some(team);
        }
        None
    }

    /// Advance Terokkar lock countdown; returns `true` when the 6-hour lock expires and towers reset neutral.
    pub fn tick_like_cpp(&mut self, diff_ms: u32) -> bool {
        if self.locked_controller.is_none() {
            return false;
        }
        if diff_ms >= self.lock_remaining_ms {
            self.locked_controller = None;
            self.lock_remaining_ms = 0;
            self.towers = [None; OPVP_TF_TOWER_COUNT_LIKE_CPP];
            true
        } else {
            self.lock_remaining_ms -= diff_ms;
            false
        }
    }
}

// ── Nagrand / Halaa (`OutdoorPvPNA.h/.cpp`) ──────────────────────────────────

pub const OPVP_NA_BUFF_ZONE_LIKE_CPP: u32 = 3518;
pub const OPVP_NA_GUARDS_MAX_LIKE_CPP: u8 = 15;
pub const OPVP_NA_CAPTURE_WINDOW_MS_LIKE_CPP: u32 = 3_600_000;
pub const OPVP_NA_SPELL_CAPTURE_BUFF_LIKE_CPP: u32 = 33_795;
pub const OPVP_NA_SPELL_KILL_TOKEN_ALLIANCE_LIKE_CPP: u32 = 33_005;
pub const OPVP_NA_SPELL_KILL_TOKEN_HORDE_LIKE_CPP: u32 = 33_004;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NaWyvernRoostLikeCpp {
    South = 0,
    West = 1,
    North = 2,
    East = 3,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutdoorPvpNagrandStateLikeCpp {
    pub controller: Option<BgTeamLikeCpp>,
    pub guards_alive: u8,
    pub defenseless_respawn_ms: u32,
    pub wyvern_roosts_broken: [bool; 4],
}

impl Default for OutdoorPvpNagrandStateLikeCpp {
    fn default() -> Self {
        Self {
            controller: None,
            guards_alive: 0,
            defenseless_respawn_ms: 0,
            wyvern_roosts_broken: [false; 4],
        }
    }
}

impl OutdoorPvpNagrandStateLikeCpp {
    /// Initialize Halaa held by `initial_owner` with all 15 guards active.
    #[must_use]
    pub const fn controlled_by_like_cpp(initial_owner: BgTeamLikeCpp) -> Self {
        Self {
            controller: Some(initial_owner),
            guards_alive: OPVP_NA_GUARDS_MAX_LIKE_CPP,
            defenseless_respawn_ms: 0,
            wyvern_roosts_broken: [false; 4],
        }
    }

    /// Record a Halaa guard kill; when `guards_alive` reaches 0, Halaa becomes defenseless for 1 hour.
    pub fn record_guard_killed_like_cpp(&mut self) -> bool {
        if self.guards_alive == 0 {
            return false;
        }
        self.guards_alive -= 1;
        if self.guards_alive == 0 {
            self.defenseless_respawn_ms = OPVP_NA_CAPTURE_WINDOW_MS_LIKE_CPP;
            return true;
        }
        false
    }

    /// Capture Halaa once guards are defeated (or if currently neutral); respawns 15 guards and repairs roosts.
    pub fn capture_halaa_like_cpp(&mut self, team: BgTeamLikeCpp) -> bool {
        if self.controller == Some(team) || (self.controller.is_some() && self.guards_alive > 0) {
            return false;
        }
        self.controller = Some(team);
        self.guards_alive = OPVP_NA_GUARDS_MAX_LIKE_CPP;
        self.defenseless_respawn_ms = 0;
        self.wyvern_roosts_broken = [false; 4];
        true
    }

    pub fn set_roost_broken_like_cpp(&mut self, roost: NaWyvernRoostLikeCpp, broken: bool) {
        self.wyvern_roosts_broken[roost as usize] = broken;
    }

    /// Advance defenseless window; if 1 hour passes uncaptured, controlling faction regains all 15 guards.
    pub fn tick_like_cpp(&mut self, diff_ms: u32) -> bool {
        if self.controller.is_none() || self.guards_alive > 0 || self.defenseless_respawn_ms == 0 {
            return false;
        }
        if diff_ms >= self.defenseless_respawn_ms {
            self.guards_alive = OPVP_NA_GUARDS_MAX_LIKE_CPP;
            self.defenseless_respawn_ms = 0;
            true
        } else {
            self.defenseless_respawn_ms -= diff_ms;
            false
        }
    }
}

// ── Silithus (`OutdoorPvPSI.h/.cpp`) ─────────────────────────────────────────

pub const OPVP_SI_BUFF_ZONES_LIKE_CPP: &[u32] = &[1377, 3428, 3429];
pub const OPVP_SI_MAX_RESOURCES_LIKE_CPP: u32 = 200;
pub const OPVP_SI_AREATRIGGER_ALLIANCE_LIKE_CPP: u32 = 4162;
pub const OPVP_SI_AREATRIGGER_HORDE_LIKE_CPP: u32 = 4168;
pub const OPVP_SI_SPELL_SILITHYST_FLAG_LIKE_CPP: u32 = 29_519;
pub const OPVP_SI_SPELL_TRACES_OF_SILITHYST_LIKE_CPP: u32 = 29_534;
pub const OPVP_SI_SPELL_CENARION_FAVOR_LIKE_CPP: u32 = 30_754;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutdoorPvpSilithusStateLikeCpp {
    pub gathered_alliance: u32,
    pub gathered_horde: u32,
    pub last_controller: Option<BgTeamLikeCpp>,
}

impl OutdoorPvpSilithusStateLikeCpp {
    /// Handle Silithyst turn-in at `SI_AREATRIGGER_A` (`4162`) or `SI_AREATRIGGER_H` (`4168`).
    /// Returns `Some(winning_team)` when `200` resources are reached (granting `Cenarion Favor 30754`
    /// and resetting both counters).
    pub fn handle_silithyst_areatrigger_like_cpp(
        &mut self,
        areatrigger_id: u32,
        player_team: BgTeamLikeCpp,
    ) -> Option<BgTeamLikeCpp> {
        let valid_turnin = (areatrigger_id == OPVP_SI_AREATRIGGER_ALLIANCE_LIKE_CPP
            && player_team == BgTeamLikeCpp::Alliance)
            || (areatrigger_id == OPVP_SI_AREATRIGGER_HORDE_LIKE_CPP
                && player_team == BgTeamLikeCpp::Horde);
        if !valid_turnin {
            return None;
        }
        let score = match player_team {
            BgTeamLikeCpp::Alliance => {
                self.gathered_alliance = self.gathered_alliance.saturating_add(1);
                self.gathered_alliance
            }
            BgTeamLikeCpp::Horde => {
                self.gathered_horde = self.gathered_horde.saturating_add(1);
                self.gathered_horde
            }
        };
        if score >= OPVP_SI_MAX_RESOURCES_LIKE_CPP {
            self.last_controller = Some(player_team);
            self.gathered_alliance = 0;
            self.gathered_horde = 0;
            Some(player_team)
        } else {
            None
        }
    }
}

// ── Unified Manager (`OutdoorPvPMgr`) ────────────────────────────────────────

/// Canonical manager holding all 5 Classic/TBC 3.4.3 `OutdoorPvP` zone states.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutdoorPvpManagerLikeCpp {
    pub hellfire: OutdoorPvpHellfireStateLikeCpp,
    pub zangarmarsh: OutdoorPvpZangarmarshStateLikeCpp,
    pub terokkar: OutdoorPvpTerokkarStateLikeCpp,
    pub nagrand: OutdoorPvpNagrandStateLikeCpp,
    pub silithus: OutdoorPvpSilithusStateLikeCpp,
}

impl OutdoorPvpManagerLikeCpp {
    /// Advance all timed OutdoorPvP zones (Terokkar 6h lock, Halaa 1h guard respawn).
    pub fn tick_like_cpp(&mut self, diff_ms: u32) {
        let _ = self.terokkar.tick_like_cpp(diff_ms);
        let _ = self.nagrand.tick_like_cpp(diff_ms);
    }

    /// Resolve the active OutdoorPvP zone-control aura spell ID for a player in `zone_id`
    /// (`HandlePlayerEnterZone` across all 5 zones + linked dungeons/raids).
    #[must_use]
    pub fn zone_buff_for_player_like_cpp(&self, zone_id: u32, team: BgTeamLikeCpp) -> Option<u32> {
        if OPVP_HP_BUFF_ZONES_LIKE_CPP.contains(&zone_id) && self.hellfire.controller == Some(team)
        {
            return Some(OutdoorPvpHellfireStateLikeCpp::buff_spell_for_team(team));
        }
        if OPVP_ZM_BUFF_ZONES_LIKE_CPP.contains(&zone_id)
            && self.zangarmarsh.graveyard_controller == Some(team)
        {
            return Some(OPVP_ZM_SPELL_CAPTURE_BUFF_LIKE_CPP);
        }
        if OPVP_TF_BUFF_ZONES_LIKE_CPP.contains(&zone_id)
            && self.terokkar.locked_controller == Some(team)
        {
            return Some(OPVP_TF_SPELL_BLESSING_OF_AUCHINDOUN_LIKE_CPP);
        }
        if zone_id == OPVP_NA_BUFF_ZONE_LIKE_CPP && self.nagrand.controller == Some(team) {
            return Some(OPVP_NA_SPELL_CAPTURE_BUFF_LIKE_CPP);
        }
        if OPVP_SI_BUFF_ZONES_LIKE_CPP.contains(&zone_id)
            && self.silithus.last_controller == Some(team)
        {
            return Some(OPVP_SI_SPELL_CENARION_FAVOR_LIKE_CPP);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_five_classic_and_tbc_outdoor_pvp_zones_match_cpp_rules() {
        let mut mgr = OutdoorPvpManagerLikeCpp::default();

        // 1. Hellfire Peninsula: 3 towers -> Alliance buff 32071 across zone & Ramparts (3562).
        assert_eq!(
            mgr.hellfire.set_tower_owner_like_cpp(
                HpTowerLikeCpp::BrokenHill,
                Some(BgTeamLikeCpp::Alliance)
            ),
            None
        );
        assert_eq!(
            mgr.hellfire
                .set_tower_owner_like_cpp(HpTowerLikeCpp::Overlook, Some(BgTeamLikeCpp::Alliance)),
            None
        );
        assert_eq!(
            mgr.hellfire
                .set_tower_owner_like_cpp(HpTowerLikeCpp::Stadium, Some(BgTeamLikeCpp::Alliance)),
            Some((
                BgTeamLikeCpp::Alliance,
                OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP
            ))
        );
        assert_eq!(
            mgr.zone_buff_for_player_like_cpp(3562, BgTeamLikeCpp::Alliance),
            Some(OPVP_HP_SPELL_ALLIANCE_BUFF_LIKE_CPP)
        );
        assert_eq!(
            mgr.zone_buff_for_player_like_cpp(3562, BgTeamLikeCpp::Horde),
            None
        );

        // 2. Zangarmarsh: must hold both beacons before capturing Twin Spire Graveyard -> 33779 in SSC (3607).
        mgr.zangarmarsh
            .set_beacon_owner_like_cpp(ZmBeaconLikeCpp::East, Some(BgTeamLikeCpp::Horde));
        assert!(
            !mgr.zangarmarsh
                .capture_graveyard_with_standard_like_cpp(BgTeamLikeCpp::Horde)
        );
        mgr.zangarmarsh
            .set_beacon_owner_like_cpp(ZmBeaconLikeCpp::West, Some(BgTeamLikeCpp::Horde));
        assert!(
            mgr.zangarmarsh
                .capture_graveyard_with_standard_like_cpp(BgTeamLikeCpp::Horde)
        );
        assert_eq!(
            mgr.zone_buff_for_player_like_cpp(3607, BgTeamLikeCpp::Horde),
            Some(OPVP_ZM_SPELL_CAPTURE_BUFF_LIKE_CPP)
        );

        // 3. Terokkar Forest: all 5 Spirit Towers -> 6h lock + Blessing of Auchindoun (33377), resets after 6h.
        for tower in [
            TfTowerLikeCpp::NorthWest,
            TfTowerLikeCpp::North,
            TfTowerLikeCpp::NorthEast,
            TfTowerLikeCpp::SouthEast,
        ] {
            assert_eq!(
                mgr.terokkar
                    .set_tower_owner_like_cpp(tower, Some(BgTeamLikeCpp::Alliance)),
                None
            );
        }
        assert_eq!(
            mgr.terokkar
                .set_tower_owner_like_cpp(TfTowerLikeCpp::South, Some(BgTeamLikeCpp::Alliance)),
            Some(BgTeamLikeCpp::Alliance)
        );
        assert_eq!(
            mgr.zone_buff_for_player_like_cpp(3791, BgTeamLikeCpp::Alliance),
            Some(OPVP_TF_SPELL_BLESSING_OF_AUCHINDOUN_LIKE_CPP)
        );
        // Towers cannot flip while locked.
        assert_eq!(
            mgr.terokkar
                .set_tower_owner_like_cpp(TfTowerLikeCpp::North, Some(BgTeamLikeCpp::Horde)),
            None
        );
        mgr.tick_like_cpp(OPVP_TF_LOCK_TIME_MS_LIKE_CPP);
        assert_eq!(mgr.terokkar.locked_controller, None);
        assert_eq!(
            mgr.zone_buff_for_player_like_cpp(3791, BgTeamLikeCpp::Alliance),
            None
        );

        // 4. Nagrand / Halaa: kill all 15 Alliance guards -> Horde captures -> 33795 + 15 guards respawned.
        mgr.nagrand =
            OutdoorPvpNagrandStateLikeCpp::controlled_by_like_cpp(BgTeamLikeCpp::Alliance);
        assert!(!mgr.nagrand.capture_halaa_like_cpp(BgTeamLikeCpp::Horde));
        for i in 0..OPVP_NA_GUARDS_MAX_LIKE_CPP {
            let became_defenseless = mgr.nagrand.record_guard_killed_like_cpp();
            assert_eq!(became_defenseless, i + 1 == OPVP_NA_GUARDS_MAX_LIKE_CPP);
        }
        assert!(mgr.nagrand.capture_halaa_like_cpp(BgTeamLikeCpp::Horde));
        assert_eq!(mgr.nagrand.guards_alive, OPVP_NA_GUARDS_MAX_LIKE_CPP);
        assert_eq!(
            mgr.zone_buff_for_player_like_cpp(OPVP_NA_BUFF_ZONE_LIKE_CPP, BgTeamLikeCpp::Horde),
            Some(OPVP_NA_SPELL_CAPTURE_BUFF_LIKE_CPP)
        );

        // 5. Silithus: 200 Alliance Silithyst turn-ins at 4162 -> Cenarion Favor (30754) in AQ40 (3428) + reset.
        for _ in 0..199 {
            assert_eq!(
                mgr.silithus.handle_silithyst_areatrigger_like_cpp(
                    OPVP_SI_AREATRIGGER_ALLIANCE_LIKE_CPP,
                    BgTeamLikeCpp::Alliance
                ),
                None
            );
        }
        assert_eq!(
            mgr.silithus.handle_silithyst_areatrigger_like_cpp(
                OPVP_SI_AREATRIGGER_ALLIANCE_LIKE_CPP,
                BgTeamLikeCpp::Alliance
            ),
            Some(BgTeamLikeCpp::Alliance)
        );
        assert_eq!(mgr.silithus.gathered_alliance, 0);
        assert_eq!(
            mgr.zone_buff_for_player_like_cpp(3428, BgTeamLikeCpp::Alliance),
            Some(OPVP_SI_SPELL_CENARION_FAVOR_LIKE_CPP)
        );
    }
}
