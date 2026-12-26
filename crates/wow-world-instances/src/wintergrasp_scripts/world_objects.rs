// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wintergrasp `zone_wintergrasp.cpp` demolisher engineer, vehicle teleporter,
//! achievement criteria, and faction condition scripts (scripts #3–#7).

use wow_core::{ObjectGuid, Position};

use super::{
    WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP, WgGossipHelloOutcomeLikeCpp, WgGossipOptionLikeCpp,
};
use crate::bg_match_tracker::BgTeamLikeCpp;
use crate::bg_wg_spawns::{
    NPC_WG_CATAPULT_LIKE_CPP, NPC_WG_DEMOLISHER_LIKE_CPP, NPC_WG_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
    NPC_WG_SIEGE_ENGINE_HORDE_LIKE_CPP,
};
use crate::wintergrasp::{
    WG_MAP_ID_LIKE_CPP, WgPlayerRankLikeCpp, WgWorkshopLikeCpp, WintergraspStateLikeCpp,
};

// ── 3. `npc_wg_demolisher_engineer` (`zone_wintergrasp.cpp:37-40, 53-74, 117-186`)

/// C++ `GOSSIP_HELLO_DEMO1..4`, engineer NPC entries, and build spell IDs (`zone_wintergrasp.cpp`).
pub const WG_GOSSIP_HELLO_DEMO1_LIKE_CPP: &str = "Build catapult.";
pub const WG_GOSSIP_HELLO_DEMO2_LIKE_CPP: &str = "Build demolisher.";
pub const WG_GOSSIP_HELLO_DEMO3_LIKE_CPP: &str = "Build siege engine.";
pub const WG_GOSSIP_HELLO_DEMO4_LIKE_CPP: &str = "I cannot build more!";
pub const WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP: u32 = WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP;
pub const WG_GOSSIP_ACTION_BUILD_DEMOLISHER_LIKE_CPP: u32 = WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP + 1;
pub const WG_GOSSIP_ACTION_BUILD_SIEGE_ENGINE_LIKE_CPP: u32 =
    WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP + 2;
pub const WG_GOSSIP_ACTION_CANNOT_BUILD_MORE_LIKE_CPP: u32 = WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP + 9;
pub const NPC_WG_GOBLIN_MECHANIC_LIKE_CPP: u32 = 30_400;
pub const NPC_WG_GNOMISH_ENGINEER_LIKE_CPP: u32 = 30_499;
pub const NPC_WG_CONTROL_ARMS_LIKE_CPP: u32 = 27_852;
pub const WG_CONTROL_ARMS_SEARCH_RANGE_LIKE_CPP: f32 = 30.0;
pub const WG_SPELL_BUILD_SIEGE_HORDE_LIKE_CPP: u32 = 61_409;
pub const WG_SPELL_BUILD_SIEGE_ALLIANCE_LIKE_CPP: u32 = 56_662;
pub const WG_SPELL_BUILD_CATAPULT_FORCE_LIKE_CPP: u32 = 56_664;
pub const WG_SPELL_BUILD_DEMOLISHER_FORCE_LIKE_CPP: u32 = 56_659;
pub const WG_SPELL_ACTIVATE_CONTROL_ARMS_LIKE_CPP: u32 = 49_899;

/// Map a Wintergrasp demolisher engineer creature entry to its owning faction.
#[must_use]
pub const fn wg_demolisher_engineer_team_like_cpp(creature_entry: u32) -> Option<BgTeamLikeCpp> {
    match creature_entry {
        NPC_WG_GOBLIN_MECHANIC_LIKE_CPP => Some(BgTeamLikeCpp::Horde),
        NPC_WG_GNOMISH_ENGINEER_LIKE_CPP => Some(BgTeamLikeCpp::Alliance),
        _ => None,
    }
}

/// Resolve Wintergrasp rank from active auras in exact C++ `if / else if` precedence.
#[must_use]
pub const fn wg_rank_from_auras_like_cpp(
    has_corporal: bool,
    has_lieutenant: bool,
) -> WgPlayerRankLikeCpp {
    if has_corporal {
        WgPlayerRankLikeCpp::Corporal
    } else if has_lieutenant {
        WgPlayerRankLikeCpp::FirstLieutenant
    } else {
        WgPlayerRankLikeCpp::Recruit
    }
}

