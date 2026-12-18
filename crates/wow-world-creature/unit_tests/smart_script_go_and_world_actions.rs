// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;
use wow_entities::{Creature, Item, Player, PlayerInventoryItem};
use wow_map::MapManager;

fn setup_map_with_creature_and_go() -> (MapManager, ObjectGuid, ObjectGuid) {
    let mut manager = MapManager::new(300_000, 10);
    let creature_guid = ObjectGuid::create_creature_like_cpp(1, 0, 1001, 501);
    let go_guid = ObjectGuid::create_gameobject_like_cpp(1, 0, 2001, 601);

    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(creature_guid);
    creature.unit_mut().world_mut().object_mut().set_entry(1001);
    creature.unit_mut().world_mut().set_map(0, 0).expect("map");
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 20.0, 5.0, 0.0));
    creature.unit_mut().set_max_health(1000);
    creature.unit_mut().set_health(1000);

    let mut go = GameObject::new();
    go.world_mut().object_mut().create(go_guid);
    go.world_mut().object_mut().set_entry(2001);
    go.world_mut().set_map(0, 0).expect("map");
    go.world_mut()
        .relocate(Position::new(12.0, 20.0, 5.0, 0.0));
    go.set_go_state(GoState::Ready);
    go.set_loot_state(LootState::Ready, None);

    let entry = manager.create_world_map(0, 0);
    entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_creature(creature).expect("creature"),
        )
        .expect("add creature");
    entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_game_object(go).expect("go"),
        )
        .expect("add go");
    (manager, creature_guid, go_guid)
}

#[test]
fn activate_reset_and_summon_go_mutate_canonical_map_like_cpp() {
    let (mut manager, creature_guid, go_guid) = setup_map_with_creature_and_go();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();

    // 1. ActivateGObject by ClosestGameObject target.
    let target = SmartTargetSpec {
        target_type: SmartTargetType::ClosestGameObject,
        params: [2001, 20, 0, 0],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::ActivateGObject { target: target.clone() },
            &[],
            300.0,
            &mut Vec::new(),
            &mut summary,
        )
        .is_none()
    );
    {
        let map = manager.find_map(0, 0).expect("map").map();
        let go = map.get_typed_game_object(go_guid).expect("go");
        assert_eq!(go.data().state, GoState::Active as i8);
        assert_eq!(go.loot_state(), LootState::Activated);
    }

    // 2. ResetGObject restores Ready + JustDeactivated.
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::ResetGObject { target },
            &[],
            300.0,
            &mut Vec::new(),
            &mut summary,
        )
        .is_none()
    );
    {
        let map = manager.find_map(0, 0).expect("map").map();
        let go = map.get_typed_game_object(go_guid).expect("go");
        assert_eq!(go.data().state, GoState::Ready as i8);
        assert_eq!(go.loot_state(), LootState::JustDeactivated);
    }

    // 3. SummonGo spawns a new GameObject on the canonical map.
    let summon_target = SmartTargetSpec {
        target_type: SmartTargetType::Position,
        params: [0; 4],
        position: Position::new(15.0, 22.0, 5.0, 1.5),
        invoker: None,
        stored: Vec::new(),
    };
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::SummonGo {
                entry: 2002,
                despawn_secs: 30,
                target: summon_target,
            },
            &[],
            300.0,
            &mut Vec::new(),
            &mut summary,
        )
        .is_none()
    );
    let nearby = manager
        .find_map(0, 0)
        .expect("map")
        .map()
        .nearby_cell_guids_like_cpp(15.0, 22.0, 5.0);
    assert!(
        nearby.grid.gameobjects.iter().any(|&g| {
            manager
                .find_map(0, 0)
                .expect("map")
                .map()
                .get_typed_game_object(g)
                .is_some_and(|go| go.world().object().entry() == 2002)
        }),
        "summoned GameObject 2002 must exist on canonical map"
    );
}

