// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for `SMART_ACTION_FOLLOW` (`29`), `SMART_ACTION_SUMMON_CREATURE_GROUP` (`107`),
//! `SMART_ACTION_SCENE_PLAY` (`129`), and `SMART_ACTION_SCENE_CANCEL` (`130`).

use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetSpec, SmartTargetType,
};
use wow_constants::movement::MovementFlag;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CreatureSummonGroupRowLikeCpp, CreatureSummonGroupStoreLikeCpp, Db2IdStore,
    SceneTemplateRowLikeCpp, SceneTemplateStoreLikeCpp, ScriptNameInternerLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord, MovementGeneratorKind, PlayerSceneStateLikeCpp};
use wow_map::MapManager;

use super::{
    apply_smart_follow_like_cpp, apply_smart_scene_play_like_cpp,
    apply_smart_summon_creature_group_like_cpp, update_smart_follows_like_cpp,
};
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptTickSummaryLikeCpp,
};

fn spawn_creature(mgr: &mut MapManager, entry: u32, low: i64, pos: Position) -> ObjectGuid {
    let guid = ObjectGuid::create_creature_like_cpp(0, 0, entry, low);
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.unit_mut().set_max_health(1_000);
    c.unit_mut().set_health(1_000);
    mgr.create_world_map(0, 0)
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
    guid
}

fn target_spec(target_type: SmartTargetType, stored: Vec<ObjectGuid>) -> SmartTargetSpec {
    SmartTargetSpec {
        target_type,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored,
    }
}