/// Exact C++ `npc_wg_demolisher_engineer::CanBuild` (`zone_wintergrasp.cpp:170-185`) plus
/// optional workshop ownership check against `WintergraspStateLikeCpp::workshops`.
#[must_use]
pub fn wg_demolisher_engineer_can_build_like_cpp(
    wg: Option<&WintergraspStateLikeCpp>,
    creature_entry: u32,
    workshop: Option<WgWorkshopLikeCpp>,
    active_team_vehicles: u32,
) -> bool {
    let Some(wg) = wg else {
        return false;
    };
    let Some(team) = wg_demolisher_engineer_team_like_cpp(creature_entry) else {
        return false;
    };
    if let Some(ws) = workshop
        && wg.workshops[ws as usize] != team
    {
        return false;
    }
    wg.max_vehicles_for_team_like_cpp(team) > active_team_vehicles
}

/// Input context for `npc_wg_demolisher_engineer::OnGossipHello` (`zone_wintergrasp.cpp:121-142`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgEngineerHelloCtxLikeCpp {
    pub creature_entry: u32,
    pub creature_is_quest_giver: bool,
    pub workshop: Option<WgWorkshopLikeCpp>,
    pub active_team_vehicles: u32,
    pub player_rank: WgPlayerRankLikeCpp,
    pub default_gossip_text_id: u32,
}

/// Exact C++ `npc_wg_demolisher_engineer::OnGossipHello` (`zone_wintergrasp.cpp:121-142`).
#[must_use]
pub fn npc_wg_demolisher_engineer_gossip_hello_like_cpp(
    wg: Option<&WintergraspStateLikeCpp>,
    ctx: &WgEngineerHelloCtxLikeCpp,
) -> WgGossipHelloOutcomeLikeCpp {
    let opt = WgGossipOptionLikeCpp::literal;
    let can_build = wg_demolisher_engineer_can_build_like_cpp(
        wg,
        ctx.creature_entry,
        ctx.workshop,
        ctx.active_team_vehicles,
    );
    let gossip_options = if can_build {
        match ctx.player_rank {
            WgPlayerRankLikeCpp::Corporal => vec![opt(
                WG_GOSSIP_HELLO_DEMO1_LIKE_CPP,
                WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP,
            )],
            WgPlayerRankLikeCpp::FirstLieutenant => vec![
                opt(
                    WG_GOSSIP_HELLO_DEMO1_LIKE_CPP,
                    WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP,
                ),
                opt(
                    WG_GOSSIP_HELLO_DEMO2_LIKE_CPP,
                    WG_GOSSIP_ACTION_BUILD_DEMOLISHER_LIKE_CPP,
                ),
                opt(
                    WG_GOSSIP_HELLO_DEMO3_LIKE_CPP,
                    WG_GOSSIP_ACTION_BUILD_SIEGE_ENGINE_LIKE_CPP,
                ),
            ],
            WgPlayerRankLikeCpp::Recruit => Vec::new(),
        }
    } else {
        vec![opt(
            WG_GOSSIP_HELLO_DEMO4_LIKE_CPP,
            WG_GOSSIP_ACTION_CANNOT_BUILD_MORE_LIKE_CPP,
        )]
    };
    WgGossipHelloOutcomeLikeCpp {
        prepare_quest_menu: ctx.creature_is_quest_giver,
        world_state_update: None,
        gossip_options,
        send_gossip_text_id: Some(ctx.default_gossip_text_id),
    }
}

/// Nearby Wintergrasp Control Arms (`27852`) candidate for `SPELL_ACTIVATE_CONTROL_ARMS`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgControlArmsCandidateLikeCpp {
    pub guid: ObjectGuid,
    pub entry: u32,
    pub position: Position,
    pub is_alive: bool,
}

/// Input context for `npc_wg_demolisher_engineer::OnGossipSelect` (`zone_wintergrasp.cpp:144-167`).
#[derive(Debug, Clone, PartialEq)]
pub struct WgEngineerSelectCtxLikeCpp<'a> {
    pub creature_entry: u32,
    pub engineer_position: Position,
    pub workshop: Option<WgWorkshopLikeCpp>,
    pub active_team_vehicles: u32,
    pub player_team: BgTeamLikeCpp,
    pub action: u32,
    pub control_arms_candidates: &'a [WgControlArmsCandidateLikeCpp],
}

/// Outcome of `npc_wg_demolisher_engineer::OnGossipSelect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgEngineerSelectOutcomeLikeCpp {
    pub close_gossip_menu: bool,
    pub can_build: bool,
    pub build_spell_id: Option<u32>,
    pub activate_control_arms: Option<(ObjectGuid, u32)>,
}

