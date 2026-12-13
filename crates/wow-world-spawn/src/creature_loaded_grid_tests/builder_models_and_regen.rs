//! Creature loaded-grid builder display-model, regen, and lifecycle tests.

use super::*;

#[test]
fn loaded_grid_builder_handles_missing_template_and_difficulty_like_cpp() {
    let entry = 12_401;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 0,
        equipment_id: 1,
        wander_distance: 0.0,
        curhealth: 0,
        curmana: 0,
        movement_type: 0,
        npc_flags: None,
        unit_flags: None,
        unit_flags2: None,
        unit_flags3: None,
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: 0,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: String::new(),
        spawn_time_secs: 10,
    };
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    assert_eq!(
        build_loaded_grid_creature_inputs_from_db_like_cpp(
            &spawn,
            &runtime_row,
            &CreatureTemplateLifecycleStoreLikeCpp::default(),
            &db_backed_difficulty_store(entry),
            &db_backed_base_stats_store(),
            &CreatureClassificationHealthRatesLikeCpp::default(),
            &display_store,
            &model_store,
            &model_info_store,
            None,
            &CreatureAddonStoreLikeCpp::default(),
            2,
            0,
            0,
            false,
            None,
            &mut random,
        ),
        Err(CreatureLoadedGridResolveErrorLikeCpp::MissingTemplate { entry })
    );
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();
    let (template, _, runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store(entry),
        &CreatureDifficultyStoreLikeCpp::default(),
        &db_backed_base_stats_store(),
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        2,
        0,
        0,
        false,
        None,
        &mut random,
    )
    .expect("C++ uses its static level-1 difficulty defaults when no row exists");
    assert_eq!((template.min_level, template.max_level), (1, 1));
    assert_eq!(template.static_flags, [0; 8]);
    assert_eq!(template.type_flags, 0);
    assert_eq!((template.loot_id, template.skin_loot_id), (0, 0));
    assert_eq!((template.gold_min, template.gold_max), (0, 0));
    assert_eq!(runtime.selected_level, 1);
}
#[test]
fn loaded_grid_db_backed_builder_uses_cpp_display_model_and_full_health_fallback_like_cpp() {
    let entry = 12_402;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 0,
        equipment_id: 3,
        wander_distance: 0.0,
        curhealth: 0,
        curmana: 0,
        movement_type: 0,
        npc_flags: None,
        unit_flags: None,
        unit_flags2: None,
        unit_flags3: None,
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: 0,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: String::new(),
        spawn_time_secs: 20,
    };
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();
    let (resolved_template, resolved_spawn, runtime) =
        build_loaded_grid_creature_inputs_from_db_like_cpp(
            &spawn,
            &runtime_row,
            &db_backed_template_store(entry),
            &CreatureDifficultyStoreLikeCpp::from_records(
                [wow_data::CreatureDifficultyRecordLikeCpp {
                    min_level: 19,
                    max_level: 19,
                    ..db_backed_difficulty_store(entry)
                        .get_like_cpp(entry, 2)
                        .clone()
                }],
                |_| 1.0,
            ),
            &db_backed_base_stats_store(),
            &CreatureClassificationHealthRatesLikeCpp::default(),
            &display_store,
            &model_store,
            &model_info_store,
            None,
            &CreatureAddonStoreLikeCpp::default(),
            2,
            0,
            0,
            false,
            None,
            &mut random,
        )
        .expect("first template model/full health fallback should resolve");

    assert_eq!(runtime.selected_display_id, 111);
    assert_eq!(
        runtime.selected_model_dimensions,
        Some(CreatureModelDimensions {
            bounding_radius: 0.70,
            combat_reach: 1.50,
        })
    );
    assert_eq!(runtime.stats.health, runtime.stats.max_health);
    assert_eq!(runtime.stats.power, runtime.stats.max_power);
    assert_eq!(
        resolved_template.corpse_delay, DEFAULT_CORPSE_DELAY_SECS,
        "C++ Creature constructor keeps a 60-second corpse delay for DB spawns"
    );
    assert_eq!(resolved_spawn.string_id.as_deref(), Some("spawn-string"));
    assert!(!resolved_spawn.add_to_map);
}
#[test]
fn loaded_grid_db_backed_builder_uses_weighted_cpp_display_model_like_cpp() {
    let entry = 12_407;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 0,
        equipment_id: 0,
        wander_distance: 0.0,
        curhealth: 0,
        curmana: 0,
        movement_type: 0,
        npc_flags: None,
        unit_flags: None,
        unit_flags2: None,
        unit_flags3: None,
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: 0,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: String::new(),
        spawn_time_secs: 20,
    };
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp {
        weighted_model_roll: 50.01,
        ..TestLoadedGridCreatureRandomLikeCpp::default()
    };

    let (_, _, runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store(entry),
        &CreatureDifficultyStoreLikeCpp::from_records(
            [wow_data::CreatureDifficultyRecordLikeCpp {
                min_level: 19,
                max_level: 19,
                ..db_backed_difficulty_store(entry)
                    .get_like_cpp(entry, 2)
                    .clone()
            }],
            |_| 1.0,
        ),
        &db_backed_base_stats_store(),
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        2,
        0,
        0,
        false,
        None,
        &mut random,
    )
    .expect("weighted C++ display model should resolve");

    assert_eq!(runtime.selected_display_id, 222);
    assert_eq!(
        runtime.selected_model_dimensions,
        Some(CreatureModelDimensions {
            bounding_radius: 0.90,
            combat_reach: 2.25,
        })
    );
}
#[test]
fn loaded_grid_db_backed_builder_regen_false_preserves_zero_health_and_db_mana_like_cpp() {
    let entry = 12_403;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 0,
        equipment_id: 3,
        wander_distance: 0.0,
        curhealth: 0,
        curmana: 33,
        movement_type: 0,
        npc_flags: None,
        unit_flags: None,
        unit_flags2: None,
        unit_flags3: None,
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: 0,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: String::new(),
        spawn_time_secs: 20,
    };
    let (display_store, model_store) = empty_display_stores();
    let health_rates = CreatureClassificationHealthRatesLikeCpp {
        elite: 2.0,
        ..CreatureClassificationHealthRatesLikeCpp::default()
    };
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    let (_, _, runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store_with_regen(entry, false),
        &db_backed_difficulty_store(entry),
        &db_backed_base_stats_store(),
        &health_rates,
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        2,
        0,
        0,
        false,
        None,
        &mut random,
    )
    .expect("regen=false zero current health should preserve dead DB health");

    assert_eq!(runtime.stats.max_health, 400);
    assert_eq!(runtime.stats.health, 0);
    assert_eq!(runtime.stats.max_power, 150);
    assert_eq!(runtime.stats.power, 33);
}
#[test]
fn loaded_grid_db_backed_builder_regen_false_scales_current_health_and_min_one_like_cpp() {
    let entry = 12_404;
    let spawn = db_backed_spawn(entry);
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();
    let health_rates = CreatureClassificationHealthRatesLikeCpp {
        elite: 0.25,
        ..CreatureClassificationHealthRatesLikeCpp::default()
    };

    let low_health_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 0,
        equipment_id: 3,
        wander_distance: 0.0,
        curhealth: 1,
        curmana: 44,
        movement_type: 0,
        npc_flags: None,
        unit_flags: None,
        unit_flags2: None,
        unit_flags3: None,
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: 0,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: String::new(),
        spawn_time_secs: 20,
    };
    let (_, _, low_health_runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &low_health_row,
        &db_backed_template_store_with_regen(entry, false),
        &db_backed_difficulty_store(entry),
        &db_backed_base_stats_store(),
        &health_rates,
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        2,
        0,
        0,
        false,
        None,
        &mut random,
    )
    .expect("regen=false non-zero current health should min-clamp after scaling");
    assert_eq!(low_health_runtime.stats.max_health, 50);
    assert_eq!(low_health_runtime.stats.health, 1);
    assert_eq!(low_health_runtime.stats.power, 44);

    let scaled_health_row = CreatureSpawnRuntimeRowLikeCpp {
        curhealth: 80,
        curmana: 55,
        ..low_health_row
    };
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();
    let (_, _, scaled_health_runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &scaled_health_row,
        &db_backed_template_store_with_regen(entry, false),
        &db_backed_difficulty_store(entry),
        &db_backed_base_stats_store(),
        &health_rates,
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        2,
        0,
        0,
        false,
        None,
        &mut random,
    )
    .expect("regen=false current health should scale by classification health rate");
    assert_eq!(scaled_health_runtime.stats.max_health, 50);
    assert_eq!(scaled_health_runtime.stats.health, 20);
    assert_eq!(scaled_health_runtime.stats.power, 55);
}
#[test]
fn loaded_grid_db_backed_builder_preserves_vehicle_template_id_like_cpp() {
    let entry = 12_407;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 999,
        equipment_id: 1,
        wander_distance: 0.0,
        curhealth: 0,
        curmana: 0,
        movement_type: 0,
        npc_flags: None,
        unit_flags: None,
        unit_flags2: None,
        unit_flags3: None,
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: 0,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: String::new(),
        spawn_time_secs: 20,
    };
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    let (template, _, _) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store_with_regen_and_vehicle(entry, true, 77, 0.0),
        &db_backed_difficulty_store(entry),
        &db_backed_base_stats_store(),
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        2,
        0,
        0,
        false,
        None,
        &mut random,
    )
    .expect("DB-backed vehicle template should compose resolver inputs");

    assert_eq!(template.vehicle_id, Some(77));
}
#[test]
fn loaded_grid_creature_lifecycle_resolver_maps_spawn_template_and_selection_like_cpp() {
    let entry = 12_345;
    let resolver = CreatureLoadedGridLifecycleResolverLikeCpp::new(
        [template(entry)],
        [spawn(55, entry, true)],
        [selection(entry)],
    );

    let map_object_guid = map_creature_guid(entry, 571, 55);
    let resolved = resolver
        .resolve_loaded_grid_creature_like_cpp(55, map_object_guid)
        .expect("resolver should build lifecycle record");
    let record = &resolved.lifecycle_record;
    let creature = &resolved.creature;
    let metadata = creature.lifecycle_metadata();

    assert_eq!(record.create.entry, entry);
    assert_eq!(record.create.guid, map_object_guid);
    assert_eq!(record.create.guid.high_type(), HighGuid::Creature);
    assert_eq!(u32::from(record.create.guid.map_id()), 571);
    assert_eq!(record.create.template.original_entry, entry - 1);
    assert_eq!(record.create.template.ai_name, "SmartAI");
    assert_eq!(record.create.template.script_name, "npc_loaded_grid_test");
    assert_eq!(record.create.template.required_expansion, 2);
    assert_eq!(record.create.template.npc_flags, 0x1_0000_0040);
    assert_eq!(
        record.create.template.damage_school,
        wow_constants::spell::SpellSchools::Fire as u8
    );
    assert_eq!(
        record.create.template.unit_flags,
        wow_constants::UnitFlags::IMMUNE_TO_NPC.bits()
    );
    assert_eq!(
        record.create.template.unit_flags2,
        wow_constants::UnitFlags2::FEIGN_DEATH.bits()
    );
    assert_eq!(
        record.create.template.unit_flags3,
        wow_constants::UnitFlags3::AI_OBSTACLE.bits()
    );
    assert_eq!(record.create.map_id, 571);
    assert_eq!(record.create.instance_id, 9);
    assert_eq!(record.spawn.spawn_id, 55);
    assert_eq!(record.spawn.position, position(100.0, 200.0, 30.0, 1.57));
    assert_eq!(
        record.spawn.home_position,
        position(101.0, 201.0, 31.0, 2.57)
    );
    assert_eq!(record.spawn.respawn_delay, 300);
    assert_eq!(record.spawn.respawn_time, 123_456);
    assert_eq!(
        record.spawn.movement_type,
        MovementGeneratorType::Waypoint,
        "C++ preserves spawn MovementType=WAYPOINT_MOTION_TYPE when no spawn-addon PathId=0 downgrade applied"
    );
    assert_eq!(
        record.spawn.string_id.as_deref(),
        Some("loaded_grid_string")
    );
    assert_eq!(record.spawn.spawn_group_id, Some(8));
    assert_eq!(record.spawn.pool_id, Some(9));
    assert!(record.spawn.inactive_by_spawn_group);
    assert!(record.spawn.duplicate_spawn_found);
    assert_eq!(record.spawn.equipment_id, Some(4));
    assert_eq!(record.spawn.original_equipment_id, Some(-4));
    assert_eq!(record.create.selected_level, 19);
    assert_eq!(record.create.stats.health, 777);
    assert_eq!(record.create.selected_display_id, 9002);
    assert_eq!(record.create.selected_model_dimensions, None);

    assert_eq!(metadata.ai_name, "SmartAI");
    assert_eq!(metadata.script_name, "npc_loaded_grid_test");
    assert_eq!(metadata.required_expansion, 2);
    assert_eq!(metadata.spawn_id, 55);
    assert_eq!(metadata.spawn_map_id, 571);
    assert_eq!(metadata.spawn_instance_id, 9);
    assert_eq!(metadata.spawn_position, position(100.0, 200.0, 30.0, 1.57));
    assert_eq!(metadata.home_position, position(101.0, 201.0, 31.0, 2.57));
    assert_eq!(metadata.phase_id, Some(5));
    assert_eq!(metadata.terrain_swap_map, Some(7));
    assert_eq!(
        metadata.spawn_group_name.as_deref(),
        Some("wintergrasp-test")
    );
    assert_eq!(metadata.pool_id, Some(9));
    assert!(!metadata.is_spawn_active);
    assert!(metadata.inactive_by_spawn_group);
    assert!(metadata.duplicate_spawn_found);
    assert_eq!(metadata.equipment_id, 4);
    assert_eq!(metadata.original_equipment_id, -4);
    assert_eq!(
        creature.melee_damage_school_mask(),
        1 << (wow_constants::spell::SpellSchools::Fire as u8)
    );
    assert_eq!(creature.ai_current_health(), 777);
    assert_eq!(creature.ai_max_health(), 1_234);
    assert_eq!(creature.ai_level(), 19);
    assert_eq!(creature.unit().npc_flags_like_cpp(), [0x40, 0x1]);
    assert_eq!(
        creature.unit().unit_flags_like_cpp(),
        wow_constants::UnitFlags::IMMUNE_TO_NPC
    );
    assert_eq!(
        creature.unit().unit_flags2_like_cpp(),
        wow_constants::UnitFlags2::FEIGN_DEATH
    );
    assert_eq!(
        creature.unit().unit_flags3_like_cpp(),
        wow_constants::UnitFlags3::AI_OBSTACLE
    );
    assert!(resolved.map_insertion_requested);
    assert!(resolved.map_object_record.is_some());
    assert!(
        resolved
            .map_object_record
            .as_ref()
            .and_then(MapObjectRecord::creature)
            .is_some()
    );
}
