// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for Wave P2.251 `zone_wintergrasp.cpp` registration table,
//! `npc_wg_queue`, and `npc_wg_spirit_guide` (scripts #1–#2).

use std::collections::HashSet;

use wow_data::{MapEntry, MapStore, WorldSafeLocRow};

use super::*;
use crate::WINTERGRASP_NON_SPELL_SCRIPT_NAMES as REEXPORTED_WG_SCRIPT_NAMES;
use crate::wintergrasp::WgTowerLikeCpp;

const DALARAN_ZONE: u32 = 4_395;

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

fn northrend_safe_locs(rows: impl IntoIterator<Item = WorldSafeLocRow>) -> WorldSafeLocStore {
    let maps = MapStore::from_entries([MapEntry {
        id: u32::from(WG_MAP_ID_LIKE_CPP),
        instance_type: 0,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]);
    WorldSafeLocStore::from_rows_like_cpp(rows, &maps).0
}

#[test]
fn script_names_exact_set_order_and_kinds_match_cpp() {
    use WgNonSpellScriptKindLikeCpp as K;

    let expected = [
        "npc_wg_queue",
        "npc_wg_spirit_guide",
        "npc_wg_demolisher_engineer",
        "go_wg_vehicle_teleporter",
        "achievement_wg_didnt_stand_a_chance",
        "condition_is_wintergrasp_horde",
        "condition_is_wintergrasp_alliance",
    ];
    assert_eq!(WINTERGRASP_NON_SPELL_SCRIPT_NAMES, expected);
    assert_eq!(REEXPORTED_WG_SCRIPT_NAMES, expected);
    let unique: HashSet<&str> = expected.into_iter().collect();
    assert_eq!(unique.len(), 7);

    for (name, kind) in [
        ("npc_wg_queue", Some(K::Creature)),
        ("npc_wg_spirit_guide", Some(K::Creature)),
        ("npc_wg_demolisher_engineer", Some(K::Creature)),
        ("go_wg_vehicle_teleporter", Some(K::GameObject)),
        (
            "achievement_wg_didnt_stand_a_chance",
            Some(K::AchievementCriteria),
        ),
        ("condition_is_wintergrasp_horde", Some(K::Condition)),
        ("condition_is_wintergrasp_alliance", Some(K::Condition)),
        ("spell_wintergrasp_force_building", None),
    ] {
        assert_eq!(wg_non_spell_script_kind_like_cpp(name), kind);
    }
}

#[test]
fn npc_wg_queue_ai_and_gossip_hello_match_cpp() {
    let mut ai = WgQueueAiStateLikeCpp::default();
    assert_eq!(
        ai.update_ai_like_cpp(500),
        Some(WG_SPELL_FROST_ARMOR_LIKE_CPP)
    );
    assert_eq!(
        ai.frost_armor_timer_ms,
        WG_QUEUE_FROST_ARMOR_INTERVAL_MS_LIKE_CPP
    );
    assert_eq!(ai.update_ai_like_cpp(179_999), None);
    assert_eq!(
        ai.update_ai_like_cpp(1),
        Some(WG_SPELL_FROST_ARMOR_LIKE_CPP)
    );
    ai.reset_like_cpp();
    assert_eq!(ai.frost_armor_timer_ms, 0);

    let ctx = |qg, now| WgQueueHelloCtxLikeCpp {
        creature_is_quest_giver: qg,
        game_time_secs: now,
    };
    let no_wg = npc_wg_queue_gossip_hello_like_cpp(None, &ctx(true, 1_000));
    assert!(no_wg.prepare_quest_menu && no_wg.gossip_options.is_empty());
    assert_eq!(no_wg.send_gossip_text_id, None);
    assert_eq!(no_wg.world_state_update, None);

    let mut wg_h = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Horde);
    wg_h.timer_ms = 900_000;
    let h_nowar = npc_wg_queue_gossip_hello_like_cpp(Some(&wg_h), &ctx(false, 10_000));
    assert_eq!(
        h_nowar.send_gossip_text_id,
        Some(WG_NPCQUEUE_TEXT_H_NOWAR_LIKE_CPP)
    );
    assert!(h_nowar.gossip_options.is_empty());
    assert_eq!(
        h_nowar.world_state_update,
        Some((WG_WS_TIME_NEXT_BATTLE_LIKE_CPP, 10_900))
    );

    wg_h.timer_ms = 899_000;
    let h_q = npc_wg_queue_gossip_hello_like_cpp(Some(&wg_h), &ctx(false, 10_000));
    assert_eq!(
        h_q.send_gossip_text_id,
        Some(WG_NPCQUEUE_TEXT_H_QUEUE_LIKE_CPP)
    );
    assert_eq!(h_q.gossip_options.len(), 1);
    assert_eq!(
        h_q.gossip_options[0].text_id,
        Some(WG_NPCQUEUE_TEXTOPTION_JOIN_LIKE_CPP)
    );
    assert_eq!(
        h_q.gossip_options[0].action,
        WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP
    );

    wg_h.start_battle_like_cpp();
    let h_war = npc_wg_queue_gossip_hello_like_cpp(Some(&wg_h), &ctx(true, 20_000));
    assert_eq!(
        h_war.send_gossip_text_id,
        Some(WG_NPCQUEUE_TEXT_H_WAR_LIKE_CPP)
    );
    assert_eq!(h_war.world_state_update, None);
    assert_eq!(h_war.gossip_options.len(), 1);

    let mut wg_a = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    wg_a.timer_ms = 1_200_000;
    assert_eq!(
        npc_wg_queue_gossip_hello_like_cpp(Some(&wg_a), &ctx(false, 0)).send_gossip_text_id,
        Some(WG_NPCQUEUE_TEXT_A_NOWAR_LIKE_CPP)
    );
    wg_a.timer_ms = 600_000;
    assert_eq!(
        npc_wg_queue_gossip_hello_like_cpp(Some(&wg_a), &ctx(false, 0)).send_gossip_text_id,
        Some(WG_NPCQUEUE_TEXT_A_QUEUE_LIKE_CPP)
    );
    wg_a.start_battle_like_cpp();
    assert_eq!(
        npc_wg_queue_gossip_hello_like_cpp(Some(&wg_a), &ctx(false, 0)).send_gossip_text_id,
        Some(WG_NPCQUEUE_TEXT_A_WAR_LIKE_CPP)
    );
}

