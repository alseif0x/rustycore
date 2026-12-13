#![cfg(test)]

use super::*;

#[test]
fn movement_type_random_requires_positive_wander_distance_like_cpp() {
    assert_eq!(
        movement_type_like_cpp(1, 0, 0.0),
        MovementGeneratorType::Idle,
        "C++ Creature::Create forces RANDOM_MOTION_TYPE to IDLE_MOTION_TYPE when m_wanderDistance is zero"
    );
    assert_eq!(
        movement_type_like_cpp(1, 0, 7.5),
        MovementGeneratorType::Random,
        "C++ preserves RANDOM_MOTION_TYPE only when CreatureData::wander_distance is positive"
    );
}
#[test]
fn loaded_grid_db_backed_builder_maps_spawn_template_runtime_like_cpp() {
    let entry = 12_400;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 999,
        equipment_id: -7,
        wander_distance: 15.0,
        curhealth: 77,
        curmana: 33,
        movement_type: 2,
        npc_flags: Some(0x2_0000_0080),
        unit_flags: Some(wow_constants::UnitFlags::IMMUNE_TO_PC.bits()),
        unit_flags2: Some(wow_constants::UnitFlags2::IGNORE_REPUTATION.bits()),
        unit_flags3: Some(wow_constants::UnitFlags3::IGNORE_COMBAT.bits()),
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: wow_constants::CreatureFlightMovementType::CanFly as u8,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::AlwaysRun as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: "runtime-string".to_string(),
        spawn_time_secs: 300,
    };
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();
    let mut static_flags = [0; 8];
    static_flags[0] = wow_constants::creature::CreatureStaticFlags::NO_MELEE_FLEE.bits();

    let (template, resolved_spawn, runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store(entry),
        &db_backed_fallback_difficulty_store_with_loot(entry, static_flags, 21_779, 21_780, 13, 31),
        &db_backed_base_stats_store(),
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        2,
        9,
        123,
        true,
        None,
        &mut random,
    )
    .expect("DB-backed builder should compose resolver inputs");

    assert_eq!(template.entry, entry);
    assert_eq!(template.name, "DB Creature");
    assert_eq!(template.ai_name, "AggressorAI");
    assert_eq!(template.script_name, "npc_db_creature");
    assert_eq!(template.faction, 35);
    assert_eq!(template.trainer_class, 4);
    assert_eq!(template.npc_flags, 0x2_0000_0080);
    assert_eq!(template.spells[0..2], [10, 20]);
    assert_eq!(
        template.unit_flags,
        wow_constants::UnitFlags::IMMUNE_TO_PC.bits()
    );
    assert_eq!(
        template.unit_flags2, 0,
        "C++ ObjectMgr strips disallowed creature `unit_flags2` SQL bits before UpdateEntry"
    );
    assert_eq!(
        template.unit_flags3, 0,
        "C++ ObjectMgr strips disallowed creature `unit_flags3` SQL bits before UpdateEntry"
    );
    assert_eq!(template.static_flags[0], static_flags[0]);
    assert_eq!(template.loot_id, 21_779);
    assert_eq!(template.skin_loot_id, 21_780);
    assert_eq!((template.gold_min, template.gold_max), (13, 31));
    assert_eq!(template.difficulty_id, 2);
    assert_eq!(template.display_id, 999);
    assert_eq!(
        template.flight_movement_type,
        wow_constants::CreatureFlightMovementType::CanFly as u8
    );
    assert_eq!(
        template.random_movement_type,
        wow_constants::CreatureRandomMovementType::AlwaysRun as u8
    );
    assert_eq!(template.equipment_id, 0);
    assert_eq!(template.original_equipment_id, 0);
    assert_eq!(resolved_spawn.spawn_id, 70);
    assert_eq!(resolved_spawn.map_id, 571);
    assert_eq!(resolved_spawn.instance_id, 9);
    assert_eq!(resolved_spawn.phase_id, None);
    assert_eq!(resolved_spawn.phase_group, Some(6));
    assert_eq!(resolved_spawn.terrain_swap_map, None);
    assert_eq!(resolved_spawn.pool_id, None);
    assert_eq!(resolved_spawn.spawn_group_id, Some(22));
    assert!(resolved_spawn.respawn_compatibility_mode);
    assert_eq!(resolved_spawn.equipment_id, Some(0));
    assert_eq!(resolved_spawn.original_equipment_id, Some(0));
    assert_eq!(resolved_spawn.wander_distance, 15.0);
    assert_eq!(resolved_spawn.respawn_delay, 300);
    assert_eq!(resolved_spawn.respawn_time, 123);
    assert_eq!(resolved_spawn.string_id.as_deref(), Some("runtime-string"));
    assert!(resolved_spawn.add_to_map);
    assert_eq!(runtime.selected_level, 19);
    assert_eq!(runtime.selected_display_id, 999);
    assert_eq!(
        runtime.selected_model_dimensions,
        Some(CreatureModelDimensions {
            bounding_radius: 0.45,
            combat_reach: 1.75,
        })
    );
    assert_eq!(runtime.stats.max_health, 200);
    assert_eq!(runtime.stats.health, 200);
    assert_eq!(runtime.stats.max_power, 150);
    assert_eq!(runtime.stats.power, 150);
    assert_eq!(runtime.stats.min_damage, 20.0);
    assert_eq!(runtime.stats.max_damage, 30.0);
    assert_eq!(runtime.stats.combat_log.attack_power, 456);
    assert_eq!(runtime.stats.combat_log.ranged_attack_power, 789);
    assert_eq!(runtime.stats.combat_log.spell_power, 0);
    assert_eq!(runtime.stats.combat_log.armor, 123);

    let (default_loot_template, _, _) = build_loaded_grid_creature_inputs_from_db_like_cpp(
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
        9,
        123,
        true,
        None,
        &mut random,
    )
    .expect("missing difficulty rows should use C++'s zero-valued fallback record");
    assert_eq!(default_loot_template.loot_id, 0);
    assert_eq!(default_loot_template.skin_loot_id, 0);
    assert_eq!(default_loot_template.gold_min, 0);
    assert_eq!(default_loot_template.gold_max, 0);

    let chr_classes_store =
        ChrClassesStore::from_entries([wow_data::character_progression::ChrClassesEntry {
            id: 1,
            display_power: PowerType::Focus as u8,
            ..Default::default()
        }]);
    let power_type_store =
        PowerTypeStore::from_entries([wow_data::character_progression::PowerTypeEntry {
            id: 7_777,
            name_global_string_tag: String::new(),
            cost_global_string_tag: String::new(),
            power_type_enum: PowerType::Focus as i8,
            min_power: 0,
            max_base_power: 100,
            center_power: 0,
            default_power: 25,
            display_modifier: 1,
            regen_interrupt_time_ms: 0,
            regen_peace: 0.0,
            regen_combat: 0.0,
            flags: 0x0020 | 0x0080,
        }]);
    let (_, _, focus_runtime) =
        build_loaded_grid_creature_inputs_with_power_stores_from_db_like_cpp(
            &spawn,
            &runtime_row,
            &db_backed_template_store(entry),
            &db_backed_fallback_difficulty_store_with_loot(entry, static_flags, 0, 0, 0, 0),
            &db_backed_base_stats_store(),
            &CreatureClassificationHealthRatesLikeCpp::default(),
            &display_store,
            &model_store,
            &model_info_store,
            None,
            &CreatureAddonStoreLikeCpp::default(),
            Some(&chr_classes_store),
            Some(&power_type_store),
            2,
            9,
            123,
            true,
            None,
            &mut random,
        )
        .expect("DB-backed builder should seed a non-mana C++ creature power");
    assert_eq!(focus_runtime.stats.power_type, PowerType::Focus);
    assert_eq!(focus_runtime.stats.base_mana, 50);
    assert_eq!(focus_runtime.stats.max_power, 300);
    assert_eq!(focus_runtime.stats.power, 25);
}
#[test]
fn loaded_grid_db_backed_builder_applies_base_variance_before_final_ai_truncation_like_cpp() {
    let entry = 12_400;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 999,
        equipment_id: 0,
        wander_distance: 15.0,
        curhealth: 77,
        curmana: 33,
        movement_type: 2,
        npc_flags: None,
        unit_flags: None,
        unit_flags2: None,
        unit_flags3: None,
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: wow_constants::CreatureFlightMovementType::None as u8,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: String::new(),
        spawn_time_secs: 300,
    };
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    for (base_variance, expected_min, expected_max, expected_ai_bounds) in
        [(1.0, 2.0, 3.0, (2, 3)), (0.5, 1.5, 2.25, (1, 2))]
    {
        let (template, resolved_spawn, runtime) =
            build_loaded_grid_creature_inputs_from_db_like_cpp(
                &spawn,
                &runtime_row,
                &db_backed_template_store_with_regen_and_vehicle(entry, true, 0, base_variance),
                &CreatureDifficultyStoreLikeCpp::from_records(
                    [wow_data::CreatureDifficultyRecordLikeCpp {
                        damage_modifier: 1.0,
                        ..db_backed_difficulty_store(entry)
                            .get_like_cpp(entry, 2)
                            .clone()
                    }],
                    |_| 1.0,
                ),
                &CreatureBaseStatsStoreLikeCpp::from_records([(
                    19,
                    1,
                    wow_data::CreatureBaseStatsRecordLikeCpp {
                        base_health: [10, 20, 100],
                        base_mana: 50,
                        base_armor: 123,
                        attack_power: 14,
                        ranged_attack_power: 789,
                        base_damage: [1.0; 3],
                    },
                )]),
                &CreatureClassificationHealthRatesLikeCpp::default(),
                &display_store,
                &model_store,
                &model_info_store,
                None,
                &CreatureAddonStoreLikeCpp::default(),
                2,
                9,
                123,
                true,
                None,
                &mut random,
            )
            .expect("DB-backed builder should apply template BaseVariance");

        assert_eq!(runtime.stats.min_damage, expected_min);
        assert_eq!(runtime.stats.max_damage, expected_max);

        let resolved = CreatureLoadedGridLifecycleResolverLikeCpp::new(
            [template],
            [resolved_spawn],
            [(entry, runtime)],
        )
        .resolve_loaded_grid_creature_like_cpp(
            spawn.spawn_id,
            map_creature_guid(entry, 571, spawn.spawn_id as i64),
        )
        .expect("loaded-grid lifecycle should retain final AI damage truncation");
        assert_eq!(
            (
                resolved.creature.ai_ownership().min_damage,
                resolved.creature.ai_ownership().max_damage,
            ),
            expected_ai_bounds
        );
    }
}
#[test]
fn loaded_grid_db_backed_builder_sanitizes_sql_unit_flags_like_cpp() {
    let entry = 12_401;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 0,
        equipment_id: 0,
        wander_distance: 0.0,
        curhealth: 77,
        curmana: 33,
        movement_type: 0,
        npc_flags: None,
        unit_flags: Some(
            wow_constants::UnitFlags::SKINNABLE.bits()
                | wow_constants::UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT.bits()
                | wow_constants::UnitFlags::CAN_SWIM.bits(),
        ),
        unit_flags2: Some(
            wow_constants::UnitFlags2::FEIGN_DEATH.bits()
                | wow_constants::UnitFlags2::REGENERATE_POWER.bits()
                | wow_constants::UnitFlags2::CANNOT_TURN.bits(),
        ),
        unit_flags3: Some(
            wow_constants::UnitFlags3::IGNORE_COMBAT.bits()
                | wow_constants::UnitFlags3::FAKE_DEAD.bits()
                | wow_constants::UnitFlags3::AI_OBSTACLE.bits(),
        ),
        ground_movement_type: wow_constants::CreatureGroundMovementType::Run as u8,
        swim_allowed: true,
        flight_movement_type: 0,
        rooted: false,
        chase_movement_type: wow_constants::CreatureChaseMovementType::Run as u8,
        random_movement_type: wow_constants::CreatureRandomMovementType::Walk as u8,
        interaction_pause_timer_ms:
            wow_entities::DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
        string_id: String::new(),
        spawn_time_secs: 300,
    };
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    let (template, _, _) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store(entry),
        &db_backed_difficulty_store(entry),
        &db_backed_base_stats_store(),
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &CreatureAddonStoreLikeCpp::default(),
        2,
        9,
        123,
        true,
        None,
        &mut random,
    )
    .expect("DB-backed builder should sanitize SQL creature unit flags");

    assert_eq!(
        template.unit_flags,
        wow_constants::UnitFlags::CAN_SWIM.bits(),
        "C++ ObjectMgr strips disallowed creature `unit_flags` SQL bits"
    );
    assert_eq!(
        template.unit_flags2,
        (wow_constants::UnitFlags2::REGENERATE_POWER | wow_constants::UnitFlags2::CANNOT_TURN)
            .bits(),
        "C++ ObjectMgr strips FEIGN_DEATH but keeps allowed `unit_flags2` SQL bits"
    );
    assert_eq!(
        template.unit_flags3,
        (wow_constants::UnitFlags3::FAKE_DEAD | wow_constants::UnitFlags3::AI_OBSTACLE).bits(),
        "C++ ObjectMgr strips disallowed `unit_flags3` SQL bits and keeps allowed fake-dead/AI-obstacle bits"
    );
}
#[test]
fn loaded_grid_db_backed_builder_applies_creature_equipment_like_cpp() {
    let entry = 12_402;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 0,
        equipment_id: 6,
        wander_distance: 0.0,
        curhealth: 77,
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
        spawn_time_secs: 300,
    };
    let equipment_store = CreatureEquipmentStoreLikeCpp::from_entries([(
        entry,
        6,
        wow_data::CreatureEquipmentInfoLikeCpp {
            items: [
                wow_data::CreatureEquipmentItemLikeCpp {
                    item_id: 10_001,
                    appearance_mod_id: 3,
                    item_visual: 4,
                },
                wow_data::CreatureEquipmentItemLikeCpp {
                    item_id: 10_002,
                    appearance_mod_id: 5,
                    item_visual: 6,
                },
                wow_data::CreatureEquipmentItemLikeCpp::default(),
            ],
        },
    )]);
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    let (template, resolved_spawn, runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store(entry),
        &db_backed_difficulty_store(entry),
        &db_backed_base_stats_store(),
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        Some(&equipment_store),
        &CreatureAddonStoreLikeCpp::default(),
        2,
        9,
        123,
        true,
        None,
        &mut random,
    )
    .expect("DB-backed equipment should resolve");

    assert_eq!(
        runtime.selected_virtual_items,
        [(10_001, 3, 4), (10_002, 5, 6), (0, 0, 0)]
    );

    let guid = map_creature_guid(entry, 571, spawn.spawn_id as i64);
    let resolved = CreatureLoadedGridLifecycleResolverLikeCpp::new(
        [template],
        [resolved_spawn],
        [(entry, runtime)],
    )
    .resolve_loaded_grid_creature_like_cpp(spawn.spawn_id, guid)
    .expect("resolved equipment creature");
    let virtual_items = resolved.creature.unit().data().virtual_items;
    assert_eq!(virtual_items[0].item_id, 10_001);
    assert_eq!(virtual_items[0].item_appearance_mod_id, 3);
    assert_eq!(virtual_items[0].item_visual, 4);
    assert_eq!(virtual_items[1].item_id, 10_002);
    assert_eq!(virtual_items[1].item_appearance_mod_id, 5);
    assert_eq!(virtual_items[1].item_visual, 6);
    assert_eq!(virtual_items[2].item_id, 0);
}
#[test]
fn loaded_grid_db_backed_builder_resolves_creature_addon_fallback_like_cpp() {
    let entry = 12_401;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 999,
        equipment_id: 0,
        wander_distance: 5.0,
        curhealth: 10,
        curmana: 5,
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
    let addon_store = CreatureAddonStoreLikeCpp::from_rows_like_cpp(
        [wow_data::CreatureAddonRowLikeCpp {
            owner_id: spawn.spawn_id,
            path_id: 0,
            mount: 1234,
            stand_state: wow_constants::UnitStandStateType::Kneel as u8,
            anim_tier: 0,
            vis_flags: 0,
            sheath_state: 0,
            pvp_flags: wow_constants::UnitPvpFlags::PVP.bits(),
            emote: 77,
            ai_anim_kit: 0,
            movement_anim_kit: 0,
            melee_anim_kit: 0,
            visibility_distance_type: 0,
            auras: String::new(),
        }],
        [wow_data::CreatureAddonRowLikeCpp {
            owner_id: u64::from(entry),
            path_id: 0,
            mount: 5678,
            stand_state: wow_constants::UnitStandStateType::Sleep as u8,
            anim_tier: 0,
            vis_flags: 0,
            sheath_state: 0,
            pvp_flags: wow_constants::UnitPvpFlags::SANCTUARY.bits(),
            emote: 88,
            ai_anim_kit: 0,
            movement_anim_kit: 0,
            melee_anim_kit: 0,
            visibility_distance_type: 0,
            auras: String::new(),
        }],
        |spawn_id| spawn_id == spawn.spawn_id,
        |template_entry| template_entry == entry,
        |display_id| matches!(display_id, 1234 | 5678),
        |emote| matches!(emote, 77 | 88),
        |_| true,
        |_| false,
        |_| false,
        |_| 0,
        |_| Vec::new(),
        |_| 0,
    );
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    let (template, _, _) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store(entry),
        &db_backed_difficulty_store(entry),
        &db_backed_base_stats_store(),
        &CreatureClassificationHealthRatesLikeCpp::default(),
        &display_store,
        &model_store,
        &model_info_store,
        None,
        &addon_store,
        2,
        0,
        0,
        false,
        None,
        &mut random,
    )
    .expect("DB-backed builder should resolve addon fallback");

    assert_eq!(
        template.addon,
        Some(CreatureAddonLifecycleRecordLikeCpp {
            path_id: 0,
            mount_display_id: 1234,
            stand_state: wow_constants::UnitStandStateType::Kneel,
            vis_flags: 0,
            anim_tier: 0,
            sheath_state: wow_constants::SheathState::Unarmed,
            pvp_flags: wow_constants::UnitPvpFlags::PVP,
            emote: 77,
            ai_anim_kit_id: 0,
            movement_anim_kit_id: 0,
            melee_anim_kit_id: 0,
            visibility_distance_type: wow_entities::VisibilityDistanceTypeLikeCpp::Normal,
            auras: Vec::new(),
            aura_applications: Vec::new(),
        }),
        "C++ Creature::GetCreatureAddon prefers creature_addon by spawn id over template addon"
    );
}
#[test]
fn loaded_grid_db_backed_builder_regen_true_scales_max_and_current_health_like_cpp() {
    let entry = 12_405;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 999,
        equipment_id: 1,
        wander_distance: 0.0,
        curhealth: 77,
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
    let health_rates = CreatureClassificationHealthRatesLikeCpp {
        elite: 2.0,
        ..CreatureClassificationHealthRatesLikeCpp::default()
    };
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    let (_, _, runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store_with_regen(entry, true),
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
    .expect("regen=true should use health-rate-scaled max health");

    assert_eq!(runtime.stats.max_health, 400);
    assert_eq!(runtime.stats.health, 400);
    assert_eq!(runtime.stats.max_power, 150);
    assert_eq!(runtime.stats.power, 150);
}
#[test]
fn loaded_grid_db_backed_builder_flags5_no_health_regen_preserves_initial_stats_like_cpp() {
    let entry = 12_406;
    let spawn = db_backed_spawn(entry);
    let runtime_row = CreatureSpawnRuntimeRowLikeCpp {
        spawn_id: spawn.spawn_id,
        model_id: 999,
        equipment_id: 1,
        wander_distance: 0.0,
        curhealth: 77,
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
    let health_rates = CreatureClassificationHealthRatesLikeCpp {
        elite: 2.0,
        ..CreatureClassificationHealthRatesLikeCpp::default()
    };
    let mut static_flags = [0; 8];
    static_flags[4] = wow_constants::creature::CreatureStaticFlags5::NO_HEALTH_REGEN.bits();
    let (display_store, model_store) = empty_display_stores();
    let model_info_store = loaded_grid_model_info_store_like_cpp();
    let mut random = TestLoadedGridCreatureRandomLikeCpp::default();

    let (_, _, runtime) = build_loaded_grid_creature_inputs_from_db_like_cpp(
        &spawn,
        &runtime_row,
        &db_backed_template_store_with_regen(entry, false),
        &db_backed_difficulty_store_with_static_flags(entry, static_flags),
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
    .expect("flags5 NO_HEALTH_REGEN should preserve initial spawned stats");

    assert_eq!(runtime.stats.max_health, 400);
    assert_eq!(runtime.stats.health, runtime.stats.max_health);
    assert_eq!(runtime.stats.max_power, 150);
    assert_eq!(runtime.stats.power, runtime.stats.max_power);
    assert_ne!(runtime.stats.health, u64::from(runtime_row.curhealth) * 2);
    assert_ne!(
        runtime.stats.power,
        i32::try_from(runtime_row.curmana).unwrap()
    );
}