/// Exact C++ `npc_wg_demolisher_engineer::OnGossipSelect` (`zone_wintergrasp.cpp:144-167`).
#[must_use]
pub fn npc_wg_demolisher_engineer_gossip_select_like_cpp(
    wg: Option<&WintergraspStateLikeCpp>,
    ctx: &WgEngineerSelectCtxLikeCpp<'_>,
) -> WgEngineerSelectOutcomeLikeCpp {
    if !wg_demolisher_engineer_can_build_like_cpp(
        wg,
        ctx.creature_entry,
        ctx.workshop,
        ctx.active_team_vehicles,
    ) {
        return WgEngineerSelectOutcomeLikeCpp {
            close_gossip_menu: true,
            can_build: false,
            build_spell_id: None,
            activate_control_arms: None,
        };
    }

    let build_spell_id = match ctx.action.checked_sub(WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP) {
        Some(0) => Some(WG_SPELL_BUILD_CATAPULT_FORCE_LIKE_CPP),
        Some(1) => Some(WG_SPELL_BUILD_DEMOLISHER_FORCE_LIKE_CPP),
        Some(2) => Some(match ctx.player_team {
            BgTeamLikeCpp::Alliance => WG_SPELL_BUILD_SIEGE_ALLIANCE_LIKE_CPP,
            BgTeamLikeCpp::Horde => WG_SPELL_BUILD_SIEGE_HORDE_LIKE_CPP,
        }),
        _ => None,
    };
    let pos = ctx.engineer_position;
    let activate_control_arms = ctx
        .control_arms_candidates
        .iter()
        .filter(|c| {
            c.is_alive
                && c.entry == NPC_WG_CONTROL_ARMS_LIKE_CPP
                && pos.is_within_dist(&c.position, WG_CONTROL_ARMS_SEARCH_RANGE_LIKE_CPP)
        })
        .min_by(|a, b| {
            pos.distance_sq(&a.position)
                .total_cmp(&pos.distance_sq(&b.position))
        })
        .map(|arms| (arms.guid, WG_SPELL_ACTIVATE_CONTROL_ARMS_LIKE_CPP));

    WgEngineerSelectOutcomeLikeCpp {
        close_gossip_menu: true,
        can_build: true,
        build_spell_id,
        activate_control_arms,
    }
}

// ── 4. `go_wg_vehicle_teleporter` (`zone_wintergrasp.cpp:107-115, 308-346`) ──

/// C++ vehicle teleporter constants (`BattlefieldWG.cpp:208-209`, `zone_wintergrasp.cpp:63, 314-340`).
pub const GO_WG_VEHICLE_TELEPORTER_LIKE_CPP: u32 = 192_951;
pub const WG_FACTION_ALLIANCE_GENERIC_LIKE_CPP: u32 = 1_732;
pub const WG_FACTION_HORDE_GENERIC_LIKE_CPP: u32 = 1_735;
pub const WG_TEAM_FACTION_HORDE_LIKE_CPP: u32 = 67;
pub const WG_TEAM_FACTION_ALLIANCE_LIKE_CPP: u32 = 469;
pub const WG_SPELL_VEHICLE_TELEPORT_LIKE_CPP: u32 = 49_759;
pub const WG_TELEPORTER_CHECK_INTERVAL_MS_LIKE_CPP: u32 = 1_000;
pub const WG_TELEPORTER_SEARCH_RANGE_LIKE_CPP: f32 = 3.0;
pub const WG_TELEPORTER_DEST_X_OFFSET_LIKE_CPP: f32 = -60.0;
pub const WG_TELEPORTER_DEST_Z_OFFSET_LIKE_CPP: f32 = 1.0;
pub const WG_TELEPORTER_TRIGGER_DESPAWN_MS_LIKE_CPP: u32 = 1_000;

/// Exact C++ `vehiclesList[MAX_WINTERGRASP_VEHICLES]` (`zone_wintergrasp.cpp:109-115`).
pub const WG_VEHICLES_LIST_LIKE_CPP: [u32; 4] = [
    NPC_WG_CATAPULT_LIKE_CPP,
    NPC_WG_DEMOLISHER_LIKE_CPP,
    NPC_WG_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
    NPC_WG_SIEGE_ENGINE_HORDE_LIKE_CPP,
];

