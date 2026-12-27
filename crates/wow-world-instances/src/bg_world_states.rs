// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.203 live WotLK 3.4.3 Battleground WorldState snapshots, diffs,
//! `SMSG_INIT_WORLD_STATES` / `SMSG_UPDATE_WORLD_STATE` broadcast helpers, and
//! shared canonical player aura application/removal helpers for BG/OutdoorPvP/AFK
//! mechanics (`Battleground{WS,AB,EY,AV,SA,IC}.h`, `L16` / `#48`).

use std::collections::HashMap;
use std::time::Instant;

use wow_core::ObjectGuid;
use wow_entities::{AppliedAuraRef, AuraApplicationLikeCpp, Player};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{
    AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate, InitWorldStates, UpdateWorldState,
};
use wow_world_core::session::SessionCore;
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_online_packet_from_core_like_cpp,
};

use crate::bg_match_runtime::BgObjectivesRuntimeLikeCpp;
use crate::bg_match_tracker::{
    BG_AB_MAX_TEAM_SCORE_LIKE_CPP, BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP,
    BG_EY_MAX_TEAM_SCORE_LIKE_CPP, BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP,
    BG_MAP_ALTERAC_VALLEY_LIKE_CPP, BG_MAP_ARATHI_BASIN_LIKE_CPP, BG_MAP_EYE_OF_THE_STORM_LIKE_CPP,
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BG_MATCH_REGISTRY, BG_WSG_MAX_TEAM_SCORE_LIKE_CPP,
    BgMatchStateLikeCpp, BgTeamLikeCpp,
};
use crate::bg_objectives::{AbNodeStateLikeCpp, EyFlagStateLikeCpp, WsgFlagStateLikeCpp};
use crate::bg_objectives_av::{AvNodeLikeCpp, AvNodeStateLikeCpp};
use crate::bg_objectives_sota_ioc::{
    IocNodeLikeCpp, IocNodeStateLikeCpp, SotaGateLikeCpp, SotaGateStateLikeCpp,
    SotaGraveyardLikeCpp,
};

// ── WSG WorldStates (`BattlegroundWS.h:75-90`) ──────────────────────────────
pub const BG_WS_WS_FLAG_STATE_ALLIANCE_LIKE_CPP: u32 = 1545;
pub const BG_WS_WS_FLAG_STATE_HORDE_LIKE_CPP: u32 = 1546;
pub const BG_WS_WS_FLAG_CAPTURES_ALLIANCE_LIKE_CPP: u32 = 1581;
pub const BG_WS_WS_FLAG_CAPTURES_HORDE_LIKE_CPP: u32 = 1582;
pub const BG_WS_WS_FLAG_CAPTURES_MAX_LIKE_CPP: u32 = 1601;
pub const BG_WS_WS_FLAG_CAPTURES_MAX_NEW_LIKE_CPP: u32 = 17303;

// ── AB WorldStates (`BattlegroundAB.h:25-60`) ───────────────────────────────
pub const BG_AB_WS_RESOURCES_ALLY_LIKE_CPP: u32 = 1776;
pub const BG_AB_WS_RESOURCES_HORDE_LIKE_CPP: u32 = 1777;
pub const BG_AB_WS_OCCUPIED_BASES_HORDE_LIKE_CPP: u32 = 1778;
pub const BG_AB_WS_OCCUPIED_BASES_ALLY_LIKE_CPP: u32 = 1779;
pub const BG_AB_WS_RESOURCES_MAX_LIKE_CPP: u32 = 1780;
pub const BG_AB_WS_RESOURCES_WARNING_LIKE_CPP: u32 = 1955;

/// `[neutral_icon, ally_occ, horde_occ, ally_con, horde_con]` per AB node
/// (`Stables, Blacksmith, Farm, LumberMill, GoldMine`).
const BG_AB_NODE_WORLD_STATES_LIKE_CPP: [[u32; 5]; 5] = [
    [1842, 1767, 1768, 1769, 1770], // Stables
    [1846, 1782, 1783, 1784, 1785], // Blacksmith
    [1845, 1772, 1773, 1774, 1775], // Farm
    [1844, 1792, 1793, 1794, 1795], // Lumber Mill
    [1843, 1787, 1788, 1789, 1790], // Gold Mine
];