#[test]
fn set_inst_data_teleport_offer_quest_and_remove_item_execute_cleanly() {
    let (mut manager, creature_guid, _) = setup_map_with_creature_and_go();
    let player_guid = ObjectGuid::create_player(1, 777);
    let item_guid = ObjectGuid::create_item(1, 9001);
    let mut player = Player::new(None, false);
    player.unit_mut().world_mut().object_mut().create(player_guid);
    player.unit_mut().world_mut().set_map(0, 0).expect("map");
    player
        .unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 20.0, 5.0, 0.0));
    let mut item = Item::new(0);
    item.object_mut().create(item_guid);
    item.object_mut().set_entry(40001);
    item.set_count(5);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_object_like_cpp(item);
    player
        .inventory_runtime_mut_like_cpp()
        .store_item_in_slot_like_cpp(
            23,
            PlayerInventoryItem {
                guid: item_guid,
                entry_id: 40001,
                db_guid: 9001,
                inventory_type: None,
            },
        );
    manager
        .find_map_mut(0, 0)
        .expect("map")
        .map_mut()
        .add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_player(player).expect("player"),
        )
        .expect("add player");

    let invoker_target = SmartTargetSpec {
        target_type: SmartTargetType::ActionInvoker,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: Some(player_guid),
        stored: Vec::new(),
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();

    // SetInstData emits structured event.
    execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        533,
        42,
        creature_guid,
        SmartActionOutput::SetInstData {
            field: 2,
            data: 3,
            is_boss_state: true,
        },
        &[],
        300.0,
        &mut Vec::new(),
        &mut summary,
    );
    assert_eq!(summary.instance_data_events.len(), 1);
    assert!(summary.instance_data_events[0].is_boss_state);
    assert_eq!(summary.instance_data_events[0].field, 2);
    assert_eq!(summary.instance_data_events[0].data, 3);

    // OfferQuest direct_add adds quest directly; dialog queues pending action.
    execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::OfferQuest {
            quest_id: 12001,
            direct_add: true,
            target: invoker_target.clone(),
        },
        &[],
        300.0,
        &mut Vec::new(),
        &mut summary,
    );
    execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::OfferQuest {
            quest_id: 12002,
            direct_add: false,
            target: invoker_target.clone(),
        },
        &[],
        300.0,
        &mut Vec::new(),
        &mut summary,
    );
    assert_eq!(
        manager
            .find_map(0, 0)
            .expect("map")
            .map()
            .get_typed_player(player_guid)
            .expect("player")
            .gameplay_state()
            .quests
            .status_like_cpp(12001)
            .map(|r| r.status),
        Some(QUEST_STATUS_INCOMPLETE_LIKE_CPP)
    );
    assert_eq!(summary.pending_player_actions.len(), 1);

    // RemoveItem decrements stack from 5 -> 2.
    execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::RemoveItem {
            item_id: 40001,
            count: 3,
            target: invoker_target.clone(),
        },
        &[],
        300.0,
        &mut Vec::new(),
        &mut summary,
    );
    assert_eq!(
        manager
            .find_map(0, 0)
            .expect("map")
            .map()
            .get_typed_player(player_guid)
            .expect("player")
            .inventory_runtime_like_cpp()
            .item_objects()
            .get(&item_guid)
            .map(|i| i.count()),
        Some(2)
    );

    // Same-map Teleport relocates player and emits PendingTeleport.
    let dest = Position::new(50.0, 60.0, 7.0, 1.0);
    execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::Teleport {
            map_id: 0,
            position: dest,
            target: invoker_target,
        },
        &[],
        300.0,
        &mut Vec::new(),
        &mut summary,
    );
    let pos = manager
        .find_map(0, 0)
        .expect("map")
        .map()
        .get_typed_player(player_guid)
        .expect("player")
        .unit()
        .world()
        .position();
    assert!((pos.x - 50.0).abs() < 0.001 && (pos.y - 60.0).abs() < 0.001);
    assert_eq!(summary.pending_teleports.len(), 1);
    assert!(summary.pending_teleports[0].same_map);
}

#[test]
fn go_set_loot_state_and_go_state_mutate_canonical_map_like_cpp() {
    let (mut manager, creature_guid, go_guid) = setup_map_with_creature_and_go();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let target = SmartTargetSpec {
        target_type: SmartTargetType::ClosestGameObject,
        params: [2001, 20, 0, 0],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };

    for (raw, expected) in [
        (2, LootState::Activated),
        (3, LootState::JustDeactivated),
        (0, LootState::NotReady),
        (1, LootState::Ready),
    ] {
        let _ = execute_go_and_player_smart_action_like_cpp(
            &mut manager, 0, 0, creature_guid,
            SmartActionOutput::GoSetLootState { state: raw, target: target.clone() },
            &[], 300.0, &mut Vec::new(), &mut summary,
        );
        let go = manager.find_map(0, 0).unwrap().map().get_typed_game_object(go_guid).unwrap();
        assert_eq!(go.loot_state(), expected);
    }
    // Invalid loot state is ignored without mutating.
    let before = summary.state_mutations;
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::GoSetLootState { state: 99, target: target.clone() },
        &[], 300.0, &mut Vec::new(), &mut summary,
    );
    assert_eq!(summary.state_mutations, before);

    for (raw, expected) in [
        (0, GoState::Active),
        (2, GoState::Destroyed),
        (1, GoState::Ready),
    ] {
        let _ = execute_go_and_player_smart_action_like_cpp(
            &mut manager, 0, 0, creature_guid,
            SmartActionOutput::GoSetGoState { state: raw, target: target.clone() },
            &[], 300.0, &mut Vec::new(), &mut summary,
        );
        let go = manager.find_map(0, 0).unwrap().map().get_typed_game_object(go_guid).unwrap();
        assert_eq!(go.data().state, expected as i8);
    }
    // Invalid GO state is ignored without mutating.
    let before = summary.state_mutations;
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::GoSetGoState { state: 99, target },
        &[], 300.0, &mut Vec::new(), &mut summary,
    );
    assert_eq!(summary.state_mutations, before);
}