#[test]
fn npc_wg_queue_select_peacetime_guards_match_cpp() {
    use WgQueueActionLikeCpp as Act;
    use WgQueueRejectLikeCpp as Rej;

    let p = ObjectGuid::create_player(1, 101);
    let mut ctx = WgQueueSelectCtxLikeCpp::new_like_cpp(p, BgTeamLikeCpp::Horde, 80, DALARAN_ZONE);

    let no_bf = npc_wg_queue_gossip_select_like_cpp(None, &ctx);
    assert!(no_bf.close_gossip_menu && no_bf.action == Act::Rejected(Rej::NoBattlefield));

    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    wg.timer_ms = 900_000;
    assert_eq!(
        npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &ctx).action,
        Act::Rejected(Rej::QueueWindowClosed)
    );

    wg.timer_ms = 300_000;
    assert_eq!(
        npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &ctx).action,
        Act::JoinedQueue
    );

    ctx.queue_status = WgPlayerQueueStatusLikeCpp::InQueue;
    assert_eq!(
        npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &ctx).action,
        Act::Rejected(Rej::AlreadyInQueue)
    );

    ctx.queue_status = WgPlayerQueueStatusLikeCpp::NotEnrolled;
    ctx.min_players_per_team = 10;
    ctx.team_queued_count = 11;
    ctx.other_team_queued_count = 4;
    assert_eq!(
        npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &ctx).action,
        Act::Rejected(Rej::QueueImbalanced)
    );
}