/// Passenger seated in slot `0` of a Wintergrasp siege vehicle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgTeleporterPassengerLikeCpp {
    pub guid: ObjectGuid,
    pub faction: u32,
}

/// Nearby creature snapshot inspected by `go_wg_vehicle_teleporter::UpdateAI`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgTeleporterVehicleLikeCpp {
    pub guid: ObjectGuid,
    pub entry: u32,
    pub position: Position,
    pub is_alive: bool,
    pub has_vehicle_teleport_aura: bool,
    pub has_vehicle_kit: bool,
    pub seat_0_passenger: Option<WgTeleporterPassengerLikeCpp>,
}

/// Trigger-summon and triggered teleport cast emitted for one valid vehicle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WgVehicleTeleportActionLikeCpp {
    pub vehicle_guid: ObjectGuid,
    pub summoner_passenger_guid: ObjectGuid,
    pub trigger_spawn_pos: Position,
    pub trigger_despawn_ms: u32,
    pub spell_id: u32,
    pub triggered_cast: bool,
}

/// C++ `go_wg_vehicle_teleporter` inherits default `GameObjectAI::OnGossipHello` (`false`).
#[must_use]
pub const fn go_wg_vehicle_teleporter_on_gossip_hello_like_cpp() -> bool {
    false
}

/// Exact C++ `go_wg_vehicle_teleporter::IsFriendly` (`zone_wintergrasp.cpp:312-316`).
#[must_use]
pub const fn go_wg_vehicle_teleporter_is_friendly_like_cpp(
    go_faction: u32,
    passenger_faction: u32,
) -> bool {
    (go_faction == WG_FACTION_HORDE_GENERIC_LIKE_CPP
        && passenger_faction == WG_TEAM_FACTION_HORDE_LIKE_CPP)
        || (go_faction == WG_FACTION_ALLIANCE_GENERIC_LIKE_CPP
            && passenger_faction == WG_TEAM_FACTION_ALLIANCE_LIKE_CPP)
}

/// Exact C++ `go_wg_vehicle_teleporter::GetValidVehicle` (`zone_wintergrasp.cpp:318-328`).
#[must_use]
pub fn go_wg_vehicle_teleporter_get_valid_vehicle_like_cpp(
    go_position: Position,
    go_faction: u32,
    vehicle: &WgTeleporterVehicleLikeCpp,
) -> Option<WgVehicleTeleportActionLikeCpp> {
    if vehicle.has_vehicle_teleport_aura || !vehicle.has_vehicle_kit {
        return None;
    }
    let passenger = vehicle.seat_0_passenger?;
    if !go_wg_vehicle_teleporter_is_friendly_like_cpp(go_faction, passenger.faction) {
        return None;
    }
    let dest = Position::new(
        go_position.x + WG_TELEPORTER_DEST_X_OFFSET_LIKE_CPP,
        go_position.y,
        go_position.z + WG_TELEPORTER_DEST_Z_OFFSET_LIKE_CPP,
        vehicle.position.orientation,
    );
    Some(WgVehicleTeleportActionLikeCpp {
        vehicle_guid: vehicle.guid,
        summoner_passenger_guid: passenger.guid,
        trigger_spawn_pos: dest,
        trigger_despawn_ms: WG_TELEPORTER_TRIGGER_DESPAWN_MS_LIKE_CPP,
        spell_id: WG_SPELL_VEHICLE_TELEPORT_LIKE_CPP,
        triggered_cast: true,
    })
}

/// Per-GameObject state for `go_wg_vehicle_teleporter` (`_checkTimer`, `zone_wintergrasp.cpp:308-346`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WgTeleporterStateLikeCpp {
    pub check_timer_ms: u32,
}

impl WgTeleporterStateLikeCpp {
    /// Exact C++ `go_wg_vehicle_teleporter::UpdateAI` (`zone_wintergrasp.cpp:330-342`).
    #[must_use]
    pub fn update_ai_like_cpp(
        &mut self,
        diff_ms: u32,
        go_position: Position,
        go_faction: u32,
        nearby_creatures: &[WgTeleporterVehicleLikeCpp],
    ) -> Vec<WgVehicleTeleportActionLikeCpp> {
        self.check_timer_ms = self.check_timer_ms.saturating_add(diff_ms);
        if self.check_timer_ms < WG_TELEPORTER_CHECK_INTERVAL_MS_LIKE_CPP {
            return Vec::new();
        }
        let mut actions = Vec::new();
        for entry in WG_VEHICLES_LIST_LIKE_CPP {
            let nearest = nearby_creatures
                .iter()
                .filter(|c| {
                    c.is_alive
                        && c.entry == entry
                        && go_position
                            .is_within_dist(&c.position, WG_TELEPORTER_SEARCH_RANGE_LIKE_CPP)
                })
                .min_by(|a, b| {
                    go_position
                        .distance_sq(&a.position)
                        .total_cmp(&go_position.distance_sq(&b.position))
                });
            if let Some(veh) = nearest
                && let Some(act) = go_wg_vehicle_teleporter_get_valid_vehicle_like_cpp(
                    go_position,
                    go_faction,
                    veh,
                )
            {
                actions.push(act);
            }
        }
        self.check_timer_ms = 0;
        actions
    }
}