#[test]
fn p2_77_six_actions_mutate_temp_go_speed_phase_weather_and_emit_safe_packets() {
    let (mut manager, creature_guid, go_guid) = setup_map_with_creature_and_go();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let mut deliveries = Vec::new();
    let self_target = SmartTargetSpec {
        target_type: SmartTargetType::Self_,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };
    let go_target = SmartTargetSpec {
        target_type: SmartTargetType::ClosestGameObject,
        params: [2001, 20, 0, 0],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };

    // 1. EnableTempGObj skips spawned-by-default GOs, then enables a temp GO setting both fields.
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_game_object_mut(go_guid)
        .unwrap()
        .set_spawned_by_default(true);
    let m0 = summary.state_mutations;
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::EnableTempGObj { duration: 45, target: go_target.clone() },
        &[], 300.0, &mut deliveries, &mut summary,
    );
    assert_eq!(summary.state_mutations, m0);

    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .get_typed_game_object_mut(go_guid)
        .unwrap()
        .set_spawned_by_default(false);
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::EnableTempGObj { duration: 45, target: go_target.clone() },
        &[], 300.0, &mut deliveries, &mut summary,
    );
    assert_eq!(summary.state_mutations, m0 + 1);
    {
        let go = manager.find_map(0, 0).unwrap().map().get_typed_game_object(go_guid).unwrap();
        assert_eq!(go.respawn_delay_time(), 45);
        assert!(go.respawn_time() > 0);
    }

    // 2. SetMovementSpeed divides by BASE_MOVE_SPEED[idx] and clamps at 0.01 (`Unit.cpp:8455`).
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::SetMovementSpeed { move_type: 1, speed: BASE_MOVE_SPEED[1] * 2.0, target: self_target.clone() },
        &[], 300.0, &mut deliveries, &mut summary,
    );
    let rate = manager
        .find_map(0, 0).unwrap().map()
        .get_typed_creature(creature_guid).unwrap()
        .unit().speed_rate_at_like_cpp(1).unwrap();
    assert!((rate - 2.0).abs() < 1e-4, "rate={rate}");
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::SetMovementSpeed { move_type: 1, speed: 0.0, target: self_target.clone() },
        &[], 300.0, &mut deliveries, &mut summary,
    );
    let min_rate = manager
        .find_map(0, 0).unwrap().map()
        .get_typed_creature(creature_guid).unwrap()
        .unit().speed_rate_at_like_cpp(1).unwrap();
    assert!((min_rate - 0.01).abs() < 1e-4, "min_rate={min_rate}");

    // 3. SetIngamePhaseId adds/removes phase on creature and gameobject.
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::SetIngamePhaseId { phase_id: 170, apply: true, target: self_target.clone() },
        &[], 300.0, &mut deliveries, &mut summary,
    );
    assert!(manager.find_map(0, 0).unwrap().map().get_typed_creature(creature_guid).unwrap().unit().world().phase_shift().has_phase_like_cpp(170));
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::SetIngamePhaseId { phase_id: 170, apply: false, target: self_target.clone() },
        &[], 300.0, &mut deliveries, &mut summary,
    );
    assert!(!manager.find_map(0, 0).unwrap().map().get_typed_creature(creature_guid).unwrap().unit().world().phase_shift().has_phase_like_cpp(170));
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::SetIngamePhaseId { phase_id: 171, apply: true, target: go_target },
        &[], 300.0, &mut deliveries, &mut summary,
    );
    assert!(manager.find_map(0, 0).unwrap().map().get_typed_game_object(go_guid).unwrap().world().phase_shift().has_phase_like_cpp(171));

    // 4. OverrideWeather records zone weather on Map; PlayMovie & PlaySpellVisualKit consume cleanly.
    let m_w = summary.state_mutations;
    assert!(execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::OverrideWeather { zone_id: 12, weather_id: 3, intensity: 1.0 },
        &[], 300.0, &mut deliveries, &mut summary,
    ).is_none());
    assert_eq!(summary.state_mutations, m_w + 1);
    assert!(execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::PlayMovie { movie_id: 14, target: self_target.clone() },
        &[], 300.0, &mut deliveries, &mut summary,
    ).is_none());
    assert!(execute_go_and_player_smart_action_like_cpp(
        &mut manager, 0, 0, creature_guid,
        SmartActionOutput::PlaySpellVisualKit { kit_id: 1234, kit_type: 0, duration: 0, target: self_target },
        &[], 300.0, &mut deliveries, &mut summary,
    ).is_none());
    assert!(deliveries.is_empty());
}