// ── EotS WorldStates (`BattlegroundEY.h:35-61`) ─────────────────────────────
pub const BG_EY_WS_ALLIANCE_RESOURCES_LIKE_CPP: u32 = 1776;
pub const BG_EY_WS_HORDE_RESOURCES_LIKE_CPP: u32 = 1777;
pub const BG_EY_WS_MAX_RESOURCES_LIKE_CPP: u32 = 1780;
pub const BG_EY_WS_ALLIANCE_BASE_LIKE_CPP: u32 = 2752;
pub const BG_EY_WS_HORDE_BASE_LIKE_CPP: u32 = 2753;
pub const BG_EY_WS_NETHERSTORM_FLAG_LIKE_CPP: u32 = 8863;
pub const BG_EY_WS_FLAG_STATE_ALLIANCE_LIKE_CPP: u32 = 9808;
pub const BG_EY_WS_FLAG_STATE_HORDE_LIKE_CPP: u32 = 9809;
pub const BG_EY_SPELL_NETHERSTORM_FLAG_LIKE_CPP: u32 = 34976;

/// `[uncontrolled, alliance_control, horde_control]` for `[FelReaver, BloodElf, DraeneiRuins, MageTower]`.
const BG_EY_TOWER_WORLD_STATES_LIKE_CPP: [[u32; 3]; 4] = [
    [2725, 2726, 2727], // Fel Reaver
    [2722, 2723, 2724], // Blood Elf
    [2731, 2732, 2733], // Draenei Ruins
    [2728, 2729, 2730], // Mage Tower
];

// ── AV WorldStates (`BattlegroundAV.h:1344-1444`) ───────────────────────────
pub const BG_AV_WS_ALLIANCE_REINFORCEMENTS_LIKE_CPP: u32 = 3127;
pub const BG_AV_WS_HORDE_REINFORCEMENTS_LIKE_CPP: u32 = 3128;
pub const BG_AV_WS_SHOW_HORDE_REINFORCEMENTS_LIKE_CPP: u32 = 3133;
pub const BG_AV_WS_SHOW_ALLIANCE_REINFORCEMENTS_LIKE_CPP: u32 = 3134;
pub const BG_AV_WS_MAX_REINFORCEMENTS_LIKE_CPP: u32 = 3136;

// ── SotA WorldStates (`BattlegroundSA.h:157-185`) ───────────────────────────
pub const BG_SA_WS_ALLY_ATTACKS_LIKE_CPP: u32 = 4352;
pub const BG_SA_WS_HORDE_ATTACKS_LIKE_CPP: u32 = 4353;
pub const BG_SA_WS_ATTACKER_TEAM_LIKE_CPP: u32 = 3690;
const BG_SA_GATE_WORLD_STATES_LIKE_CPP: [u32; 6] = [3623, 3638, 3620, 3617, 3614, 3849];
const BG_SA_GY_WORLD_STATES_ALLY_LIKE_CPP: [u32; 3] = [3635, 3636, 3637];
const BG_SA_GY_WORLD_STATES_HORDE_LIKE_CPP: [u32; 3] = [3633, 3632, 3634];

// ── IoC WorldStates (`BattlegroundIC.h:735-802`) ────────────────────────────
pub const BG_IC_WS_ALLIANCE_REINFORCEMENTS_LIKE_CPP: u32 = 4226;
pub const BG_IC_WS_HORDE_REINFORCEMENTS_LIKE_CPP: u32 = 4227;
pub const BG_IC_WS_MAX_REINFORCEMENTS_LIKE_CPP: u32 = 17377;

/// `[uncontrolled, conflict_a, conflict_h, controlled_a, controlled_h]` per `IocNodeLikeCpp`.
const BG_IC_NODE_WORLD_STATES_LIKE_CPP: [[u32; 5]; 7] = [
    [4311, 4315, 4312, 4314, 4313], // Refinery
    [4306, 4310, 4307, 4309, 4308], // Quarry
    [4301, 4305, 4302, 4304, 4303], // Docks
    [4296, 4300, 4297, 4299, 4298], // Hangar
    [4294, 4228, 4293, 4229, 4230], // Workshop
    [4341, 4342, 4343, 4339, 4340], // GraveyardAlliance
    [4346, 4347, 4348, 4344, 4345], // GraveyardHorde
];

