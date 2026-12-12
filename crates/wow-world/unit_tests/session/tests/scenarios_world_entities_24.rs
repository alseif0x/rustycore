//! Session scenarios exercising the represented world entities responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::*;

#[test]
fn creature_spell_runtime_hooks_block_all_three_ai_cast_paths_like_cpp() {
    let (_aggro_manager, aggro_canonical, aggro_config, _) =
        creature_spell_bound_hook_tick_fixture_like_cpp("CombatAI", true, 70_203, 91_320, 91_321);
    let aggro =
        run_canonical_creature_spell_phase_for_test_like_cpp(&aggro_canonical, &aggro_config);
    assert_eq!(aggro.spell_runtime_hooks_unrepresented, 1);
    assert_eq!(aggro.casts_ready, 0);
    assert!(aggro.plan.events.is_empty());

    let (combat_manager, combat_canonical, combat_config, combat_creature_guid) =
        creature_spell_bound_hook_tick_fixture_like_cpp("CombatAI", false, 70_204, 91_322, 91_323);
    let initialized =
        run_canonical_creature_spell_phase_for_test_like_cpp(&combat_canonical, &combat_config);
    assert_eq!(initialized.schedules_initialized, 1);
    assert_eq!(initialized.spell_runtime_hooks_unrepresented, 0);
    combat_manager
        .lock()
        .unwrap()
        .find_creature_mut(0, 0, combat_creature_guid)
        .unwrap()
        .backdate_runtime_clock_for_test(Duration::from_secs(60));
    let combat =
        run_canonical_creature_spell_phase_for_test_like_cpp(&combat_canonical, &combat_config);
    assert_eq!(combat.spell_runtime_hooks_unrepresented, 1);
    assert_eq!(combat.casts_ready, 0);
    assert!(combat.plan.events.is_empty());
    assert!(
        combat_manager
            .lock()
            .unwrap()
            .find_creature(0, 0, combat_creature_guid)
            .unwrap()
            .creature_spell_due_in_ms_for_test(0)
            .is_some(),
        "CombatAI re-schedules after a failed DoCast attempt in C++"
    );

    let (_turret_manager, turret_canonical, turret_config, _) =
        creature_spell_bound_hook_tick_fixture_like_cpp("TurretAI", false, 70_205, 91_324, 91_325);
    let turret =
        run_canonical_creature_spell_phase_for_test_like_cpp(&turret_canonical, &turret_config);
    assert_eq!(turret.spell_runtime_hooks_unrepresented, 1);
    assert_eq!(turret.casts_ready, 0);
    assert!(turret.plan.events.is_empty());
}
#[test]
fn creature_spell_runtime_blocks_required_area_and_aura_restrictions_like_cpp() {
    let area_spell_id = 70_207_u32;
    let (_area_manager, area_canonical, mut area_config, _) =
        creature_spell_bound_hook_tick_fixture_like_cpp(
            "CombatAI",
            true,
            area_spell_id as i32,
            91_328,
            91_329,
        );
    area_config.spell_script_exact_spell_ids_like_cpp = Some(Arc::new(BTreeSet::new()));
    area_config.spell_casting_requirements_store = Some(Arc::new(
        wow_data::SpellCastingRequirementsStore::from_entries([
            wow_data::SpellCastingRequirementsEntry {
                id: 1,
                spell_id: area_spell_id as i32,
                facing_caster_flags: 0,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: 42,
                required_aura_vision: 0,
                requires_spell_focus: 0,
            },
        ]),
    ));
    let area = run_canonical_creature_spell_phase_for_test_like_cpp(&area_canonical, &area_config);
    assert_eq!(area.spell_casting_requirements_unrepresented, 1);
    assert_eq!(area.casts_ready, 0);
    assert!(area.plan.events.is_empty());

    let aura_spell_id = 70_208_u32;
    let (_aura_manager, aura_canonical, mut aura_config, _) =
        creature_spell_bound_hook_tick_fixture_like_cpp(
            "TurretAI",
            false,
            aura_spell_id as i32,
            91_330,
            91_331,
        );
    aura_config.spell_script_exact_spell_ids_like_cpp = Some(Arc::new(BTreeSet::new()));
    aura_config.spell_aura_restrictions_store = Some(Arc::new(
        wow_data::SpellAuraRestrictionsStore::from_entries([
            wow_data::SpellAuraRestrictionsEntry {
                id: 1,
                difficulty_id: 0,
                caster_aura_state: 0,
                target_aura_state: 0,
                exclude_caster_aura_state: 0,
                exclude_target_aura_state: 0,
                caster_aura_spell: 0,
                target_aura_spell: 123,
                exclude_caster_aura_spell: 0,
                exclude_target_aura_spell: 0,
                spell_id: aura_spell_id,
            },
        ]),
    ));
    let aura = run_canonical_creature_spell_phase_for_test_like_cpp(&aura_canonical, &aura_config);
    assert_eq!(aura.spell_effects_unrepresented, 1);
    assert_eq!(aura.casts_ready, 0);
    assert!(aura.plan.events.is_empty());
}
#[test]
fn creature_spell_disable_row_blocks_runtime_plan_like_cpp() {
    let (_manager, canonical, mut config, _) =
        creature_spell_bound_hook_tick_fixture_like_cpp("CombatAI", true, 70_206, 91_326, 91_327);
    config.spell_script_exact_spell_ids_like_cpp = Some(Arc::new(BTreeSet::new()));
    let (disable_mgr, report) = wow_data::DisableMgrLikeCpp::from_rows_like_cpp(
        [wow_data::DisableDbRowLikeCpp {
            source_type: wow_data::DISABLE_TYPE_SPELL,
            entry: 70_206,
            flags: wow_data::SPELL_DISABLE_CREATURE,
            params_0: String::new(),
            params_1: String::new(),
        }],
        wow_data::DisableMgrRefsLikeCpp::default(),
    );
    assert_eq!(report.loaded_count, 1);
    config.disable_mgr = Some(Arc::new(disable_mgr));

    let outcome = run_canonical_creature_spell_phase_for_test_like_cpp(&canonical, &config);
    assert_eq!(outcome.spells_disabled, 1);
    assert_eq!(outcome.casts_ready, 0);
    assert!(outcome.plan.events.is_empty());
}
#[test]
fn creature_spell_fanout_uses_canonical_commit_snapshot_like_cpp() {
    let manager = shared_map_manager();
    let canonical = Arc::clone(&manager);
    let (mut session, _, _) = make_session();
    let creature_guid = test_creature_guid(91_318);
    let victim_guid = ObjectGuid::create_player(1, 91_319);
    let spell_id = 70_106_i32;
    let legacy_position = Position::new(10.0, 10.0, 0.0, 0.0);
    let canonical_position = Position::new(40.0, 10.0, 0.0, 0.0);
    let canonical_victim_position = Position::new(41.0, 10.0, 0.0, 0.0);

    add_canonical_creature_spell_test_pair_like_cpp(&canonical, creature_guid, victim_guid);
    register_test_creature_mirrored_like_cpp(
        &mut session,
        manager.clone(),
        &canonical,
        creature_guid,
        25,
    );
    session
        .mutate_world_creature(creature_guid, |creature| {
            assert_eq!(creature.position(), legacy_position);
            creature
                .unit_mut()
                .world_mut()
                .set_visibility_distance_override_like_cpp(
                    wow_entities::VisibilityDistanceTypeLikeCpp::Tiny,
                );
            creature.set_ai_identity_names_runtime_like_cpp("CombatAI", String::new());
            creature.unit_mut().set_health(17);
            creature.set_power_type(PowerType::Energy);
            creature.unit_mut().set_max_power(PowerType::Energy, 100);
            creature.unit_mut().set_power(PowerType::Energy, 19);
            creature.set_combat_log_stats_like_cpp(wow_entities::CreatureCombatLogStatsLikeCpp {
                attack_power: 911,
                ranged_attack_power: 922,
                spell_power: 933,
                armor: 944,
            });
            creature.set_spell(0, u32::try_from(spell_id).unwrap());
            creature.enter_combat(victim_guid);
        })
        .unwrap();
    // Registration mirrors the legacy creature into the canonical map, so
    // establish the diverging canonical commit snapshot afterwards.
    {
        let mut canonical = canonical.lock().unwrap();
        let map = canonical.find_map_mut(0, 0).unwrap().map_mut();
        map.relocate_map_object_like_cpp(creature_guid, canonical_position)
            .unwrap();
        map.relocate_map_object_like_cpp(victim_guid, canonical_victim_position)
            .unwrap();
        let caster = map.get_typed_creature_mut(creature_guid).unwrap();
        caster
            .unit_mut()
            .world_mut()
            .set_visibility_distance_override_like_cpp(
                wow_entities::VisibilityDistanceTypeLikeCpp::Large,
            );
        caster.unit_mut().set_max_health(5_000);
        caster.unit_mut().set_health(4_321);
        caster.set_power_type(PowerType::Rage);
        caster.unit_mut().set_max_power(PowerType::Rage, 100);
        caster.unit_mut().set_power(PowerType::Rage, 55);
        caster.set_combat_log_stats_like_cpp(wow_entities::CreatureCombatLogStatsLikeCpp {
            attack_power: 111,
            ranged_attack_power: 222,
            spell_power: 333,
            armor: 444,
        });
    }
    let config = creature_ai_spell_test_config_like_cpp(
        creature_ai_test_spell_info_like_cpp(spell_id, 6, 0),
        true,
        30.0,
    );

    let cast = run_canonical_creature_spell_phase_for_test_like_cpp(&canonical, &config);

    assert_eq!(cast.canonical_cast_preconditions_passed, 1);
    let [event] = cast.plan.events.as_slice() else {
        panic!("one committed creature cast expected: {cast:?}");
    };
    let crate::runtime_plan::RecipientRule::NearbyVisibleDurableSpellCast {
        source_position,
        range,
        full_go_packet_bytes,
        ..
    } = &event.recipients
    else {
        panic!("committed cast must use the atomic fanout rule");
    };
    assert_eq!(*source_position, canonical_position);
    assert_ne!(*source_position, legacy_position);
    assert_eq!(
        *range,
        wow_entities::VisibilityDistanceTypeLikeCpp::Large.distance_like_cpp(),
        "fanout range must come from the same canonical caster snapshot"
    );
    assert_eq!(
        decode_creature_spell_full_log_like_cpp(full_go_packet_bytes),
        wow_packet::packets::spell::SpellCastLogData {
            health: 4_321,
            attack_power: 111,
            spell_power: 333,
            armor: 444,
            power_data: vec![wow_packet::packets::spell::SpellLogPowerData {
                power_type: PowerType::Rage as i32,
                amount: 55,
                cost: 0,
            }],
        },
        "full GO must be built from the same canonical caster snapshot, not the legacy mirror"
    );
}
