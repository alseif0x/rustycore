// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for Wave P2.251 `zone_wintergrasp.cpp` demolisher engineer,
//! vehicle teleporter, achievement criteria, and faction conditions (scripts #3–#7).

use super::*;
use crate::bg_wg_spawns::{
    NPC_WG_CATAPULT_LIKE_CPP, NPC_WG_DEMOLISHER_LIKE_CPP, NPC_WG_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
    NPC_WG_SIEGE_ENGINE_HORDE_LIKE_CPP,
};
use crate::wintergrasp::WgPlayerRankLikeCpp;

fn assert_pos_near(a: Position, b: Position) {
    assert!(
        (a.x - b.x).abs() < 1e-3 && (a.y - b.y).abs() < 1e-3,
        "{a} vs {b}"
    );
    assert!(
        (a.z - b.z).abs() < 1e-3 && (a.orientation - b.orientation).abs() < 1e-3,
        "{a} vs {b}"
    );
}

fn eng_hello(
    entry: u32,
    ws: Option<WgWorkshopLikeCpp>,
    active: u32,
    rank: WgPlayerRankLikeCpp,
) -> WgEngineerHelloCtxLikeCpp {
    WgEngineerHelloCtxLikeCpp {
        creature_entry: entry,
        creature_is_quest_giver: false,
        workshop: ws,
        active_team_vehicles: active,
        player_rank: rank,
        default_gossip_text_id: 14_100,
    }
}

fn eng_sel<'a>(
    entry: u32,
    pos: Position,
    ws: Option<WgWorkshopLikeCpp>,
    active: u32,
    team: BgTeamLikeCpp,
    action: u32,
    arms: &'a [WgControlArmsCandidateLikeCpp],
) -> WgEngineerSelectCtxLikeCpp<'a> {
    WgEngineerSelectCtxLikeCpp {
        creature_entry: entry,
        engineer_position: pos,
        workshop: ws,
        active_team_vehicles: active,
        player_team: team,
        action,
        control_arms_candidates: arms,
    }
}

fn veh(
    id: i64,
    entry: u32,
    pos: Position,
    passenger: Option<WgTeleporterPassengerLikeCpp>,
) -> WgTeleporterVehicleLikeCpp {
    WgTeleporterVehicleLikeCpp {
        guid: ObjectGuid::create_creature_like_cpp(1, WG_MAP_ID_LIKE_CPP, entry, id),
        entry,
        position: pos,
        is_alive: true,
        has_vehicle_teleport_aura: false,
        has_vehicle_kit: true,
        seat_0_passenger: passenger,
    }
}

#[test]
fn npc_wg_demolisher_engineer_ranks_and_positive_hello_match_cpp() {
    assert_eq!(
        wg_rank_from_auras_like_cpp(false, false),
        WgPlayerRankLikeCpp::Recruit
    );
    assert_eq!(
        wg_rank_from_auras_like_cpp(true, false),
        WgPlayerRankLikeCpp::Corporal
    );
    assert_eq!(
        wg_rank_from_auras_like_cpp(true, true),
        WgPlayerRankLikeCpp::Corporal
    );
    assert_eq!(
        wg_rank_from_auras_like_cpp(false, true),
        WgPlayerRankLikeCpp::FirstLieutenant
    );

    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    wg.start_battle_like_cpp();

    let rec = npc_wg_demolisher_engineer_gossip_hello_like_cpp(
        Some(&wg),
        &eng_hello(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            0,
            WgPlayerRankLikeCpp::Recruit,
        ),
    );
    assert!(rec.gossip_options.is_empty());

    let corp = npc_wg_demolisher_engineer_gossip_hello_like_cpp(
        Some(&wg),
        &eng_hello(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            7,
            WgPlayerRankLikeCpp::Corporal,
        ),
    );
    assert_eq!(corp.gossip_options.len(), 1);
    assert_eq!(
        corp.gossip_options[0].text,
        Some(WG_GOSSIP_HELLO_DEMO1_LIKE_CPP)
    );
    assert_eq!(
        corp.gossip_options[0].action,
        WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP
    );

    let lt = npc_wg_demolisher_engineer_gossip_hello_like_cpp(
        Some(&wg),
        &eng_hello(
            NPC_WG_GNOMISH_ENGINEER_LIKE_CPP,
            Some(WgWorkshopLikeCpp::SunkenRingNe),
            15,
            WgPlayerRankLikeCpp::FirstLieutenant,
        ),
    );
    let lt_texts: Vec<&str> = lt.gossip_options.iter().filter_map(|o| o.text).collect();
    assert_eq!(
        lt_texts,
        vec![
            WG_GOSSIP_HELLO_DEMO1_LIKE_CPP,
            WG_GOSSIP_HELLO_DEMO2_LIKE_CPP,
            WG_GOSSIP_HELLO_DEMO3_LIKE_CPP,
        ]
    );
}