/// Default ZoneID per WotLK 3.4.3 Battleground map (`AreaTable.db2`).
#[must_use]
pub const fn bg_default_zone_id_for_map_like_cpp(map_id: u16) -> u32 {
    match map_id {
        BG_MAP_ALTERAC_VALLEY_LIKE_CPP => 2597,
        BG_MAP_WARSONG_GULCH_LIKE_CPP => 3277,
        BG_MAP_ARATHI_BASIN_LIKE_CPP => 3358,
        BG_MAP_EYE_OF_THE_STORM_LIKE_CPP => 3820,
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP => 4384,
        BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP => 4710,
        _ => 0,
    }
}

/// Build the full WorldState `(variable_id, value)` list directly from a [`BgMatchStateLikeCpp`].
#[must_use]
pub(crate) fn bg_world_states_from_match_like_cpp(bg: &BgMatchStateLikeCpp) -> Vec<(u32, i32)> {
    let mut out = Vec::new();
    let Some(ref objectives) = bg.objectives else {
        return out;
    };
    match objectives {
        BgObjectivesRuntimeLikeCpp::Wsg(wsg) => {
            let ally_flag = match wsg.flags[BgTeamLikeCpp::Alliance.index()] {
                WsgFlagStateLikeCpp::OnPlayer(_) => 2,
                _ => 1,
            };
            let horde_flag = match wsg.flags[BgTeamLikeCpp::Horde.index()] {
                WsgFlagStateLikeCpp::OnPlayer(_) => 2,
                _ => 1,
            };
            out.push((BG_WS_WS_FLAG_STATE_ALLIANCE_LIKE_CPP, ally_flag));
            out.push((BG_WS_WS_FLAG_STATE_HORDE_LIKE_CPP, horde_flag));
            out.push((
                BG_WS_WS_FLAG_CAPTURES_ALLIANCE_LIKE_CPP,
                bg.team_scores[BgTeamLikeCpp::Alliance.index()] as i32,
            ));
            out.push((
                BG_WS_WS_FLAG_CAPTURES_HORDE_LIKE_CPP,
                bg.team_scores[BgTeamLikeCpp::Horde.index()] as i32,
            ));
            out.push((
                BG_WS_WS_FLAG_CAPTURES_MAX_LIKE_CPP,
                BG_WSG_MAX_TEAM_SCORE_LIKE_CPP as i32,
            ));
            out.push((
                BG_WS_WS_FLAG_CAPTURES_MAX_NEW_LIKE_CPP,
                BG_WSG_MAX_TEAM_SCORE_LIKE_CPP as i32,
            ));
        }
        BgObjectivesRuntimeLikeCpp::Ab(ab) => {
            out.push((
                BG_AB_WS_RESOURCES_ALLY_LIKE_CPP,
                bg.team_scores[BgTeamLikeCpp::Alliance.index()] as i32,
            ));
            out.push((
                BG_AB_WS_RESOURCES_HORDE_LIKE_CPP,
                bg.team_scores[BgTeamLikeCpp::Horde.index()] as i32,
            ));
            out.push((
                BG_AB_WS_OCCUPIED_BASES_ALLY_LIKE_CPP,
                ab.occupied_count_like_cpp(BgTeamLikeCpp::Alliance) as i32,
            ));
            out.push((
                BG_AB_WS_OCCUPIED_BASES_HORDE_LIKE_CPP,
                ab.occupied_count_like_cpp(BgTeamLikeCpp::Horde) as i32,
            ));
            out.push((
                BG_AB_WS_RESOURCES_MAX_LIKE_CPP,
                BG_AB_MAX_TEAM_SCORE_LIKE_CPP as i32,
            ));
            out.push((BG_AB_WS_RESOURCES_WARNING_LIKE_CPP, 1400));
            for (idx, &ws_ids) in BG_AB_NODE_WORLD_STATES_LIKE_CPP.iter().enumerate() {
                let active_slot = match ab.nodes[idx] {
                    AbNodeStateLikeCpp::Neutral => 0,
                    AbNodeStateLikeCpp::Occupied(BgTeamLikeCpp::Alliance) => 1,
                    AbNodeStateLikeCpp::Occupied(BgTeamLikeCpp::Horde) => 2,
                    AbNodeStateLikeCpp::Contested {
                        assaulting_team: BgTeamLikeCpp::Alliance,
                        ..
                    } => 3,
                    AbNodeStateLikeCpp::Contested {
                        assaulting_team: BgTeamLikeCpp::Horde,
                        ..
                    } => 4,
                };
                for (slot, &ws_id) in ws_ids.iter().enumerate() {
                    out.push((ws_id, i32::from(slot == active_slot)));
                }
            }
        }
        BgObjectivesRuntimeLikeCpp::Ey(ey) => {
            out.push((
                BG_EY_WS_ALLIANCE_RESOURCES_LIKE_CPP,
                bg.team_scores[BgTeamLikeCpp::Alliance.index()] as i32,
            ));
            out.push((
                BG_EY_WS_HORDE_RESOURCES_LIKE_CPP,
                bg.team_scores[BgTeamLikeCpp::Horde.index()] as i32,
            ));
            out.push((
                BG_EY_WS_MAX_RESOURCES_LIKE_CPP,
                BG_EY_MAX_TEAM_SCORE_LIKE_CPP as i32,
            ));
            out.push((
                BG_EY_WS_ALLIANCE_BASE_LIKE_CPP,
                ey.controlled_towers_like_cpp(BgTeamLikeCpp::Alliance) as i32,
            ));
            out.push((
                BG_EY_WS_HORDE_BASE_LIKE_CPP,
                ey.controlled_towers_like_cpp(BgTeamLikeCpp::Horde) as i32,
            ));
            let (center_flag, ally_flag, horde_flag) = match ey.flag {
                EyFlagStateLikeCpp::AtCenter => (1, 1, 1),
                EyFlagStateLikeCpp::OnPlayer {
                    team: BgTeamLikeCpp::Alliance,
                    ..
                } => (0, 2, 1),
                EyFlagStateLikeCpp::OnPlayer {
                    team: BgTeamLikeCpp::Horde,
                    ..
                } => (0, 1, 2),
                EyFlagStateLikeCpp::OnGround { .. } | EyFlagStateLikeCpp::WaitRespawn { .. } => {
                    (0, 1, 1)
                }
            };
            out.push((BG_EY_WS_NETHERSTORM_FLAG_LIKE_CPP, center_flag));
            out.push((BG_EY_WS_FLAG_STATE_ALLIANCE_LIKE_CPP, ally_flag));
            out.push((BG_EY_WS_FLAG_STATE_HORDE_LIKE_CPP, horde_flag));
            for (idx, &ws_ids) in BG_EY_TOWER_WORLD_STATES_LIKE_CPP.iter().enumerate() {
                let active_slot = match ey.towers[idx] {
                    None => 0,
                    Some(BgTeamLikeCpp::Alliance) => 1,
                    Some(BgTeamLikeCpp::Horde) => 2,
                };
                for (slot, &ws_id) in ws_ids.iter().enumerate() {
                    out.push((ws_id, i32::from(slot == active_slot)));
                }
            }
        }
        BgObjectivesRuntimeLikeCpp::Av(av) => {
            out.push((
                BG_AV_WS_ALLIANCE_REINFORCEMENTS_LIKE_CPP,
                av.reinforcements[BgTeamLikeCpp::Alliance.index()] as i32,
            ));
            out.push((
                BG_AV_WS_HORDE_REINFORCEMENTS_LIKE_CPP,
                av.reinforcements[BgTeamLikeCpp::Horde.index()] as i32,
            ));
            out.push((BG_AV_WS_SHOW_ALLIANCE_REINFORCEMENTS_LIKE_CPP, 1));
            out.push((BG_AV_WS_SHOW_HORDE_REINFORCEMENTS_LIKE_CPP, 1));
            out.push((
                BG_AV_WS_MAX_REINFORCEMENTS_LIKE_CPP,
                BG_AV_INITIAL_REINFORCEMENTS_LIKE_CPP as i32,
            ));
            let snowfall = av.nodes[AvNodeLikeCpp::SnowfallGrave.index()];
            out.push((
                1966,
                i32::from(snowfall.state == AvNodeStateLikeCpp::Neutral),
            ));
            out.push((
                1341,
                i32::from(
                    snowfall.state == AvNodeStateLikeCpp::Controlled
                        && snowfall.owner == Some(BgTeamLikeCpp::Alliance),
                ),
            ));
            out.push((
                1343,
                i32::from(
                    snowfall.state == AvNodeStateLikeCpp::Assaulted
                        && snowfall.owner == Some(BgTeamLikeCpp::Alliance),
                ),
            ));
            out.push((
                1342,
                i32::from(
                    snowfall.state == AvNodeStateLikeCpp::Controlled
                        && snowfall.owner == Some(BgTeamLikeCpp::Horde),
                ),
            ));
            out.push((
                1344,
                i32::from(
                    snowfall.state == AvNodeStateLikeCpp::Assaulted
                        && snowfall.owner == Some(BgTeamLikeCpp::Horde),
                ),
            ));
            // Tower owner worldstates (`1181..=1188`)
            const TOWER_OWNER_WS: [(AvNodeLikeCpp, u32, u32, u32, u32); 8] = [
                (AvNodeLikeCpp::DunbaldarSouth, 1181, 1361, 1378, 1370),
                (AvNodeLikeCpp::DunbaldarNorth, 1182, 1362, 1379, 1371),
                (AvNodeLikeCpp::IcewingBunker, 1183, 1363, 1380, 1372),
                (AvNodeLikeCpp::StoneheartBunker, 1184, 1364, 1381, 1373),
                (AvNodeLikeCpp::FrostwolfWestTower, 1185, 1382, 1387, 1365),
                (AvNodeLikeCpp::FrostwolfEastTower, 1186, 1383, 1388, 1366),
                (AvNodeLikeCpp::IcebloodTower, 1187, 1385, 1390, 1368),
                (AvNodeLikeCpp::TowerPoint, 1188, 1384, 1389, 1367),
            ];
            for (node, owner_ws, ctrl_ws, assault_ws, destr_ws) in TOWER_OWNER_WS {
                let info = av.nodes[node.index()];
                let owner_val = match info.owner {
                    Some(BgTeamLikeCpp::Alliance) => 1,
                    Some(BgTeamLikeCpp::Horde) => 2,
                    None => 0,
                };
                out.push((owner_ws, owner_val));
                out.push((
                    ctrl_ws,
                    i32::from(info.state == AvNodeStateLikeCpp::Controlled),
                ));
                out.push((
                    assault_ws,
                    i32::from(info.state == AvNodeStateLikeCpp::Assaulted),
                ));
                out.push((
                    destr_ws,
                    i32::from(info.state == AvNodeStateLikeCpp::Destroyed),
                ));
            }
        }
        BgObjectivesRuntimeLikeCpp::Sota(sota) => {
            let ally_attacks = sota.attackers == BgTeamLikeCpp::Alliance;
            out.push((BG_SA_WS_ALLY_ATTACKS_LIKE_CPP, i32::from(ally_attacks)));
            out.push((BG_SA_WS_HORDE_ATTACKS_LIKE_CPP, i32::from(!ally_attacks)));
            out.push((
                BG_SA_WS_ATTACKER_TEAM_LIKE_CPP,
                if ally_attacks { 1 } else { 0 },
            ));
            let base_offset = if ally_attacks { 3 } else { 0 };
            for (idx, &ws_id) in BG_SA_GATE_WORLD_STATES_LIKE_CPP.iter().enumerate() {
                let state = match sota.gates[idx] {
                    SotaGateStateLikeCpp::Intact => 1,
                    SotaGateStateLikeCpp::Damaged => 2,
                    SotaGateStateLikeCpp::Destroyed => 3,
                };
                out.push((ws_id, state + base_offset));
            }
            for gy in [
                SotaGraveyardLikeCpp::LeftWest,
                SotaGraveyardLikeCpp::RightEast,
                SotaGraveyardLikeCpp::Central,
            ] {
                let owner = sota.graveyards[gy as usize];
                out.push((
                    BG_SA_GY_WORLD_STATES_ALLY_LIKE_CPP[gy as usize],
                    i32::from(owner == BgTeamLikeCpp::Alliance),
                ));
                out.push((
                    BG_SA_GY_WORLD_STATES_HORDE_LIKE_CPP[gy as usize],
                    i32::from(owner == BgTeamLikeCpp::Horde),
                ));
            }
        }
        BgObjectivesRuntimeLikeCpp::Ioc(ioc) => {
            out.push((
                BG_IC_WS_ALLIANCE_REINFORCEMENTS_LIKE_CPP,
                ioc.reinforcements[BgTeamLikeCpp::Alliance.index()] as i32,
            ));
            out.push((
                BG_IC_WS_HORDE_REINFORCEMENTS_LIKE_CPP,
                ioc.reinforcements[BgTeamLikeCpp::Horde.index()] as i32,
            ));
            out.push((
                BG_IC_WS_MAX_REINFORCEMENTS_LIKE_CPP,
                BG_IOC_INITIAL_REINFORCEMENTS_LIKE_CPP as i32,
            ));
            for node in IocNodeLikeCpp::ALL {
                let idx = node as usize;
                let active_slot = match ioc.nodes[idx].state {
                    IocNodeStateLikeCpp::Uncontrolled => 0,
                    IocNodeStateLikeCpp::ConflictAlliance => 1,
                    IocNodeStateLikeCpp::ConflictHorde => 2,
                    IocNodeStateLikeCpp::ControlledAlliance => 3,
                    IocNodeStateLikeCpp::ControlledHorde => 4,
                };
                for (slot, &ws_id) in BG_IC_NODE_WORLD_STATES_LIKE_CPP[idx].iter().enumerate() {
                    out.push((ws_id, i32::from(slot == active_slot)));
                }
            }
        }
    }
    let _ = SotaGateLikeCpp::Green;
    out
}

