// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for `smart_script_summon` (`UpdateTemplate` & `SpawnSpawnGroup`/`DespawnSpawnGroup` hook).

use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetSpec, SmartTargetType,
};
use wow_constants::creature::CreatureFlagsExtra;
use wow_constants::unit::UnitFlags;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CreatureBaseStatsRecordLikeCpp, CreatureBaseStatsStoreLikeCpp,
    CreatureClassificationHealthRatesLikeCpp, CreatureDifficultyRecordLikeCpp,
    CreatureDifficultyStoreLikeCpp, CreatureModelInfoLikeCpp, CreatureModelInfoStoreLikeCpp,
    CreatureTemplateLifecycleModelLikeCpp, CreatureTemplateLifecycleRecordLikeCpp,
    CreatureTemplateLifecycleStoreLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord};
use wow_map::MapManager;
use wow_world_core::session::directory::PlayerRegistry;

use super::apply_smart_update_template_like_cpp;
use crate::admitted_creature_execution::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp,
};
use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::smart_script_runtime::{
    SmartScriptTickSummaryLikeCpp, run_admitted_creature_smart_scripts_like_cpp,
};

#[test]
fn p2_92_update_template_preserves_guid_combat_and_hp_and_respects_update_level() {
    let mut mgr = MapManager::new(300_000, 10);
    let npc_guid = ObjectGuid::create_creature_like_cpp(0, 0, 9201, 1);
    let mut npc = Creature::new(false);
    npc.unit_mut().world_mut().object_mut().create(npc_guid);
    npc.unit_mut().world_mut().object_mut().set_entry(9201);
    npc.unit_mut().world_mut().set_map(0, 0).unwrap();
    npc.unit_mut().set_level(50);
    npc.set_faction(14);
    npc.unit_mut().set_max_health(2_000);
    npc.unit_mut().set_health(900);
    let victim = ObjectGuid::create_player(0, 99);
    let _ = npc
        .unit_mut()
        .subsystems_mut()
        .combat
        .set_in_combat_with(victim, false, false);
    npc.unit_mut().set_attacking(Some(victim));
    mgr.create_world_map(0, 0)
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(npc).unwrap())
        .unwrap();

    let tmpl_a = CreatureTemplateLifecycleRecordLikeCpp {
        entry: 9202,
        faction: 0, // direct: does NOT inherit prior faction 14
        npc_flags: (0x0002_u64 << 32) | 0x0001_u64,
        unit_class: 1,
        scale: 1.5,
        unit_flags: UnitFlags::IMMUNE_TO_PC.bits(),
        flags_extra: CreatureFlagsExtra::USE_OFFHAND_ATTACK.bits(),
        regen_health: false,
        models: vec![CreatureTemplateLifecycleModelLikeCpp {
            creature_display_id: 22_222,
            display_scale: 1.0,
            probability: 1.0,
        }],
        ..Default::default()
    };
    let template_store = Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
        tmpl_a,
    ]));
    let mut diff = CreatureDifficultyRecordLikeCpp::default_fallback_like_cpp();
    diff.entry = 9202;
    diff.min_level = 80;
    diff.max_level = 80;
    diff.health_scaling_expansion = 0;
    diff.health_modifier = 1.0;
    let difficulty_store = Arc::new(CreatureDifficultyStoreLikeCpp::from_records([diff], |_| {
        1.0
    }));
    let mut bs50 = CreatureBaseStatsRecordLikeCpp::default();
    bs50.base_health[0] = 600; // lower than prev_hp 900 -> clamps to 600
    let mut bs80 = CreatureBaseStatsRecordLikeCpp::default();
    bs80.base_health[0] = 3_000;
    let base_stats_store = Arc::new(CreatureBaseStatsStoreLikeCpp::from_records([
        (50, 1, bs50),
        (80, 1, bs80),
    ]));
    let model_info_store = Arc::new(CreatureModelInfoStoreLikeCpp::from_entries([
        CreatureModelInfoLikeCpp {
            display_id: 22_222,
            bounding_radius: 1.0,
            combat_reach: 2.0,
            display_id_other_gender: 0,
            is_trigger: false,
        },
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_summon_template_catalogs_like_cpp(
        template_store,
        difficulty_store,
        base_stats_store,
        CreatureClassificationHealthRatesLikeCpp::default(),
        model_info_store,
    );
    let self_target = SmartTargetSpec {
        target_type: SmartTargetType::Self_,
        params: [0; 4],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();

    // Missing or zero entry is a strict no-op.
    apply_smart_update_template_like_cpp(
        &mut mgr,
        0,
        0,
        npc_guid,
        0,
        true,
        &self_target,
        catalogs.summon_templates.as_ref(),
        &[],
        &mut summary,
    );
    apply_smart_update_template_like_cpp(
        &mut mgr,
        0,
        0,
        npc_guid,
        99_999,
        true,
        &self_target,
        catalogs.summon_templates.as_ref(),
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 0);
    assert!(summary.visibility_dirty_maps.is_empty());

    // update_level = false keeps level 50, recomputes max HP to 600, clamps prev_hp 900 -> 600,
    // preserves ObjectGuid and IN_COMBAT, applies direct faction 0 and npc_flags/dual-wield.
    apply_smart_update_template_like_cpp(
        &mut mgr,
        0,
        0,
        npc_guid,
        9202,
        false,
        &self_target,
        catalogs.summon_templates.as_ref(),
        &[],
        &mut summary,
    );
    assert_eq!(summary.state_mutations, 1);
    assert_eq!(summary.visibility_dirty_maps, vec![(0, 0)]);
    {
        let c = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(npc_guid)
            .unwrap();
        assert_eq!(c.guid(), npc_guid);
        assert_eq!(c.entry(), 9202);
        assert_eq!(c.level(), 50);
        assert_eq!(c.faction(), 0);
        assert_eq!(c.max_health(), 600);
        assert_eq!(c.current_health(), 600);
        assert_eq!(c.display_id(), 22_222);
        assert_eq!(c.unit().data().npc_flags, [0x0001, 0x0002]);
        assert_eq!(
            c.unit().data().flags,
            (UnitFlags::IMMUNE_TO_PC | UnitFlags::IN_COMBAT).bits()
        );
        assert!(c.is_in_combat());
        assert!(!c.regenerate_health());
    }

    // update_level = true updates level to 80, recomputes max HP to 3000, preserves prev_hp 600.
    apply_smart_update_template_like_cpp(
        &mut mgr,
        0,
        0,
        npc_guid,
        9202,
        true,
        &self_target,
        catalogs.summon_templates.as_ref(),
        &[],
        &mut summary,
    );
    let c = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(npc_guid)
        .unwrap();
    assert_eq!(c.level(), 80);
    assert_eq!(c.max_health(), 3_000);
    assert_eq!(c.current_health(), 600);
}

#[test]
fn p2_92_spawn_group_hook_runs_outside_runtime_state_and_marks_visibility_dirty() {
    let mut mgr = MapManager::new(300_000, 10);
    let npc_guid = ObjectGuid::create_creature_like_cpp(0, 571, 9210, 1);
    let mut npc = Creature::new(false);
    npc.unit_mut().world_mut().object_mut().create(npc_guid);
    npc.unit_mut().world_mut().object_mut().set_entry(9210);
    npc.unit_mut().world_mut().set_map(571, 0).unwrap();
    npc.set_spawn_id(1);
    mgr.create_world_map(571, 0)
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(npc).unwrap())
        .unwrap();
    let manager = Arc::new(Mutex::new(mgr));

    let mk_row = |id: u32, act: SmartActionType, group_id: u32, flags: u32| SmartScriptHolder {
        entry_or_guid: 9210,
        source_type: SmartScriptType::Creature,
        event_id: id,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::AiInit as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: act as u8,
        action_params: [group_id, 0, 0, flags, 0, 0, 0],
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        mk_row(1, SmartActionType::SpawnSpawnGroup, 0, 0x01), // skipped
        mk_row(2, SmartActionType::SpawnSpawnGroup, 44, 0x03),
        mk_row(3, SmartActionType::DespawnSpawnGroup, 45, 0x04),
    ]));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_cb = Arc::clone(&seen);
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(scripts);
    let state_arc = Arc::clone(&catalogs.smart_runtime_state);
    let catalogs =
        catalogs.with_spawn_group_hook_like_cpp(Arc::new(move |map, gid, spawn, flags| {
            // Prove `smart_runtime_state` lock is NOT held when the hook runs.
            assert!(state_arc.try_lock().is_ok());
            seen_cb
                .lock()
                .unwrap()
                .push((map.map_id(), gid, spawn, flags));
            spawn
        }));

    let mut phases = AdmittedCreatureCombatPhasesOutcomeLikeCpp::refused_like_cpp(
        CreatureExecutionAdmissionLikeCpp::Admitted,
        CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
    );
    phases
        .lifecycle
        .spawned_guids_like_cpp
        .push((571, 0, npc_guid));
    let registry = PlayerRegistry::new();
    let summary = run_admitted_creature_smart_scripts_like_cpp(
        &phases,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );

    assert_eq!(
        *seen.lock().unwrap(),
        vec![(571, 44, true, 0x03), (571, 45, false, 0x04)]
    );
    assert_eq!(summary.state_mutations, 1);
    assert_eq!(summary.visibility_dirty_maps, vec![(571, 0)]);
}