#[test]
fn npc_wg_demolisher_engineer_cap_and_ownership_guards_match_cpp() {
    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    wg.start_battle_like_cpp(); // Horde cap 8 (SE+SW), Alliance cap 16

    for (state, ctx) in [
        (
            Some(&wg),
            eng_hello(
                NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
                Some(WgWorkshopLikeCpp::EastsparkSe),
                8,
                WgPlayerRankLikeCpp::FirstLieutenant,
            ),
        ),
        (
            Some(&wg),
            eng_hello(
                NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
                Some(WgWorkshopLikeCpp::SunkenRingNe),
                0,
                WgPlayerRankLikeCpp::FirstLieutenant,
            ),
        ),
        (
            Some(&wg),
            eng_hello(99_999, None, 0, WgPlayerRankLikeCpp::FirstLieutenant),
        ),
        (
            None,
            eng_hello(
                NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
                None,
                0,
                WgPlayerRankLikeCpp::FirstLieutenant,
            ),
        ),
    ] {
        let out = npc_wg_demolisher_engineer_gossip_hello_like_cpp(state, &ctx);
        assert_eq!(out.gossip_options.len(), 1);
        assert_eq!(
            out.gossip_options[0].text,
            Some(WG_GOSSIP_HELLO_DEMO4_LIKE_CPP)
        );
        assert_eq!(
            out.gossip_options[0].action,
            WG_GOSSIP_ACTION_CANNOT_BUILD_MORE_LIKE_CPP
        );
    }
}

#[test]
fn npc_wg_demolisher_engineer_select_build_spells_match_cpp() {
    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    wg.start_battle_like_cpp();
    let pos = Position::new(4300.0, 2400.0, 390.0, 0.0);

    let cat = npc_wg_demolisher_engineer_gossip_select_like_cpp(
        Some(&wg),
        &eng_sel(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            pos,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            0,
            BgTeamLikeCpp::Horde,
            WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP,
            &[],
        ),
    );
    assert!(cat.close_gossip_menu && cat.can_build);
    assert_eq!(
        cat.build_spell_id,
        Some(WG_SPELL_BUILD_CATAPULT_FORCE_LIKE_CPP)
    );

    let demo = npc_wg_demolisher_engineer_gossip_select_like_cpp(
        Some(&wg),
        &eng_sel(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            pos,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            0,
            BgTeamLikeCpp::Horde,
            WG_GOSSIP_ACTION_BUILD_DEMOLISHER_LIKE_CPP,
            &[],
        ),
    );
    assert_eq!(
        demo.build_spell_id,
        Some(WG_SPELL_BUILD_DEMOLISHER_FORCE_LIKE_CPP)
    );

    let siege_h = npc_wg_demolisher_engineer_gossip_select_like_cpp(
        Some(&wg),
        &eng_sel(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            pos,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            0,
            BgTeamLikeCpp::Horde,
            WG_GOSSIP_ACTION_BUILD_SIEGE_ENGINE_LIKE_CPP,
            &[],
        ),
    );
    assert_eq!(
        siege_h.build_spell_id,
        Some(WG_SPELL_BUILD_SIEGE_HORDE_LIKE_CPP)
    );

    let siege_a = npc_wg_demolisher_engineer_gossip_select_like_cpp(
        Some(&wg),
        &eng_sel(
            NPC_WG_GNOMISH_ENGINEER_LIKE_CPP,
            pos,
            Some(WgWorkshopLikeCpp::SunkenRingNe),
            0,
            BgTeamLikeCpp::Alliance,
            WG_GOSSIP_ACTION_BUILD_SIEGE_ENGINE_LIKE_CPP,
            &[],
        ),
    );
    assert_eq!(
        siege_a.build_spell_id,
        Some(WG_SPELL_BUILD_SIEGE_ALLIANCE_LIKE_CPP)
    );

    let unknown_act = npc_wg_demolisher_engineer_gossip_select_like_cpp(
        Some(&wg),
        &eng_sel(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            pos,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            0,
            BgTeamLikeCpp::Horde,
            WG_GOSSIP_ACTION_CANNOT_BUILD_MORE_LIKE_CPP,
            &[],
        ),
    );
    assert_eq!(unknown_act.build_spell_id, None);
}