/// Snapshot current WorldState pairs for a live Battleground `(map_id, instance_id)`.
#[must_use]
pub fn bg_world_states_snapshot_like_cpp(map_id: u16, instance_id: u32) -> Vec<(u32, i32)> {
    let Ok(reg) = BG_MATCH_REGISTRY.lock() else {
        return Vec::new();
    };
    let Some(bg) = reg.matches.get(&(map_id, instance_id)) else {
        return Vec::new();
    };
    bg_world_states_from_match_like_cpp(bg)
}

/// Compute changed `(variable_id, new_value)` WorldState deltas between two snapshots.
#[must_use]
pub fn diff_bg_world_states_like_cpp(
    previous: &[(u32, i32)],
    current: &[(u32, i32)],
) -> Vec<(u32, i32)> {
    let prev_map: HashMap<u32, i32> = previous.iter().copied().collect();
    let mut deltas = Vec::new();
    for &(id, value) in current {
        if prev_map.get(&id).copied() != Some(value) {
            deltas.push((id, value));
        }
    }
    deltas
}

/// Build `SMSG_INIT_WORLD_STATES` (`0x2746`) for a player entering a live Battleground.
#[must_use]
pub fn build_bg_init_world_states_packet_like_cpp(
    map_id: u16,
    instance_id: u32,
    zone_id: u32,
    area_id: u32,
) -> Option<InitWorldStates> {
    if !crate::is_non_arena_battleground_map_like_cpp(map_id) {
        return None;
    }
    let states = bg_world_states_snapshot_like_cpp(map_id, instance_id);
    if states.is_empty() {
        return None;
    }
    let effective_zone = if zone_id != 0 {
        zone_id
    } else {
        bg_default_zone_id_for_map_like_cpp(map_id)
    };
    let pairs = states.into_iter().map(|(k, v)| (k as i32, v)).collect();
    Some(InitWorldStates::with_world_states(
        i32::from(map_id),
        effective_zone as i32,
        area_id as i32,
        pairs,
    ))
}

