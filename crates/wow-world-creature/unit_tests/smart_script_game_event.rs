// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.162 end-to-end integration tests:
//! 1. `GameEventMgr::RunSmartAIScripts` (`GameEventMgr.cpp:1618-1655`) dispatching
//!    `SMART_EVENT_GAME_EVENT_START` (`68`) and `SMART_EVENT_GAME_EVENT_END` (`69`)
//!    to canonical in-world `Creature` and `GameObject` entities.
//! 2. `SMART_ACTION_GAME_EVENT_START` (`112`) and `SMART_ACTION_GAME_EVENT_STOP` (`111`)
//!    draining outside `MapManager` and `smart_runtime_state` locks via
//!    `CreatureTextCatalogsLikeCpp::with_game_event_control_hook_like_cpp`.

use std::sync::{Arc, Mutex};

use crate::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, CreatureTextCatalogsLikeCpp,
    dispatch_game_event_smart_ai_scripts_like_cpp, run_admitted_creature_smart_scripts_like_cpp,
};
use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
};
use wow_core::{ObjectGuid, Position};
use wow_entities::{Creature, GameObject, GoState, LootState, MapObjectRecord};
use wow_map::MapManager;
use wow_world_core::session::directory::PlayerRegistry;

fn smart_row(
    entry: i64,
    source_type: SmartScriptType,
    id: u32,
    event_type: SmartEventType,
    event_p0: u32,
    action_type: SmartActionType,
    action_p0: u32,
) -> SmartScriptHolder {
    SmartScriptHolder::from_raw_columns(
        entry,
        source_type as u8,
        id,
        0,
        Vec::new(),
        event_type as u8,
        0,
        100,
        0,
        [event_p0, 0, 0, 0, 0],
        String::new(),
        action_type as u8,
        [action_p0, 0, 0, 0, 0, 0, 0],
        1, // SMART_TARGET_SELF
        [0, 0, 0, 0],
        0.0,
        0.0,
        0.0,
        0.0,
    )
    .expect("valid SmartScriptHolder")
}

#[test]
fn run_smart_ai_scripts_dispatches_creature_and_gameobject_game_events_like_cpp() {
    let mut manager = MapManager::new(300_000, 10);
    let creature_guid = ObjectGuid::create_creature_like_cpp(1, 0, 41001, 701);
    let go_guid = ObjectGuid::create_gameobject_like_cpp(1, 0, 51001, 801);

    let mut creature = Creature::new(false);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(creature_guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(41001);
    creature.unit_mut().world_mut().set_map(0, 0).expect("map");
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 20.0, 5.0, 0.0));
    creature.set_faction(7);
    creature.unit_mut().set_max_health(1000);
    creature.unit_mut().set_health(1000);

    let mut go = GameObject::new();
    go.world_mut().object_mut().create(go_guid);
    go.world_mut().object_mut().set_entry(51001);
    go.world_mut().set_map(0, 0).expect("map");
    go.world_mut().relocate(Position::new(12.0, 20.0, 5.0, 0.0));
    go.set_go_state(GoState::Ready);
    go.set_loot_state(LootState::Ready, None);

    let map_entry = manager.create_world_map(0, 0);
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();
    map_entry
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();

    let store = Arc::new(SmartScriptStore::from_rows(vec![
        smart_row(
            41001,
            SmartScriptType::Creature,
            0,
            SmartEventType::GameEventStart,
            42,
            SmartActionType::SetFaction,
            35,
        ),
        smart_row(
            41001,
            SmartScriptType::Creature,
            1,
            SmartEventType::GameEventEnd,
            42,
            SmartActionType::SetFaction,
            14,
        ),
        smart_row(
            51001,
            SmartScriptType::GameObject,
            0,
            SmartEventType::GameEventStart,
            42,
            SmartActionType::GoSetGoState,
            0, // GoState::Active
        ),
        smart_row(
            51001,
            SmartScriptType::GameObject,
            1,
            SmartEventType::GameEventEnd,
            42,
            SmartActionType::GoSetGoState,
            1, // GoState::Ready
        ),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(store);

    // Non-matching event id visits both objects but mutates nothing.
    let miss =
        dispatch_game_event_smart_ai_scripts_like_cpp(&mut manager, 99, true, &catalogs, None);
    assert_eq!(miss.maps_visited, 1);
    assert_eq!(miss.creature_candidates, 1);
    assert_eq!(miss.gameobject_candidates, 1);
    assert_eq!(miss.actions_executed, 0);
    assert_eq!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .faction(),
        7
    );
    assert_eq!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap()
            .data()
            .state,
        GoState::Ready as i8
    );

    // Event 42 start mutates Creature faction (7 -> 35) and GameObject GoState (Ready -> Active).
    let started =
        dispatch_game_event_smart_ai_scripts_like_cpp(&mut manager, 42, true, &catalogs, None);
    assert_eq!(started.creatures_dispatched, 1);
    assert_eq!(started.gameobjects_dispatched, 1);
    assert_eq!(started.actions_executed, 2);
    assert_eq!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .faction(),
        35
    );
    assert_eq!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8
    );

    // Event 42 end mutates Creature faction (35 -> 14) and GameObject GoState (Active -> Ready).
    let stopped =
        dispatch_game_event_smart_ai_scripts_like_cpp(&mut manager, 42, false, &catalogs, None);
    assert_eq!(stopped.actions_executed, 2);
    assert_eq!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .faction(),
        14
    );
    assert_eq!(
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_guid)
            .unwrap()
            .data()
            .state,
        GoState::Ready as i8
    );
}