#[test]
fn p2_96_update_template_and_start_closest_waypoint_resolve_closest_creature() {
    use crate::creature_text_catalogs::CreatureSummonTemplateCatalogsLikeCpp;
    use crate::smart_script_runtime::CreatureSmartScriptRuntimeStateLikeCpp;
    use crate::smart_script_world_effects::apply_smart_start_closest_waypoint_like_cpp;
    use std::collections::BTreeMap;
    use wow_entities::MovementGeneratorType;
    use wow_movement::{WaypointNode, WaypointPath};

    let mut mgr = MapManager::new(300_000, 10);
    let src = ObjectGuid::create_creature_like_cpp(0, 0, 9610, 1);
    let near = ObjectGuid::create_creature_like_cpp(0, 0, 9610, 2);
    let far = ObjectGuid::create_creature_like_cpp(0, 0, 9610, 3);
    for (g, x) in [(src, 0.0), (near, 4.0), (far, 15.0)] {
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(g);
        c.unit_mut().world_mut().object_mut().set_entry(9610);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(x, 0.0, 0.0, 0.0));
        c.unit_mut().set_max_health(500);
        c.unit_mut().set_health(500);
        mgr.create_world_map(0, 0)
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }

    let tmpl = CreatureTemplateLifecycleRecordLikeCpp {
        entry: 9611,
        ..Default::default()
    };
    let cats = CreatureSummonTemplateCatalogsLikeCpp {
        template_store: Arc::new(CreatureTemplateLifecycleStoreLikeCpp::from_templates([
            tmpl,
        ])),
        difficulty_store: Arc::new(CreatureDifficultyStoreLikeCpp::from_records([], |_| 1.0)),
        base_stats_store: Arc::new(CreatureBaseStatsStoreLikeCpp::from_records([])),
        health_rates: CreatureClassificationHealthRatesLikeCpp::default(),
        model_info_store: Arc::new(CreatureModelInfoStoreLikeCpp::from_entries([])),
        equipment_store: None,
        addon_store: None,
        chr_classes_store: None,
        power_type_store: None,
    };
    let closest = SmartTargetSpec {
        target_type: SmartTargetType::ClosestCreature,
        params: [9610, 50, 0, 0],
        position: Position::new(0.0, 0.0, 0.0, 0.0),
        invoker: None,
        stored: Vec::new(),
    };
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    apply_smart_update_template_like_cpp(
        &mut mgr,
        0,
        0,
        src,
        9611,
        false,
        &closest,
        Some(&cats),
        &[],
        &mut summary,
    );
    let map = mgr.find_map(0, 0).unwrap().map();
    assert_eq!(map.get_typed_creature(src).unwrap().entry(), 9610); // excludes self
    assert_eq!(map.get_typed_creature(near).unwrap().entry(), 9611);
    assert_eq!(map.get_typed_creature(far).unwrap().entry(), 9610);

    // StartClosestWaypoint targets `near` (now entry 9611) via ClosestCreature.
    let holder = SmartScriptHolder {
        entry_or_guid: 9611,
        source_type: SmartScriptType::Creature,
        event_id: 0,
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
        target_type: SmartTargetType::None as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let store = SmartScriptStore::from_rows(vec![holder]);
    let mut state = CreatureSmartScriptRuntimeStateLikeCpp::default();
    assert!(
        state
            .ensure_runtime((0, 0, near), 9611, 0, &store)
            .is_some()
    );
    let mut paths = BTreeMap::new();
    paths.insert(
        700,
        WaypointPath {
            id: 700,
            move_type: wow_movement::WaypointMoveType::Walk,
            follow_path_backwards_from_end_to_start: false,
            nodes: vec![WaypointNode {
                id: 1,
                position: Position::new(5.0, 0.0, 0.0, 0.0),
                orientation: None,
                delay_ms: 0,
                move_type: wow_movement::WaypointMoveType::Walk,
            }],
        },
    );
    let closest_near = SmartTargetSpec {
        params: [9611, 50, 0, 0],
        ..closest
    };
    apply_smart_start_closest_waypoint_like_cpp(
        &mut mgr,
        &state,
        0,
        0,
        src,
        [700, 0, 0, 0, 0, 0, 0],
        &closest_near,
        Some(&paths),
        &[],
        &mut summary,
    );
    let c_near = mgr
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(near)
        .unwrap();
    assert_eq!(
        c_near.default_movement_type(),
        MovementGeneratorType::Waypoint
    );
}