/// Broadcast `SMSG_UPDATE_WORLD_STATE` (`0x2748`) deltas to every online participant on
/// `(map_id, instance_id)`, including `core`'s own session if on that map, strictly outside locks.
pub fn broadcast_bg_world_state_updates_from_core_like_cpp(
    core: &SessionCore,
    map_id: u16,
    instance_id: u32,
    deltas: &[(u32, i32)],
) {
    if deltas.is_empty() {
        return;
    }
    let local_guid = core.player_guid();
    let online = online_who_players_from_core_like_cpp(core);
    let mut delivered_local = false;
    for &(variable_id, value) in deltas {
        let pkt = UpdateWorldState::new(variable_id, value);
        let bytes = pkt.to_bytes();
        for peer in &online {
            if peer.is_in_world && peer.map_id == map_id && peer.instance_id == instance_id {
                if local_guid == Some(peer.guid) {
                    core.send_packet(&pkt);
                    delivered_local = true;
                } else {
                    let _ = send_online_packet_from_core_like_cpp(core, peer.guid, bytes.clone());
                }
            }
        }
        if !delivered_local
            && let Some(pg) = local_guid
            && core.current_runtime_map_key_like_cpp() == (map_id, instance_id)
        {
            let _ = pg;
            core.send_packet(&pkt);
        }
    }
}