#[test]
fn smart_action_game_event_start_and_stop_drain_through_hook_outside_locks() {
    let mut manager = MapManager::new(300_000, 10);
    let creature_guid = ObjectGuid::create_creature_like_cpp(1, 0, 41002, 702);

    let mut creature = Creature::new(false);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(creature_guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(41002);
    creature.unit_mut().world_mut().set_map(0, 0).expect("map");
    creature
        .unit_mut()
        .world_mut()
        .relocate(Position::new(10.0, 20.0, 5.0, 0.0));
    creature.unit_mut().set_max_health(1000);
    creature.unit_mut().set_health(1000);

    manager
        .create_world_map(0, 0)
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
        .unwrap();

    let shared_manager = Arc::new(Mutex::new(manager));
    let recorded = Arc::new(Mutex::new(Vec::<(bool, u16)>::new()));
    let hook_mgr = Arc::clone(&shared_manager);
    let hook_rec = Arc::clone(&recorded);

    let store = Arc::new(SmartScriptStore::from_rows(vec![
        smart_row(
            41002,
            SmartScriptType::Creature,
            0,
            SmartEventType::AiInit,
            0,
            SmartActionType::GameEventStart,
            77,
        ),
        smart_row(
            41002,
            SmartScriptType::Creature,
            1,
            SmartEventType::JustCreated,
            0,
            SmartActionType::GameEventStop,
            78,
        ),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(store)
        .with_game_event_control_hook_like_cpp(Arc::new(move |start, event_id| {
            // Proves MapManager lock is NOT held when the hook runs.
            let _guard = hook_mgr
                .try_lock()
                .expect("MapManager lock must be released before hook");
            hook_rec.lock().unwrap().push((start, event_id));
            true
        }));

    let mut phases = AdmittedCreatureCombatPhasesOutcomeLikeCpp::refused_like_cpp(
        CreatureExecutionAdmissionLikeCpp::Admitted,
        CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
    );
    phases.admitted_diff_ms = 50;
    phases.admitted_creatures.push((0, 0, creature_guid));

    let registry = PlayerRegistry::new();
    let summary = run_admitted_creature_smart_scripts_like_cpp(
        &phases,
        &catalogs,
        &shared_manager,
        &registry,
        |_| None,
        None,
    );

    assert_eq!(
        summary.pending_game_event_controls,
        vec![(true, 77), (false, 78)]
    );
    assert_eq!(*recorded.lock().unwrap(), vec![(true, 77), (false, 78)]);
}