#[test]
fn p2_95_follow_starts_steps_stops_on_empty_and_completes_on_arrival() {
    let mut mgr = MapManager::new(300_000, 10);
    let npc = spawn_creature(&mut mgr, 9501, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    let leader = spawn_creature(&mut mgr, 9500, 2, Position::new(20.0, 0.0, 0.0, 0.0));
    let marker = spawn_creature(&mut mgr, 9502, 3, Position::new(100.0, 0.0, 0.0, 0.0));

    let script = SmartScriptHolder {
        entry_or_guid: 9501,
        source_type: SmartScriptType::Creature,
        event_id: 0,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::FollowCompleted as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: SmartActionType::SetFaction as u8,
        action_params: [35, 0, 0, 0, 0, 0, 0],
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let store = Arc::new(SmartScriptStore::from_rows(vec![script]));
    let catalogs =
        CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(store.clone());
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();

    // Non-SmartAI creature is ignored (`IsSmart()`).
    let mut deliveries = Vec::new();
    let stored_leader = target_spec(SmartTargetType::Stored, vec![leader]);
    apply_smart_follow_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc,
        2,
        90,
        9502,
        0,
        0,
        &stored_leader,
        &[],
        &mut deliveries,
        &mut summary,
    );
    assert!(state.follow(0, 0, npc).is_none());

    // Register SmartAI runtime; 90 > 6 converts degrees to radians (PI/2), dist = 2 + 0.1 = 2.1.
    assert!(state.ensure_runtime((0, 0, npc), 9501, 0, &store).is_some());
    apply_smart_follow_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc,
        2,
        90,
        9502,
        0,
        0,
        &stored_leader,
        &[],
        &mut deliveries,
        &mut summary,
    );
    let f = *state.follow(0, 0, npc).unwrap();
    assert_eq!(f.target_guid, leader);
    assert!((f.generator.range() - 2.1).abs() < 1e-5);
    assert!((f.generator.angle().relative_angle - FRAC_PI_2).abs() < 1e-5);
    {
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc)
            .unwrap();
        assert_eq!(
            c.unit().subsystems().motion.current_generator,
            MovementGeneratorKind::Follow
        );
    }

    // Tick 1000ms steps closer toward leader (marker is far away).
    let dead = HashSet::new();
    update_smart_follows_like_cpp(
        &mut mgr,
        &mut state,
        &dead,
        1_000,
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    let pos_after = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(npc)
        .unwrap()
        .position();
    assert!(
        pos_after.x > 5.0,
        "expected npc to step toward leader, got {:?}",
        pos_after
    );

    // Raw angle <= 6 stays in radians directly; empty `None` target stops follow (never follows self).
    apply_smart_follow_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc,
        1,
        2,
        9502,
        0,
        0,
        &stored_leader,
        &[],
        &mut deliveries,
        &mut summary,
    );
    assert!(
        (state
            .follow(0, 0, npc)
            .unwrap()
            .generator
            .angle()
            .relative_angle
            - 2.0)
            .abs()
            < 1e-5
    );
    let empty_target = target_spec(SmartTargetType::None, Vec::new());
    apply_smart_follow_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc,
        0,
        0,
        0,
        0,
        0,
        &empty_target,
        &[],
        &mut deliveries,
        &mut summary,
    );
    assert!(state.follow(0, 0, npc).is_none());
    {
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc)
            .unwrap();
        assert_eq!(
            c.unit().subsystems().motion.current_generator,
            MovementGeneratorKind::Idle
        );
    }

    // Start follow again, move marker within INTERACTION_DISTANCE (5.0 yd).
    apply_smart_follow_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc,
        1,
        0,
        9502,
        777,
        0,
        &stored_leader,
        &[],
        &mut deliveries,
        &mut summary,
    );
    let npc_pos = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(npc)
        .unwrap()
        .position();
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .relocate_map_object_like_cpp(
            marker,
            Position::new(npc_pos.x + 2.0, npc_pos.y, npc_pos.z, 0.0),
        )
        .unwrap();
    // Strict `<`: 1000 < 1000 is false -> still following (timer drops to 0).
    update_smart_follows_like_cpp(
        &mut mgr,
        &mut state,
        &dead,
        1_000,
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert!(state.follow(0, 0, npc).is_some());
    // Next 1ms (0 < 1) completes follow, queues despawn, and fires FollowCompleted (faction -> 35).
    let npc_pos2 = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(npc)
        .unwrap()
        .position();
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .relocate_map_object_like_cpp(
            marker,
            Position::new(npc_pos2.x + 1.0, npc_pos2.y, npc_pos2.z, 0.0),
        )
        .unwrap();
    update_smart_follows_like_cpp(
        &mut mgr,
        &mut state,
        &dead,
        1,
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert!(state.follow(0, 0, npc).is_none());
    let c = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(npc)
        .unwrap();
    assert!(c.runtime_state().forced_despawn_pending);
    assert_eq!(c.faction(), 35);
}

#[test]
fn p2_138_follow_launches_active_move_spline_propagates_walk_and_clears_on_interrupt() {
    let mut mgr = MapManager::new(300_000, 10);
    let npc = spawn_creature(&mut mgr, 9511, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    let leader = spawn_creature(&mut mgr, 9512, 2, Position::new(30.0, 0.0, 0.0, 1.0));
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(leader, |c| {
            c.set_movement_flags_runtime_like_cpp(MovementFlag::WALKING);
        });

    let dummy_script = SmartScriptHolder {
        entry_or_guid: 9511,
        source_type: SmartScriptType::Creature,
        event_id: 0,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::FollowCompleted as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: SmartActionType::SetFaction as u8,
        action_params: [35, 0, 0, 0, 0, 0, 0],
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let store = Arc::new(SmartScriptStore::from_rows(vec![dummy_script]));
    let catalogs =
        CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(store.clone());
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let mut deliveries = Vec::new();
    let dead = HashSet::new();

    assert!(state.ensure_runtime((0, 0, npc), 9511, 0, &store).is_some());
    let stored_leader = target_spec(SmartTargetType::Stored, vec![leader]);
    apply_smart_follow_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc,
        2,
        0,
        0,
        0,
        0,
        &stored_leader,
        &[],
        &mut deliveries,
        &mut summary,
    );

    // First tick launches the canonical MoveSpline with target's WALKING flag propagated.
    update_smart_follows_like_cpp(
        &mut mgr,
        &mut state,
        &dead,
        500,
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert!(
        state.follow(0, 0, npc).unwrap().walking,
        "walking leader propagates walk flag"
    );
    {
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc)
            .unwrap();
        assert!(c.runtime_like_cpp().active_move_spline.is_some());
    }

    // Interrupting active follow with empty target stops and clears active_move_spline.
    let empty_target = target_spec(SmartTargetType::None, Vec::new());
    apply_smart_follow_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        npc,
        0,
        0,
        0,
        0,
        0,
        &empty_target,
        &[],
        &mut deliveries,
        &mut summary,
    );
    let c = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(npc)
        .unwrap();
    assert!(c.runtime_like_cpp().active_move_spline.is_none());
}

#[test]
fn p2_95_summon_creature_group_spawns_rows_and_gates_attack_on_invoker() {
    let mut mgr = MapManager::new(300_000, 10);
    let boss = spawn_creature(&mut mgr, 9600, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    let victim = ObjectGuid::create_player(0, 42);
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(boss, |c| {
            let _ = c
                .unit_mut()
                .subsystems_mut()
                .combat
                .set_in_combat_with(victim, false, false);
            c.unit_mut().set_attacking(Some(victim));
        });

    let groups = Arc::new(CreatureSummonGroupStoreLikeCpp::from_rows_like_cpp(
        [
            CreatureSummonGroupRowLikeCpp {
                summoner_id: 9600,
                summoner_type: 0,
                group_id: 1,
                entry: 9601,
                position_x: 3.0,
                position_y: 4.0,
                position_z: 0.0,
                orientation: 1.0,
                summon_type: 8,
                summon_time_ms: 0,
            },
            CreatureSummonGroupRowLikeCpp {
                summoner_id: 9600,
                summoner_type: 0,
                group_id: 1,
                entry: 9602,
                position_x: -3.0,
                position_y: 4.0,
                position_z: 0.0,
                orientation: 2.0,
                summon_type: 8,
                summon_time_ms: 5_000,
            },
        ],
        |_| true,
        |_| false,
        |_| false,
    ));
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_summon_groups_like_cpp(groups);
    let mut summary = SmartScriptTickSummaryLikeCpp::default();

    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    let mut deliveries = Vec::new();
    // `attack_invoker = true` with `invoker = None` must NOT inherit `summoner_victim`.
    apply_smart_summon_creature_group_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        boss,
        1,
        true,
        None,
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    assert_eq!(summary.visibility_dirty_maps, vec![(0, 0)]);
    let map = mgr.find_map(0, 0).unwrap().map();
    let nearby = map.nearby_cell_guids_like_cpp(0.0, 0.0, 20.0);
    let spawned: Vec<_> = nearby
        .grid
        .creatures
        .into_iter()
        .filter(|&g| g != boss)
        .collect();
    assert_eq!(spawned.len(), 2);
    for g in &spawned {
        let c = map.get_typed_creature(*g).unwrap();
        assert_eq!(c.unit().attacking(), None);
        if c.entry() == 9602 {
            assert!(c.runtime_state().forced_despawn_pending);
        }
    }

    // With explicit invoker, newly spawned group engages invoker.
    let invoker = ObjectGuid::create_player(0, 77);
    apply_smart_summon_creature_group_like_cpp(
        &mut mgr,
        &mut state,
        0,
        0,
        boss,
        1,
        true,
        Some(invoker),
        &catalogs,
        &[],
        None,
        &mut deliveries,
        &mut summary,
    );
    let map = mgr.find_map(0, 0).unwrap().map();
    let engaged = map
        .nearby_cell_guids_like_cpp(0.0, 0.0, 20.0)
        .grid
        .creatures
        .into_iter()
        .filter(|&g| {
            g != boss && map.get_typed_creature(g).unwrap().unit().attacking() == Some(invoker)
        })
        .count();
    assert_eq!(engaged, 2);
}

#[test]
fn p2_95_scene_state_and_missing_catalog_guards() {
    let mut sc = PlayerSceneStateLikeCpp::default();
    assert_eq!(sc.allocate_like_cpp(77, 0x02), 1);
    assert_eq!(sc.allocate_like_cpp(77, 0x04), 2);
    assert_eq!(sc.allocate_like_cpp(88, 0x08), 3);
    assert!(sc.cancel_like_cpp(2).is_none()); // NotCancelable
    let done = sc.complete_like_cpp(1).unwrap();
    assert_eq!((done.scene_id, done.send_cancel_scene), (77, true));
    let canc = sc.cancel_like_cpp(3).unwrap();
    assert_eq!((canc.scene_id, canc.send_cancel_scene), (88, true));
    assert_eq!(sc.cancel_by_scene_id_like_cpp(77), vec![2]);
    assert_eq!(sc.active_count_like_cpp(), 0);

    // Missing package or template emits no deliveries.
    let mut mgr = MapManager::new(300_000, 10);
    let npc = spawn_creature(&mut mgr, 9700, 1, Position::new(0.0, 0.0, 0.0, 0.0));
    let mut interner = ScriptNameInternerLikeCpp::default();
    let tpl_store = Arc::new(
        SceneTemplateStoreLikeCpp::from_rows_like_cpp(
            [SceneTemplateRowLikeCpp {
                scene_id: 77,
                flags: 0x05,
                script_package_id: 900,
                encrypted: 1,
                script_name: String::new(),
            }],
            &mut interner,
        )
        .store,
    );
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_scene_stores_like_cpp(
        tpl_store,
        Arc::new(Db2IdStore::from_ids("SceneScriptPackage", [901])),
    );
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    apply_smart_scene_play_like_cpp(
        &mut mgr,
        0,
        0,
        npc,
        77,
        &target_spec(SmartTargetType::None, vec![]),
        &catalogs,
        &[],
        &mut deliveries,
        &mut summary,
    );
    assert!(deliveries.is_empty());
    assert_eq!(summary.state_mutations, 0);
}