// ── 5. `achievement_wg_didnt_stand_a_chance` (`zone_wintergrasp.cpp:393-415`)

/// C++ `VehicleEntry::ID == 244` (`zone_wintergrasp.cpp:409`) and `NPC_WINTERGRASP_TOWER_CANNON`.
pub const WG_VEHICLE_ID_TOWER_CANNON_LIKE_CPP: u32 = 244;
pub const NPC_WG_TOWER_CANNON_LIKE_CPP: u32 = 28_366;

/// Target unit snapshot for `achievement_wg_didnt_stand_a_chance::OnCheck`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WgDidntStandVictimLikeCpp {
    pub is_player: bool,
    pub is_mounted: bool,
}

/// Input context for `achievement_wg_didnt_stand_a_chance::OnCheck`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WgDidntStandCtxLikeCpp {
    pub source_vehicle_id: Option<u32>,
    pub target: Option<WgDidntStandVictimLikeCpp>,
}

/// Exact C++ `achievement_wg_didnt_stand_a_chance::OnCheck` (`zone_wintergrasp.cpp:398-414`):
/// returns `true` iff `target` is a mounted player and `source` is in vehicle `244`.
#[must_use]
pub fn achievement_wg_didnt_stand_a_chance_on_check_like_cpp(ctx: &WgDidntStandCtxLikeCpp) -> bool {
    let Some(target) = ctx.target else {
        return false;
    };
    target.is_player
        && target.is_mounted
        && ctx.source_vehicle_id == Some(WG_VEHICLE_ID_TOWER_CANNON_LIKE_CPP)
}

// ── 6 & 7. `condition_is_wintergrasp_{horde,alliance}` (`zone_wintergrasp.cpp:505-535`)

/// Input context for `condition_is_wintergrasp_horde` and `condition_is_wintergrasp_alliance`.
#[derive(Debug, Clone)]
pub struct WgConditionCtxLikeCpp<'a> {
    pub condition_map_id: Option<u32>,
    pub wintergrasp: Option<&'a WintergraspStateLikeCpp>,
    pub wintergrasp_enabled: bool,
}

impl<'a> WgConditionCtxLikeCpp<'a> {
    #[must_use]
    pub const fn for_northrend_like_cpp(wg: &'a WintergraspStateLikeCpp) -> Self {
        Self {
            condition_map_id: Some(WG_MAP_ID_LIKE_CPP as u32),
            wintergrasp: Some(wg),
            wintergrasp_enabled: true,
        }
    }
}

fn check_wg_defender(ctx: &WgConditionCtxLikeCpp<'_>, expected: BgTeamLikeCpp) -> bool {
    if ctx.condition_map_id != Some(u32::from(WG_MAP_ID_LIKE_CPP)) {
        return false;
    }
    ctx.wintergrasp
        .is_some_and(|wg| ctx.wintergrasp_enabled && wg.defender == expected)
}

/// Exact C++ `condition_is_wintergrasp_horde::OnConditionCheck` (`zone_wintergrasp.cpp:510-518`).
#[must_use]
pub fn condition_is_wintergrasp_horde_on_check_like_cpp(ctx: &WgConditionCtxLikeCpp<'_>) -> bool {
    check_wg_defender(ctx, BgTeamLikeCpp::Horde)
}

/// Exact C++ `condition_is_wintergrasp_alliance::OnConditionCheck` (`zone_wintergrasp.cpp:526-534`).
#[must_use]
pub fn condition_is_wintergrasp_alliance_on_check_like_cpp(
    ctx: &WgConditionCtxLikeCpp<'_>,
) -> bool {
    check_wg_defender(ctx, BgTeamLikeCpp::Alliance)
}