/// Apply or refresh a canonical runtime aura on `player` (BG flag carrier, Area Spirit Healer,
/// PvP AFK Idle/Inactive, or OutdoorPvP zone buff) and return the `SMSG_AURA_UPDATE` packet bytes.
#[must_use]
pub fn apply_simple_player_aura_like_cpp(
    player: &mut Player,
    spell_id: i32,
    caster_guid: ObjectGuid,
    duration_ms: i32,
    positive: bool,
) -> Vec<u8> {
    let unit_guid = player.guid();
    let cast_level = player.unit().data().level.clamp(1, i32::from(u16::MAX)) as u16;
    let auras = &mut player.unit_mut().subsystems_mut().auras;
    let existing_slot = auras
        .runtime_applications_like_cpp()
        .values()
        .find(|app| app.spell_id == spell_id)
        .map(|app| app.slot);
    let slot = existing_slot.unwrap_or_else(|| {
        (0u8..=254)
            .find(|s| !auras.runtime_applications_like_cpp().contains_key(s))
            .unwrap_or(0)
    });

    let mut flags: u16 = 0x0001; // AFLAG_NOCASTER if self, else 0
    if caster_guid != unit_guid {
        flags = 0;
    }
    if positive {
        flags |= 0x0010; // AFLAG_POSITIVE
    } else {
        flags |= 0x0040; // AFLAG_NEGATIVE
    }
    if duration_ms > 0 {
        flags |= 0x0020; // AFLAG_DURATION
    }

    let app = AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
        slot,
        duration_total: duration_ms,
        duration_remaining: duration_ms,
        stack_count: 1,
        aura_flags: u32::from(flags),
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    };
    auras.insert_runtime_application_like_cpp(app);
    let _ = AppliedAuraRef::new(spell_id.max(0) as u32, caster_guid, slot, 1);

    AuraUpdate {
        unit_guid,
        update_all: false,
        auras: vec![AuraInfoLikeCpp {
            slot,
            aura_data: Some(AuraDataInfoLikeCpp {
                cast_id: ObjectGuid::EMPTY,
                spell_id,
                spell_visual_id: 0,
                flags,
                active_flags: 1,
                caster_guid,
                cast_level,
                applications: 1,
                duration_ms: (duration_ms > 0).then_some(duration_ms),
                remaining_ms: (duration_ms > 0).then_some(duration_ms),
                points: Vec::new(),
            }),
        }],
    }
    .to_bytes()
}