#[test]
fn npc_wg_demolisher_engineer_select_control_arms_and_cap_match_cpp() {
    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    wg.start_battle_like_cpp();
    let pos = Position::new(4300.0, 2400.0, 390.0, 0.0);
    let mk_arms = |id, x, alive| WgControlArmsCandidateLikeCpp {
        guid: ObjectGuid::create_creature_like_cpp(
            1,
            WG_MAP_ID_LIKE_CPP,
            NPC_WG_CONTROL_ARMS_LIKE_CPP,
            id,
        ),
        entry: NPC_WG_CONTROL_ARMS_LIKE_CPP,
        position: Position::new(x, 2400.0, 390.0, 0.0),
        is_alive: alive,
    };
    let arms_near = mk_arms(2, 4310.0, true);
    let arms_far = mk_arms(3, 4340.0, true); // 40y > 30y
    let arms = [mk_arms(1, 4302.0, false), arms_far, arms_near];

    let ok = npc_wg_demolisher_engineer_gossip_select_like_cpp(
        Some(&wg),
        &eng_sel(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            pos,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            0,
            BgTeamLikeCpp::Horde,
            WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP,
            &arms,
        ),
    );
    assert_eq!(
        ok.activate_control_arms,
        Some((arms_near.guid, WG_SPELL_ACTIVATE_CONTROL_ARMS_LIKE_CPP))
    );

    let out_of_range = npc_wg_demolisher_engineer_gossip_select_like_cpp(
        Some(&wg),
        &eng_sel(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            pos,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            0,
            BgTeamLikeCpp::Horde,
            WG_GOSSIP_ACTION_BUILD_DEMOLISHER_LIKE_CPP,
            &[arms_far],
        ),
    );
    assert_eq!(out_of_range.activate_control_arms, None);

    let capped = npc_wg_demolisher_engineer_gossip_select_like_cpp(
        Some(&wg),
        &eng_sel(
            NPC_WG_GOBLIN_MECHANIC_LIKE_CPP,
            pos,
            Some(WgWorkshopLikeCpp::EastsparkSe),
            8,
            BgTeamLikeCpp::Horde,
            WG_GOSSIP_ACTION_BUILD_CATAPULT_LIKE_CPP,
            &arms,
        ),
    );
    assert!(!capped.can_build && capped.build_spell_id.is_none());
    assert_eq!(capped.activate_control_arms, None);
}