#[test]
fn npc_wg_queue_select_wartime_teleports_and_guards_match_cpp() {
    use WgQueueActionLikeCpp as Act;
    use WgQueueRejectLikeCpp as Rej;

    let p_h = ObjectGuid::create_player(1, 111);
    let p_a = ObjectGuid::create_player(1, 112);
    let p_h2 = ObjectGuid::create_player(1, 113);
    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    wg.start_battle_like_cpp();
    let _ = wg.destroy_tower_like_cpp(WgTowerLikeCpp::SouthWest);

    let mut c_fl =
        WgQueueSelectCtxLikeCpp::new_like_cpp(p_h, BgTeamLikeCpp::Horde, 80, DALARAN_ZONE);
    c_fl.player_in_flight = true;
    assert_eq!(
        npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &c_fl).action,
        Act::Rejected(Rej::InFlight)
    );

    let mut c_bg =
        WgQueueSelectCtxLikeCpp::new_like_cpp(p_h, BgTeamLikeCpp::Horde, 80, DALARAN_ZONE);
    c_bg.player_in_arena_or_bg = true;
    let out_bg = npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &c_bg);
    assert!(out_bg.remove_from_queue && out_bg.action == Act::Rejected(Rej::InArenaOrBattleground));

    let c_low = WgQueueSelectCtxLikeCpp::new_like_cpp(p_h, BgTeamLikeCpp::Horde, 76, DALARAN_ZONE);
    let out_low = npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &c_low);
    assert!(out_low.schedule_kick_out && out_low.action == Act::Rejected(Rej::BelowMinLevel));

    let c_h = WgQueueSelectCtxLikeCpp::new_like_cpp(p_h, BgTeamLikeCpp::Horde, 77, DALARAN_ZONE);
    let Act::JoinedWar {
        teleport_dest: Some(dest),
        recruit_spell_id,
        tower_control_stacks,
    } = npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &c_h).action
    else {
        panic!("expected Horde attacker JoinedWar");
    };
    assert_eq!(dest.map_id, u32::from(WG_MAP_ID_LIKE_CPP));
    assert_pos_near(
        dest.position,
        Position::new(5025.8574, 3674.629, 362.737_12, 4.135_169),
    );
    assert_eq!(
        (recruit_spell_id, tower_control_stacks),
        (WG_SPELL_RECRUIT_LIKE_CPP, 2)
    );
    assert!(wg.players_in_war[BgTeamLikeCpp::Horde.index()].contains(&p_h));

    assert_eq!(
        npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &c_h).action,
        Act::Rejected(Rej::AlreadyInWarOrInvited)
    );
    let mut c_full =
        WgQueueSelectCtxLikeCpp::new_like_cpp(p_h2, BgTeamLikeCpp::Horde, 80, DALARAN_ZONE);
    c_full.max_players_per_team = 1;
    assert_eq!(
        npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &c_full).action,
        Act::Rejected(Rej::TeamFull)
    );

    let c_a = WgQueueSelectCtxLikeCpp::new_like_cpp(
        p_a,
        BgTeamLikeCpp::Alliance,
        80,
        WG_ZONE_ID_LIKE_CPP,
    );
    assert_eq!(
        npc_wg_queue_gossip_select_like_cpp(Some(&mut wg), &c_a).action,
        Act::JoinedWar {
            teleport_dest: None,
            recruit_spell_id: WG_SPELL_RECRUIT_LIKE_CPP,
            tower_control_stacks: 1,
        }
    );
    assert_pos_near(
        wg_war_join_teleport_dest_like_cpp(BgTeamLikeCpp::Alliance, BgTeamLikeCpp::Alliance)
            .position,
        Position::new(5345.0, 2842.0, 410.0, 3.14),
    );
    assert_pos_near(
        wg_war_join_teleport_dest_like_cpp(BgTeamLikeCpp::Horde, BgTeamLikeCpp::Alliance).position,
        Position::new(5101.284, 2186.564, 373.549, 3.812),
    );
}

