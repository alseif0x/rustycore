// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;
use wow_entities::{BASE_MOVE_SPEED, Creature, Item, Player, PlayerInventoryItem};
use wow_map::{MapManager, SpawnObjectType};

fn setup_map_with_creature_and_go() -> (MapManager, ObjectGuid, ObjectGuid) {
    let mut manager = MapManager::new(300_000, 10);
    let creature_guid = ObjectGuid::create_creature_like_cpp(1, 0, 1001, 501);
    let go_guid = ObjectGuid::create_gameobject_like_cpp(1, 0, 2001, 601);

    let mut creature = Creature::new(false);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(creature_guid);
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
    go.world_mut().relocate(Position::new(12.0, 20.0, 5.0, 0.0));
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
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).expect("go"))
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
            SmartActionOutput::ActivateGObject {
                target: target.clone()
            },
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
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(player_guid);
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
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).expect("player"))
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
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::GoSetLootState {
                state: raw,
                target: target.clone(),
            },
            &[],
            300.0,
            &mut Vec::new(),
            &mut summary,
        );
        let go = manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap();
        assert_eq!(go.loot_state(), expected);
    }
    // Invalid loot state is ignored without mutating.
    let before = summary.state_mutations;
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::GoSetLootState {
            state: 99,
            target: target.clone(),
        },
        &[],
        300.0,
        &mut Vec::new(),
        &mut summary,
    );
    assert_eq!(summary.state_mutations, before);

    for (raw, expected) in [
        (0, GoState::Active),
        (2, GoState::Destroyed),
        (1, GoState::Ready),
    ] {
        let _ = execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::GoSetGoState {
                state: raw,
                target: target.clone(),
            },
            &[],
            300.0,
            &mut Vec::new(),
            &mut summary,
        );
        let go = manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap();
        assert_eq!(go.data().state, expected as i8);
    }
    // Invalid GO state is ignored without mutating.
    let before = summary.state_mutations;
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::GoSetGoState { state: 99, target },
        &[],
        300.0,
        &mut Vec::new(),
        &mut summary,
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
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::EnableTempGObj {
            duration: 45,
            target: go_target.clone(),
        },
        &[],
        300.0,
        &mut deliveries,
        &mut summary,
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
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::EnableTempGObj {
            duration: 45,
            target: go_target.clone(),
        },
        &[],
        300.0,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.state_mutations, m0 + 1);
    {
        let go = manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap();
        assert_eq!(go.respawn_delay_time(), 45);
        assert!(go.respawn_time() > 0);
    }

    // 2. SetMovementSpeed divides by BASE_MOVE_SPEED[idx] and clamps at 0.01 (`Unit.cpp:8455`).
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::SetMovementSpeed {
            move_type: 1,
            speed: BASE_MOVE_SPEED[1] * 2.0,
            target: self_target.clone(),
        },
        &[],
        300.0,
        &mut deliveries,
        &mut summary,
    );
    let rate = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(creature_guid)
        .unwrap()
        .unit()
        .speed_rate_at_like_cpp(1)
        .unwrap();
    assert!((rate - 2.0).abs() < 1e-4, "rate={rate}");
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::SetMovementSpeed {
            move_type: 1,
            speed: 0.0,
            target: self_target.clone(),
        },
        &[],
        300.0,
        &mut deliveries,
        &mut summary,
    );
    let min_rate = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(creature_guid)
        .unwrap()
        .unit()
        .speed_rate_at_like_cpp(1)
        .unwrap();
    assert!((min_rate - 0.01).abs() < 1e-4, "min_rate={min_rate}");

    // 3. SetIngamePhaseId adds/removes phase on creature and gameobject.
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::SetIngamePhaseId {
            phase_id: 170,
            apply: true,
            target: self_target.clone(),
        },
        &[],
        300.0,
        &mut deliveries,
        &mut summary,
    );
    assert!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .unit()
            .world()
            .phase_shift()
            .has_phase_like_cpp(170)
    );
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::SetIngamePhaseId {
            phase_id: 170,
            apply: false,
            target: self_target.clone(),
        },
        &[],
        300.0,
        &mut deliveries,
        &mut summary,
    );
    assert!(
        !manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .unit()
            .world()
            .phase_shift()
            .has_phase_like_cpp(170)
    );
    let _ = execute_go_and_player_smart_action_like_cpp(
        &mut manager,
        0,
        0,
        creature_guid,
        SmartActionOutput::SetIngamePhaseId {
            phase_id: 171,
            apply: true,
            target: go_target,
        },
        &[],
        300.0,
        &mut deliveries,
        &mut summary,
    );
    assert!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap()
            .world()
            .phase_shift()
            .has_phase_like_cpp(171)
    );

    // 4. OverrideWeather records zone weather on Map; PlayMovie & PlaySpellVisualKit consume cleanly.
    let m_w = summary.state_mutations;
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::OverrideWeather {
                zone_id: 12,
                weather_id: 3,
                intensity: 1.0
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(summary.state_mutations, m_w + 1);
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::PlayMovie {
                movie_id: 14,
                target: self_target.clone()
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::PlaySpellVisualKit {
                kit_id: 1234,
                kit_type: 0,
                duration: 0,
                target: self_target
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert!(deliveries.is_empty());
}

#[test]
fn p2_79_smart_actions_cover_inst_data64_regen_respawn_light_cinematic_and_send_target() {
    use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
    use crate::smart_script_runtime::CreatureSmartScriptRuntimeStateLikeCpp;
    use crate::smart_script_world_actions::execute_world_smart_action_like_cpp;
    use wow_ai::{
        SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    };
    use wow_map::RespawnInfoLikeCpp;

    let (mut manager, creature_guid, go_guid) = setup_map_with_creature_and_go();
    let other_guid = ObjectGuid::create_creature_like_cpp(1, 0, 1002, 502);
    let mut other = Creature::new(false);
    other.unit_mut().world_mut().object_mut().create(other_guid);
    other.unit_mut().world_mut().object_mut().set_entry(1002);
    other.unit_mut().world_mut().set_map(0, 0).unwrap();
    other
        .unit_mut()
        .world_mut()
        .relocate(Position::new(12.0, 20.0, 5.0, 0.0));
    other.unit_mut().set_max_health(500);
    other.unit_mut().set_health(500);
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(other).unwrap())
        .unwrap();

    let player_guid = ObjectGuid::create_player(0, 88);
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let self_target = SmartTargetSpec {
        target_type: SmartTargetType::Self_,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };
    let empty_invoker = SmartTargetSpec {
        target_type: SmartTargetType::ActionInvoker,
        ..self_target.clone()
    };
    let go_target = SmartTargetSpec {
        target_type: SmartTargetType::ClosestGameObject,
        params: [2001, 50, 0, 0],
        ..self_target.clone()
    };

    // 1. SetInstData64 emits guid when targets exist and skips when empty.
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::SetInstData64 {
                field: 7,
                target: empty_invoker
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert!(summary.instance_data_events.is_empty());

    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::SetInstData64 {
                field: 7,
                target: go_target
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(summary.instance_data_events.len(), 1);
    assert_eq!(summary.instance_data_events[0].field, 7);
    assert_eq!(summary.instance_data_events[0].guid, Some(go_guid));
    assert!(!summary.instance_data_events[0].is_boss_state);

    // 2. SetHealthRegen toggles Creature::regenerate_health.
    assert!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .regenerate_health()
    );
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::SetHealthRegen {
                enabled: false,
                target: self_target.clone()
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert!(
        !manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .regenerate_health()
    );
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::SetHealthRegen {
                enabled: true,
                target: self_target.clone()
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .regenerate_health()
    );

    // 3. RespawnBySpawnId pulls future respawn forward and ignores already-due/missing/invalid.
    let now = unix_now();
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .add_respawn_info_like_cpp(RespawnInfoLikeCpp {
            object_type: SpawnObjectType::Creature,
            spawn_id: 9001,
            entry: 1001,
            respawn_time: now + 600,
            grid_id: 0,
        });
    let m_r = summary.state_mutations;
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::RespawnBySpawnId {
                spawn_type: 99,
                spawn_id: 9001
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(summary.state_mutations, m_r);
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::RespawnBySpawnId {
                spawn_type: 0,
                spawn_id: 9001
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(summary.state_mutations, m_r + 1);
    assert!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_respawn_time_like_cpp(SpawnObjectType::Creature, 9001)
            <= unix_now()
    );
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::RespawnBySpawnId {
                spawn_type: 0,
                spawn_id: 9001
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(summary.state_mutations, m_r + 1);

    // 4. OverrideLight inserts, replaces per area_light_id, and clears on override_light_id == 0.
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::OverrideLight {
                zone_id: 12,
                area_light_id: 3,
                override_light_id: 44,
                transition_ms: 1000
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .represented_zone_dynamic_info_like_cpp(12)
            .unwrap()
            .light_overrides
            .len(),
        1
    );
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::OverrideLight {
                zone_id: 12,
                area_light_id: 3,
                override_light_id: 55,
                transition_ms: 2000
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    let overrides = &manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .represented_zone_dynamic_info_like_cpp(12)
        .unwrap()
        .light_overrides;
    assert_eq!(overrides.len(), 1);
    assert_eq!(overrides[0].override_light_id, 55);
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::OverrideLight {
                zone_id: 12,
                area_light_id: 3,
                override_light_id: 0,
                transition_ms: 500
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .represented_zone_dynamic_info_like_cpp(12)
            .unwrap()
            .light_overrides
            .is_empty()
    );

    // 5. PlayCinematic consumes cleanly (0 and non-zero).
    assert!(
        execute_go_and_player_smart_action_like_cpp(
            &mut manager,
            0,
            0,
            creature_guid,
            SmartActionOutput::PlayCinematic {
                cinematic_id: 444,
                target: self_target.clone()
            },
            &[],
            300.0,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );

    // 6. SendTargetToTarget copies source stored target list to target creature runtime and ignores missing id.
    let dummy_row = |entry: i64| SmartScriptHolder {
        entry_or_guid: entry,
        source_type: SmartScriptType::Creature,
        event_id: 1,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::AiInit as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: SmartActionType::None as u8,
        action_params: [0; 7],
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let store = SmartScriptStore::from_rows(vec![dummy_row(1001), dummy_row(1002)]);
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    state
        .ensure_runtime((0, 0, creature_guid), 1001, 501, &store)
        .unwrap()
        .0
        .set_stored_targets(4, vec![player_guid]);
    state
        .ensure_runtime((0, 0, other_guid), 1002, 502, &store)
        .unwrap();
    let other_target = SmartTargetSpec {
        target_type: SmartTargetType::Stored,
        stored: vec![other_guid],
        ..self_target
    };
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    assert!(
        execute_world_smart_action_like_cpp(
            &mut manager,
            &mut state,
            0,
            0,
            creature_guid,
            SmartActionOutput::SendTargetToTarget {
                id: 9,
                target: other_target.clone()
            },
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(
        state.get(0, 0, other_guid).unwrap().stored_targets_opt(9),
        None
    );

    assert!(
        execute_world_smart_action_like_cpp(
            &mut manager,
            &mut state,
            0,
            0,
            creature_guid,
            SmartActionOutput::SendTargetToTarget {
                id: 4,
                target: other_target
            },
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        )
        .is_none()
    );
    assert_eq!(
        state.get(0, 0, other_guid).unwrap().stored_targets(4),
        &[player_guid]
    );
}

#[test]
fn p2_93_set_inst_data64_resolves_creature_search_targets_and_excludes_self() {
    use crate::smart_script_world_actions::execute_world_smart_action_like_cpp;
    use crate::{CreatureSmartScriptRuntimeStateLikeCpp, CreatureTextCatalogsLikeCpp};
    let mut manager = MapManager::new(300_000, 10);
    let src = ObjectGuid::create_creature_like_cpp(0, 533, 9300, 1);
    let near_alive = ObjectGuid::create_creature_like_cpp(0, 533, 9301, 2);
    let far_alive = ObjectGuid::create_creature_like_cpp(0, 533, 9301, 3);
    let near_dead = ObjectGuid::create_creature_like_cpp(0, 533, 9301, 4);
    let by_spawn = ObjectGuid::create_creature_like_cpp(0, 533, 9302, 77);
    let mk = |guid: ObjectGuid, entry: u32, spawn_id: u64, x: f32, alive: bool| {
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(guid);
        c.unit_mut().world_mut().object_mut().set_entry(entry);
        c.unit_mut().world_mut().set_map(533, 12).unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(x, 0.0, 0.0, 0.0));
        c.set_spawn_id(spawn_id);
        c.unit_mut().set_max_health(100);
        c.unit_mut().set_health(if alive { 100 } else { 0 });
        MapObjectRecord::new_creature(c).unwrap()
    };
    {
        let map = manager.create_world_map(533, 12);
        for rec in [
            mk(src, 9300, 1, 0.0, true),
            mk(near_alive, 9301, 2, 5.0, true),
            mk(far_alive, 9301, 3, 20.0, true),
            mk(near_dead, 9301, 4, 2.0, false),
            mk(by_spawn, 9302, 77, 15.0, true),
        ] {
            map.map_mut()
                .add_map_object_record_to_map_like_cpp(rec)
                .unwrap();
        }
    }
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let spec = |tt, params| SmartTargetSpec {
        target_type: tt,
        params,
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };
    for (field, target) in [
        (1, spec(SmartTargetType::ClosestCreature, [9301, 0, 0, 0])), // dist 0 -> 100, alive -> near_alive
        (2, spec(SmartTargetType::ClosestCreature, [9301, 10, 1, 0])), // dead -> near_dead
        (3, spec(SmartTargetType::CreatureRange, [9301, 10, 25, 1])), // 10..=25 -> far_alive
        (4, spec(SmartTargetType::CreatureDistance, [0, 6, 1, 0])), // excludes self, nearest <= 6 -> near_dead
        (5, spec(SmartTargetType::CreatureGuid, [77, 9302, 0, 0])), // spawn_id 77 -> by_spawn
        (6, spec(SmartTargetType::CreatureGuid, [77, 9999, 0, 0])), // wrong entry -> skipped
    ] {
        let _ = execute_world_smart_action_like_cpp(
            &mut manager,
            &mut state,
            533,
            12,
            src,
            SmartActionOutput::SetInstData64 { field, target },
            &catalogs,
            &[],
            None,
            &mut deliveries,
            &mut summary,
        );
    }
    let recorded: Vec<(u32, Option<ObjectGuid>)> = summary
        .instance_data_events
        .iter()
        .map(|e| (e.field, e.guid))
        .collect();
    assert_eq!(
        recorded,
        vec![
            (1, Some(near_alive)),
            (2, Some(near_dead)),
            (3, Some(far_alive)),
            (4, Some(near_dead)),
            (5, Some(by_spawn)),
        ]
    );
}