#[test]
fn go_wg_vehicle_teleporter_faction_and_horde_proximity_match_cpp() {
    assert!(!go_wg_vehicle_teleporter_on_gossip_hello_like_cpp());
    assert!(go_wg_vehicle_teleporter_is_friendly_like_cpp(
        WG_FACTION_HORDE_GENERIC_LIKE_CPP,
        WG_TEAM_FACTION_HORDE_LIKE_CPP
    ));
    assert!(go_wg_vehicle_teleporter_is_friendly_like_cpp(
        WG_FACTION_ALLIANCE_GENERIC_LIKE_CPP,
        WG_TEAM_FACTION_ALLIANCE_LIKE_CPP
    ));
    assert!(!go_wg_vehicle_teleporter_is_friendly_like_cpp(
        WG_FACTION_HORDE_GENERIC_LIKE_CPP,
        WG_TEAM_FACTION_ALLIANCE_LIKE_CPP
    ));
    assert!(!go_wg_vehicle_teleporter_is_friendly_like_cpp(
        WG_FACTION_ALLIANCE_GENERIC_LIKE_CPP,
        WG_TEAM_FACTION_HORDE_LIKE_CPP
    ));

    let go_pos = Position::new(5314.515, 2703.687, 408.55, -0.89);
    let pass_h = WgTeleporterPassengerLikeCpp {
        guid: ObjectGuid::create_player(1, 201),
        faction: WG_TEAM_FACTION_HORDE_LIKE_CPP,
    };
    let pass_a = WgTeleporterPassengerLikeCpp {
        guid: ObjectGuid::create_player(1, 202),
        faction: WG_TEAM_FACTION_ALLIANCE_LIKE_CPP,
    };

    let valid_cat = veh(
        10,
        NPC_WG_CATAPULT_LIKE_CPP,
        Position::new(5315.5, 2703.687, 408.55, 1.25),
        Some(pass_h),
    );
    let mut cd_demo = veh(
        11,
        NPC_WG_DEMOLISHER_LIKE_CPP,
        Position::new(5314.0, 2703.687, 408.55, 0.5),
        Some(pass_h),
    );
    cd_demo.has_vehicle_teleport_aura = true;
    let enemy_siege = veh(
        12,
        NPC_WG_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
        Position::new(5314.0, 2703.687, 408.55, 0.5),
        Some(pass_a),
    );
    let far_siege = veh(
        13,
        NPC_WG_SIEGE_ENGINE_HORDE_LIKE_CPP,
        Position::new(5318.0, 2703.687, 408.55, 2.0), // > 3.0y
        Some(pass_h),
    );
    let mut dead_cat = veh(
        14,
        NPC_WG_CATAPULT_LIKE_CPP,
        Position::new(5314.6, 2703.687, 408.55, 0.0),
        Some(pass_h),
    );
    dead_cat.is_alive = false;
    let cands = [valid_cat, cd_demo, enemy_siege, far_siege, dead_cat];

    let mut st = WgTeleporterStateLikeCpp::default();
    assert!(
        st.update_ai_like_cpp(999, go_pos, WG_FACTION_HORDE_GENERIC_LIKE_CPP, &cands)
            .is_empty()
    );
    assert_eq!(st.check_timer_ms, 999);

    let acts = st.update_ai_like_cpp(50, go_pos, WG_FACTION_HORDE_GENERIC_LIKE_CPP, &cands);
    assert_eq!(st.check_timer_ms, 0);
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0].vehicle_guid, valid_cat.guid);
    assert_eq!(acts[0].summoner_passenger_guid, pass_h.guid);
    assert_eq!(acts[0].spell_id, WG_SPELL_VEHICLE_TELEPORT_LIKE_CPP);
    assert_eq!(
        acts[0].trigger_despawn_ms,
        WG_TELEPORTER_TRIGGER_DESPAWN_MS_LIKE_CPP
    );
    assert!(acts[0].triggered_cast);
    assert_pos_near(
        acts[0].trigger_spawn_pos,
        Position::new(
            go_pos.x - 60.0,
            go_pos.y,
            go_pos.z + 1.0,
            valid_cat.position.orientation,
        ),
    );
}