#[test]
fn npc_wg_spirit_guide_hello_filters_by_team_control_match_cpp() {
    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    fn hello(
        state: Option<&WintergraspStateLikeCpp>,
        team: BgTeamLikeCpp,
        qg: bool,
    ) -> WgGossipHelloOutcomeLikeCpp {
        npc_wg_spirit_guide_gossip_hello_like_cpp(
            state,
            &WgSpiritGuideHelloCtxLikeCpp {
                creature_is_quest_giver: qg,
                player_team: team,
                default_gossip_text_id: 14_000,
            },
        )
    }
    assert_eq!(
        hello(None, BgTeamLikeCpp::Horde, false).send_gossip_text_id,
        None
    );

    // Peacetime: Horde sees only Horde base GY.
    let peace_h = hello(Some(&wg), BgTeamLikeCpp::Horde, false);
    assert_eq!(peace_h.send_gossip_text_id, Some(14_000));
    assert_eq!(peace_h.gossip_options.len(), 1);
    assert_eq!(
        peace_h.gossip_options[0].text_id,
        Some(WG_GOSSIPTEXT_GY_HORDE_LIKE_CPP)
    );
    assert_eq!(
        peace_h.gossip_options[0].action,
        WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP + WgGraveyardIdLikeCpp::Horde as u32
    );

    // Battle start + NE capture: Horde gets SE, SW, Horde then NE flips to Horde.
    wg.start_battle_like_cpp();
    let war_h = hello(Some(&wg), BgTeamLikeCpp::Horde, true);
    assert!(war_h.prepare_quest_menu);
    let h_texts: Vec<u32> = war_h
        .gossip_options
        .iter()
        .filter_map(|o| o.text_id)
        .collect();
    assert_eq!(
        h_texts,
        vec![
            WG_GOSSIPTEXT_GY_SE_LIKE_CPP,
            WG_GOSSIPTEXT_GY_SW_LIKE_CPP,
            WG_GOSSIPTEXT_GY_HORDE_LIKE_CPP,
        ]
    );

    assert!(wg.capture_workshop_like_cpp(WgWorkshopLikeCpp::SunkenRingNe, BgTeamLikeCpp::Horde));
    assert_eq!(
        wg_graveyard_control_team_like_cpp(&wg, WgGraveyardIdLikeCpp::WorkshopNe),
        BgTeamLikeCpp::Horde
    );
    let a_texts: Vec<u32> = hello(Some(&wg), BgTeamLikeCpp::Alliance, false)
        .gossip_options
        .iter()
        .filter_map(|o| o.text_id)
        .collect();
    assert_eq!(
        a_texts,
        vec![
            WG_GOSSIPTEXT_GY_NW_LIKE_CPP,
            WG_GOSSIPTEXT_GY_KEEP_LIKE_CPP,
            WG_GOSSIPTEXT_GY_ALLIANCE_LIKE_CPP,
        ]
    );
}

#[test]
fn npc_wg_spirit_guide_select_teleports_and_guards_match_cpp() {
    let mut wg = WintergraspStateLikeCpp::new(BgTeamLikeCpp::Alliance);
    wg.start_battle_like_cpp();
    assert!(wg.capture_workshop_like_cpp(WgWorkshopLikeCpp::SunkenRingNe, BgTeamLikeCpp::Horde));

    let store = northrend_safe_locs([WorldSafeLocRow {
        id: 1_329,
        map_id: u32::from(WG_MAP_ID_LIKE_CPP),
        x: 5104.75,
        y: 2300.94,
        z: 368.579,
        facing_degrees: 42.0,
    }]);
    let ne_act = WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP + WgGraveyardIdLikeCpp::WorkshopNe as u32;
    let keep_act = WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP + WgGraveyardIdLikeCpp::Keep as u32;

    let ok = npc_wg_spirit_guide_gossip_select_like_cpp(
        Some(&wg),
        BgTeamLikeCpp::Horde,
        ne_act,
        Some(&store),
    );
    assert!(ok.close_gossip_menu);
    let dest = ok.teleport_dest.expect("friendly NE GY");
    assert_eq!(dest.map_id, u32::from(WG_MAP_ID_LIKE_CPP));
    assert_pos_near(
        dest.position,
        Position::new(5104.75, 2300.94, 368.579, 42.0_f32.to_radians()),
    );

    // Enemy GY, missing safe loc in store, underflow, out-of-range, and None wg all rejected.
    for (state, team, act, locs) in [
        (Some(&wg), BgTeamLikeCpp::Alliance, ne_act, Some(&store)),
        (Some(&wg), BgTeamLikeCpp::Alliance, keep_act, Some(&store)),
        (Some(&wg), BgTeamLikeCpp::Horde, 999, None),
        (
            Some(&wg),
            BgTeamLikeCpp::Horde,
            WG_GOSSIP_ACTION_INFO_DEF_LIKE_CPP + 7,
            None,
        ),
        (None, BgTeamLikeCpp::Horde, ne_act, None),
    ] {
        let out = npc_wg_spirit_guide_gossip_select_like_cpp(state, team, act, locs);
        assert!(out.close_gossip_menu && out.teleport_dest.is_none());
    }
}