/// Remove all instances of `spell_id` from `player`'s canonical runtime auras and return the
/// `SMSG_AURA_UPDATE` removal packet bytes if at least one slot was removed.
#[must_use]
pub fn remove_simple_player_aura_like_cpp(player: &mut Player, spell_id: i32) -> Option<Vec<u8>> {
    let unit_guid = player.guid();
    let auras = &mut player.unit_mut().subsystems_mut().auras;
    let slots: Vec<(u8, u32, ObjectGuid)> = auras
        .runtime_applications_like_cpp()
        .values()
        .filter(|app| app.spell_id == spell_id)
        .map(|app| (app.slot, app.spell_id.max(0) as u32, app.caster_guid))
        .collect();
    if slots.is_empty() {
        return None;
    }
    let mut removed_updates = Vec::with_capacity(slots.len());
    for &(slot, spell_u32, caster_guid) in &slots {
        let matching: Vec<AppliedAuraRef> = auras
            .applied_auras
            .iter()
            .copied()
            .filter(|a| a.slot == slot && a.spell_id == spell_u32 && a.caster_guid == caster_guid)
            .collect();
        for applied in matching {
            let _ = auras.unapply_aura(applied, 0);
        }
        let _ = auras.clear_visible(slot);
        let _ = auras.remove_runtime_application_like_cpp(slot);
        removed_updates.push(AuraInfoLikeCpp {
            slot,
            aura_data: None,
        });
    }
    Some(
        AuraUpdate {
            unit_guid,
            update_all: false,
            auras: removed_updates,
        }
        .to_bytes(),
    )
}