#[test]
fn go_wg_vehicle_teleporter_alliance_kit_and_seat_guards_match_cpp() {
    let go_pos = Position::new(5316.252, 2977.042, 408.538, -0.82);
    let pass_a = WgTeleporterPassengerLikeCpp {
        guid: ObjectGuid::create_player(1, 205),
        faction: WG_TEAM_FACTION_ALLIANCE_LIKE_CPP,
    };
    let ok_siege = veh(
        20,
        NPC_WG_SIEGE_ENGINE_ALLIANCE_LIKE_CPP,
        Position::new(5316.0, 2977.0, 408.538, 0.75),
        Some(pass_a),
    );
    let mut no_kit = ok_siege;
    no_kit.has_vehicle_kit = false;
    let empty_seat = veh(
        21,
        NPC_WG_DEMOLISHER_LIKE_CPP,
        Position::new(5316.0, 2977.0, 408.538, 0.0),
        None,
    );

    let mut st = WgTeleporterStateLikeCpp::default();
    assert!(
        st.update_ai_like_cpp(
            1_000,
            go_pos,
            WG_FACTION_ALLIANCE_GENERIC_LIKE_CPP,
            &[no_kit, empty_seat],
        )
        .is_empty()
    );
    let ok = st.update_ai_like_cpp(
        1_000,
        go_pos,
        WG_FACTION_ALLIANCE_GENERIC_LIKE_CPP,
        &[ok_siege],
    );
    assert_eq!(ok.len(), 1);
    assert_eq!(ok[0].vehicle_guid, ok_siege.guid);
    assert_eq!(ok[0].summoner_passenger_guid, pass_a.guid);
}

#[test]
fn achievement_didnt_stand_a_chance_and_faction_conditions_match_cpp() {
    let ach = |veh_id, target| {
        achievement_wg_didnt_stand_a_chance_on_check_like_cpp(&WgDidntStandCtxLikeCpp {
            source_vehicle_id: veh_id,
            target,
        })
    };
    let mounted = Some(WgDidntStandVictimLikeCpp {
        is_player: true,
        is_mounted: true,
    });
    assert!(ach(Some(WG_VEHICLE_ID_TOWER_CANNON_LIKE_CPP), mounted));
    assert!(!ach(Some(WG_VEHICLE_ID_TOWER_CANNON_LIKE_CPP), None));
    assert!(!ach(
        Some(WG_VEHICLE_ID_TOWER_CANNON_LIKE_CPP),
        Some(WgDidntStandVictimLikeCpp {
            is_player: false,
            is_mounted: true,
        })
    ));
    assert!(!ach(
        Some(WG_VEHICLE_ID_TOWER_CANNON_LIKE_CPP),
        Some(WgDidntStandVictimLikeCpp {
            is_player: true,
            is_mounted: false,
        })
    ));
    assert!(!ach(None, mounted));
    assert!(!ach(Some(247), mounted));

    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Horde);
    let h_ctx = WgConditionCtxLikeCpp::for_northrend_like_cpp(&wg);
    assert!(condition_is_wintergrasp_horde_on_check_like_cpp(&h_ctx));
    assert!(!condition_is_wintergrasp_alliance_on_check_like_cpp(&h_ctx));

    let disabled = WgConditionCtxLikeCpp {
        wintergrasp_enabled: false,
        ..h_ctx.clone()
    };
    assert!(!condition_is_wintergrasp_horde_on_check_like_cpp(&disabled));
    assert!(!condition_is_wintergrasp_alliance_on_check_like_cpp(
        &disabled
    ));
    assert!(!condition_is_wintergrasp_horde_on_check_like_cpp(
        &WgConditionCtxLikeCpp {
            condition_map_id: None,
            ..h_ctx.clone()
        }
    ));
    assert!(!condition_is_wintergrasp_horde_on_check_like_cpp(
        &WgConditionCtxLikeCpp {
            condition_map_id: Some(0),
            ..h_ctx.clone()
        }
    ));
    assert!(!condition_is_wintergrasp_horde_on_check_like_cpp(
        &WgConditionCtxLikeCpp {
            wintergrasp: None,
            ..h_ctx
        }
    ));

    wg.start_battle_like_cpp();
    assert!(wg.breach_vault_gate_like_cpp());
    assert!(
        wg.activate_titan_relic_like_cpp(BgTeamLikeCpp::Alliance)
            .is_ok()
    );
    let a_ctx = WgConditionCtxLikeCpp::for_northrend_like_cpp(&wg);
    assert!(!condition_is_wintergrasp_horde_on_check_like_cpp(&a_ctx));
    assert!(condition_is_wintergrasp_alliance_on_check_like_cpp(&a_ctx));
}
