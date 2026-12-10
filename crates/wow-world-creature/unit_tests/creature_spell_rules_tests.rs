// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Session-free creature AI spell metadata, restriction, visual, hit-profile,
//! and wire-topology tests migrated from `wow-world` under `#1441` T1.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use wow_constants::PowerType;
use wow_core::ObjectGuid;
use wow_data::{
    ConditionEntriesByTypeStore, DifficultyEntry, DifficultyStore, SpellChainStoreLikeCpp,
    SpellLinkedStoreLikeCpp,
};
use wow_world_entities::creature_aggro_contracts::CreatureSpellTargetHitResultLikeCpp;
use wow_world_entities::creature_spell_metadata::{
    CreatureAiSpellTargetLikeCpp, creature_ai_spell_is_combat_forbidden_like_cpp,
    creature_ai_spell_target_like_cpp, creature_ai_spell_x_spell_visual_id_like_cpp,
};
use wow_world_entities::creature_spell_planning::{
    CreatureAiSpellRepresentationRejectionLikeCpp,
    creature_ai_spell_requires_projectile_payload_like_cpp,
    creature_ai_spell_single_unit_topology_like_cpp,
};
use wow_world_entities::creature_spell_publication::{
    CreatureSpellHitProfileLikeCpp, creature_spell_cast_log_data_like_cpp,
    represented_creature_spell_hit_profile_like_cpp, resolve_creature_spell_hit_profile_like_cpp,
};
use wow_world_test_support::creature_ai::{
    creature_ai_spell_test_config_like_cpp, creature_ai_test_spell_info_like_cpp,
    represented_creature_spell_test_attributes_like_cpp,
};
use wow_world_test_support::map_objects::test_creature_guid;

#[test]
fn creature_ai_spell_peaceful_only_attribute_is_rejected_in_combat_like_cpp() {
    const SPELL_ID: u32 = 70_188;
    let mut config = creature_ai_spell_test_config_like_cpp(
        creature_ai_test_spell_info_like_cpp(SPELL_ID as i32, 6, 0),
        false,
        30.0,
    );
    assert!(!creature_ai_spell_is_combat_forbidden_like_cpp(
        SPELL_ID, 0, &config
    ));
    let mut attributes = represented_creature_spell_test_attributes_like_cpp(true);
    attributes[0] |= wow_data::spell::attributes::SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL;
    Arc::get_mut(config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_spell_misc_attributes_like_cpp(SPELL_ID as i32, attributes);
    assert!(creature_ai_spell_is_combat_forbidden_like_cpp(
        SPELL_ID, 0, &config
    ));
}

#[test]
fn creature_ai_spell_shapeshift_masks_fail_closed_like_cpp() {
    const SPELL_ID: u32 = 70_187;
    let mut config = creature_ai_spell_test_config_like_cpp(
        creature_ai_test_spell_info_like_cpp(SPELL_ID as i32, 6, 0),
        false,
        30.0,
    );
    assert!(config.spell_has_no_unrepresented_shapeshift_requirements_like_cpp(SPELL_ID));
    Arc::get_mut(config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_spell_shapeshift_masks_like_cpp(SPELL_ID as i32, 1 << 4, 0);
    assert!(
        !config.spell_has_no_unrepresented_shapeshift_requirements_like_cpp(SPELL_ID),
        "non-neutral C++ stance authority must not reach START/GO"
    );
    config.spell_store = None;
    assert!(
        !config.spell_has_no_unrepresented_shapeshift_requirements_like_cpp(SPELL_ID),
        "missing shapeshift authority remains fail-closed"
    );
}

#[test]
fn creature_ai_spell_ignore_los_attribute_uses_exact_cpp_bit() {
    let mut attributes = represented_creature_spell_test_attributes_like_cpp(true);
    assert_eq!(
        attributes[2] & wow_data::spell::attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT,
        0
    );
    attributes[2] |= wow_data::spell::attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT;
    assert_ne!(
        attributes[2] & wow_data::spell::attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT,
        0
    );
    assert_eq!(
        wow_data::spell::attributes::SPELL_ATTR2_IGNORE_LINE_OF_SIGHT,
        0x0000_0004
    );
}

#[test]
fn creature_spell_casting_and_aura_restrictions_fail_closed_like_cpp() {
    const SPELL_ID: u32 = 70_190;
    let base = creature_ai_spell_test_config_like_cpp(
        creature_ai_test_spell_info_like_cpp(SPELL_ID as i32, 6, 0),
        false,
        30.0,
    );
    assert!(base.spell_has_no_unrepresented_casting_requirements_like_cpp(SPELL_ID));
    assert!(base.spell_has_no_unrepresented_aura_restrictions_like_cpp(SPELL_ID, 0));

    let mut missing = base.clone();
    missing.spell_casting_requirements_store = None;
    missing.spell_aura_restrictions_store = None;
    assert!(!missing.spell_has_no_unrepresented_casting_requirements_like_cpp(SPELL_ID));
    assert!(!missing.spell_has_no_unrepresented_aura_restrictions_like_cpp(SPELL_ID, 0));

    let mut required_area = base.clone();
    required_area.spell_casting_requirements_store = Some(Arc::new(
        wow_data::SpellCastingRequirementsStore::from_entries([
            wow_data::SpellCastingRequirementsEntry {
                id: 1,
                spell_id: SPELL_ID as i32,
                facing_caster_flags: 0,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: 42,
                required_aura_vision: 0,
                requires_spell_focus: 0,
            },
        ]),
    ));
    assert!(
        !required_area.spell_has_no_unrepresented_casting_requirements_like_cpp(SPELL_ID),
        "C++ SpellInfo::CheckLocation must reject an unevaluated RequiredAreasID"
    );

    let mut required_spell_focus = base.clone();
    required_spell_focus.spell_casting_requirements_store = Some(Arc::new(
        wow_data::SpellCastingRequirementsStore::from_entries([
            wow_data::SpellCastingRequirementsEntry {
                id: 2,
                spell_id: SPELL_ID as i32,
                facing_caster_flags: 0,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: 0,
                required_aura_vision: 0,
                requires_spell_focus: 181,
            },
        ]),
    ));
    assert!(
        !required_spell_focus.spell_has_no_unrepresented_casting_requirements_like_cpp(SPELL_ID),
        "C++ Spell::CheckCast must reject an unevaluated required spell focus"
    );

    let mut required_aura = base;
    required_aura.spell_aura_restrictions_store = Some(Arc::new(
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
                spell_id: SPELL_ID,
            },
        ]),
    ));
    assert!(
        !required_aura.spell_has_no_unrepresented_aura_restrictions_like_cpp(SPELL_ID, 0),
        "required/excluded aura state is not represented by the bounded AI cast"
    );
}

#[test]
fn creature_spell_runtime_hook_authority_rejects_every_binding_source_like_cpp() {
    const ROOT_SPELL_ID: u32 = 70_200;
    const CANDIDATE_SPELL_ID: u32 = 70_201;
    const LINKED_EFFECT_SPELL_ID: u32 = 70_202;

    let base = creature_ai_spell_test_config_like_cpp(
        creature_ai_test_spell_info_like_cpp(CANDIDATE_SPELL_ID as i32, 6, 0),
        false,
        30.0,
    );
    assert!(base.spell_has_no_unrepresented_runtime_hooks_like_cpp(CANDIDATE_SPELL_ID));

    for missing_authority in 0..7 {
        let mut config = base.clone();
        match missing_authority {
            0 => config.spell_script_exact_spell_ids_like_cpp = None,
            1 => config.spell_script_all_rank_root_spell_ids_like_cpp = None,
            2 => config.legacy_spell_script_spell_ids_like_cpp = None,
            3 => config.spell_linked_rejected_trigger_spell_ids_like_cpp = None,
            4 => config.spell_chain_store = None,
            5 => config.spell_linked_store = None,
            6 => config.spell_condition_store = None,
            _ => unreachable!(),
        }
        assert!(
            !config.spell_has_no_unrepresented_runtime_hooks_like_cpp(CANDIDATE_SPELL_ID),
            "missing runtime-hook authority source {missing_authority} must fail closed"
        );
    }

    let mut exact = base.clone();
    exact.spell_script_exact_spell_ids_like_cpp =
        Some(Arc::new(BTreeSet::from([CANDIDATE_SPELL_ID])));
    assert!(!exact.spell_has_no_unrepresented_runtime_hooks_like_cpp(CANDIDATE_SPELL_ID));

    let mut all_ranks = base.clone();
    all_ranks.spell_chain_store = Some(Arc::new(
        SpellChainStoreLikeCpp::from_skill_line_ability_supercedes_like_cpp(
            [wow_data::SpellRankEdgeLikeCpp {
                spell_id: CANDIDATE_SPELL_ID,
                supercedes_spell_id: ROOT_SPELL_ID,
            }],
            |_| true,
        ),
    ));
    all_ranks.spell_script_all_rank_root_spell_ids_like_cpp =
        Some(Arc::new(BTreeSet::from([ROOT_SPELL_ID])));
    assert!(
        !all_ranks.spell_has_no_unrepresented_runtime_hooks_like_cpp(CANDIDATE_SPELL_ID),
        "a negative spell_script_names root applies to every represented rank"
    );

    let mut legacy = base.clone();
    legacy.legacy_spell_script_spell_ids_like_cpp =
        Some(Arc::new(BTreeSet::from([CANDIDATE_SPELL_ID])));
    assert!(!legacy.spell_has_no_unrepresented_runtime_hooks_like_cpp(CANDIDATE_SPELL_ID));

    let mut rejected_link = base.clone();
    rejected_link.spell_linked_rejected_trigger_spell_ids_like_cpp =
        Some(Arc::new(BTreeSet::from([CANDIDATE_SPELL_ID])));
    assert!(
        !rejected_link.spell_has_no_unrepresented_runtime_hooks_like_cpp(CANDIDATE_SPELL_ID),
        "a rejected linked row cannot prove that its trigger has no C++ hook"
    );

    let mut conditioned = base.clone();
    conditioned.spell_condition_store = Some(Arc::new(
        ConditionEntriesByTypeStore::from_conditions_like_cpp([wow_data::Condition {
            source_type: wow_constants::ConditionSourceType::Spell,
            source_entry: CANDIDATE_SPELL_ID as i32,
            condition_type: wow_constants::ConditionType::Aura,
            condition_value1: 123,
            ..Default::default()
        }]),
    ));
    assert!(
        !conditioned.spell_has_no_unrepresented_runtime_hooks_like_cpp(CANDIDATE_SPELL_ID),
        "C++ SourceType 17 conditions must reject the bounded cast"
    );

    for link_type in 0..=3 {
        let outcome = SpellLinkedStoreLikeCpp::from_rows_like_cpp(
            [wow_data::SpellLinkedRowLikeCpp {
                spell_trigger: CANDIDATE_SPELL_ID as i32,
                spell_effect: LINKED_EFFECT_SPELL_ID as i32,
                link_type,
            }],
            |_| {
                Some(wow_data::SpellLinkedSpellInfoLikeCpp {
                    effect_calc_values_by_index: Vec::new(),
                })
            },
        );
        assert!(outcome.errors.is_empty());
        let mut linked = base.clone();
        linked.spell_linked_store = Some(Arc::new(outcome.store));
        assert!(
            !linked.spell_has_no_unrepresented_runtime_hooks_like_cpp(CANDIDATE_SPELL_ID),
            "linked-spell hook type {link_type} must reject the source cast"
        );
    }
}

#[test]
fn creature_spell_cast_log_snapshot_preserves_cpp_power_rows_like_cpp() {
    use wow_data::SpellPowerCostInfoLikeCpp;
    use wow_packet::packets::spell::SpellLogPowerData;

    // `SharedDefines.h` declares this signed-enum sentinel explicitly.
    // The zero-cost CalcPowerCost path retains it in `Spell::m_powerCost`.
    const POWER_ALL_LIKE_CPP: i8 = 127;

    let mut caster = wow_entities::Creature::new(false);
    caster.unit_mut().set_max_health(900);
    caster.unit_mut().set_health(765);
    caster.set_power_type(PowerType::Rage);
    caster.unit_mut().set_max_power(PowerType::Rage, 100);
    caster.unit_mut().set_power(PowerType::Rage, 55);
    caster.set_combat_log_stats_like_cpp(wow_entities::CreatureCombatLogStatsLikeCpp {
        attack_power: 111,
        ranged_attack_power: 222,
        spell_power: 333,
        armor: 444,
    });
    caster
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_cast_log_aura_authority_inert_like_cpp(true);

    let zero_cost = |order_index, power_type| SpellPowerCostInfoLikeCpp {
        order_index,
        power_type,
        mana_cost: 0,
        mana_cost_per_level: 0,
        mana_per_second: 0,
        power_cost_pct: 0.0,
        power_cost_max_pct: 0.0,
        power_pct_per_second: 0.0,
        required_aura_spell_id: 0,
        optional_cost: 0,
    };
    let mut spell = creature_ai_test_spell_info_like_cpp(70_200, 6, 0);
    spell.power_costs = vec![
        zero_cost(0, PowerType::Energy as i8),
        zero_cost(1, PowerType::Energy as i8),
        zero_cost(2, PowerType::Health as i8),
        zero_cost(3, POWER_ALL_LIKE_CPP),
    ];

    let log = creature_spell_cast_log_data_like_cpp(&caster, &spell, 0)
        .expect("accredited base-difficulty zero-cost snapshot");

    assert_eq!(log.health, 765);
    assert_eq!(log.attack_power, 111);
    assert_eq!(log.spell_power, 333);
    assert_eq!(log.armor, 444);
    assert_eq!(
        log.power_data,
        vec![
            SpellLogPowerData {
                power_type: PowerType::Rage as i32,
                amount: 55,
                cost: 0,
            },
            SpellLogPowerData {
                power_type: PowerType::Energy as i32,
                amount: 0,
                cost: 0,
            },
            SpellLogPowerData {
                power_type: PowerType::Health as i32,
                amount: 0,
                cost: 0,
            },
            SpellLogPowerData {
                power_type: i32::from(POWER_ALL_LIKE_CPP),
                amount: 0,
                cost: 0,
            },
        ]
    );
    assert!(
        creature_spell_cast_log_data_like_cpp(&caster, &spell, 1).is_none(),
        "difficulty-specific SpellPower rows are not hydrated in M2.6"
    );
}

#[test]
fn represented_creature_melee_spell_hit_profile_keeps_cpp_base_miss_across_levels() {
    let metadata = wow_data::SpellHitMetadataLikeCpp {
        category_id: 0,
        charge_category_id: 0,
        defense_type: 2,
        spell_mechanic: 0,
        school_mask: 0x01,
        effect_mechanics: BTreeMap::from([(0, 0)]),
    };
    let profile = represented_creature_spell_hit_profile_like_cpp(
        &metadata,
        &[0],
        represented_creature_spell_test_attributes_like_cpp(false),
    )
    .unwrap();

    assert_eq!(
        profile,
        CreatureSpellHitProfileLikeCpp::BaseMeleeMiss {
            miss_threshold_per_ten_thousand: 500,
        }
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(profile, Some(499)),
        Some(CreatureSpellTargetHitResultLikeCpp::Miss)
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(profile, Some(500)),
        Some(CreatureSpellTargetHitResultLikeCpp::Hit)
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(profile, None),
        None
    );

    let higher_level_victim = represented_creature_spell_hit_profile_like_cpp(
        &metadata,
        &[0],
        represented_creature_spell_test_attributes_like_cpp(false),
    )
    .unwrap();
    assert_eq!(
        higher_level_victim,
        CreatureSpellHitProfileLikeCpp::BaseMeleeMiss {
            miss_threshold_per_ten_thousand: 500,
        }
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(higher_level_victim, Some(499)),
        Some(CreatureSpellTargetHitResultLikeCpp::Miss)
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(higher_level_victim, Some(500)),
        Some(CreatureSpellTargetHitResultLikeCpp::Hit)
    );

    let lower_level_victim = represented_creature_spell_hit_profile_like_cpp(
        &metadata,
        &[0],
        represented_creature_spell_test_attributes_like_cpp(false),
    )
    .unwrap();
    assert_eq!(
        lower_level_victim,
        CreatureSpellHitProfileLikeCpp::BaseMeleeMiss {
            miss_threshold_per_ten_thousand: 500,
        }
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(lower_level_victim, Some(499)),
        Some(CreatureSpellTargetHitResultLikeCpp::Miss)
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(lower_level_victim, Some(500)),
        Some(CreatureSpellTargetHitResultLikeCpp::Hit)
    );

    let guaranteed = represented_creature_spell_hit_profile_like_cpp(
        &metadata,
        &[0],
        represented_creature_spell_test_attributes_like_cpp(true),
    )
    .unwrap();
    assert_eq!(
        guaranteed,
        CreatureSpellHitProfileLikeCpp::NoAttackMissAfterRequiredRoll
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(guaranteed, Some(0)),
        Some(CreatureSpellTargetHitResultLikeCpp::Hit)
    );
    assert_eq!(
        resolve_creature_spell_hit_profile_like_cpp(guaranteed, None),
        None
    );
}

#[test]
fn represented_creature_melee_spell_hit_profile_fails_closed_on_incomplete_metadata() {
    let mut metadata = wow_data::SpellHitMetadataLikeCpp {
        category_id: 0,
        charge_category_id: 0,
        defense_type: 2,
        spell_mechanic: 0,
        school_mask: 0x01,
        effect_mechanics: BTreeMap::from([(0, 0)]),
    };
    let attributes = represented_creature_spell_test_attributes_like_cpp(false);

    metadata.spell_mechanic = 1;
    assert_eq!(
        represented_creature_spell_hit_profile_like_cpp(&metadata, &[0], attributes),
        None
    );
    metadata.spell_mechanic = 0;
    metadata.effect_mechanics.clear();
    assert_eq!(
        represented_creature_spell_hit_profile_like_cpp(&metadata, &[0], attributes),
        None
    );
    metadata.effect_mechanics.insert(0, 0);
    let mut reflection_attributes = attributes;
    reflection_attributes[7] |= 0x0000_0001; // SPELL_ATTR7_ALLOW_SPELL_REFLECTION
    assert_eq!(
        represented_creature_spell_hit_profile_like_cpp(&metadata, &[0], reflection_attributes),
        None
    );
}

#[test]
fn creature_ai_target_classifier_uses_target_a_and_nonzero_range_like_cpp() {
    let spell_id = 70_003_u32;
    let target_b_only = creature_ai_test_spell_info_like_cpp(spell_id as i32, 0, 6);
    let ranged = creature_ai_spell_test_config_like_cpp(target_b_only.clone(), false, 30.0);
    assert_eq!(
        creature_ai_spell_target_like_cpp(spell_id, &target_b_only, 0, &ranged),
        CreatureAiSpellTargetLikeCpp::SelfTarget
    );

    let target_a = creature_ai_test_spell_info_like_cpp(spell_id as i32, 6, 0);
    assert_eq!(
        creature_ai_spell_target_like_cpp(spell_id, &target_a, 0, &ranged),
        CreatureAiSpellTargetLikeCpp::Victim
    );
    let area_enemy = creature_ai_test_spell_info_like_cpp(spell_id as i32, 16, 0);
    let area_enemy_target = creature_ai_spell_target_like_cpp(spell_id, &area_enemy, 0, &ranged);
    assert_eq!(area_enemy_target, CreatureAiSpellTargetLikeCpp::Enemy);
    assert!(area_enemy_target.requires_random_threat_selection_like_cpp());

    let mut debuff = creature_ai_test_spell_info_like_cpp(spell_id as i32, 6, 0);
    debuff.effects[0].effect = wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    let debuff_target = creature_ai_spell_target_like_cpp(spell_id, &debuff, 0, &ranged);
    assert_eq!(debuff_target, CreatureAiSpellTargetLikeCpp::Debuff);
    assert!(debuff_target.requires_random_threat_selection_like_cpp());
    let zero_range = creature_ai_spell_test_config_like_cpp(target_a.clone(), false, 0.0);
    assert_eq!(
        creature_ai_spell_target_like_cpp(spell_id, &target_a, 0, &zero_range),
        CreatureAiSpellTargetLikeCpp::SelfTarget
    );
}

#[test]
fn legacy_creature_spell_visual_stops_at_conditional_active_difficulty_like_cpp() {
    let spell_id = 70_006_u32;
    let spell = creature_ai_test_spell_info_like_cpp(spell_id as i32, 6, 0);
    let mut config = creature_ai_spell_test_config_like_cpp(spell, false, 30.0);
    let visual = |id, difficulty_id, viewer_player_condition_id| wow_data::SpellXSpellVisualEntry {
        id,
        difficulty_id,
        spell_visual_id: id + 100,
        probability: 1.0,
        flags: 0,
        priority: 0,
        spell_icon_file_id: 0,
        active_icon_file_id: 0,
        viewer_unit_condition_id: 0,
        viewer_player_condition_id,
        caster_unit_condition_id: 0,
        caster_player_condition_id: 0,
        spell_id,
    };
    config.spell_x_spell_visual_store =
        Some(Arc::new(wow_data::SpellXSpellVisualStore::from_entries([
            visual(8_201, 0, 0),
            visual(8_202, 2, 23),
        ])));
    config.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([DifficultyEntry {
        id: 2,
        instance_type: 0,
        flags: 0,
        fallback_difficulty_id: 0,
        toggle_difficulty_id: 0,
    }])));

    assert_eq!(
        creature_ai_spell_x_spell_visual_id_like_cpp(spell_id, 2, &config),
        Err(()),
        "C++ must evaluate the active difficulty's viewer condition; Rust cannot skip it and borrow the fallback visual"
    );
    assert_eq!(
        creature_ai_spell_x_spell_visual_id_like_cpp(spell_id, 0, &config),
        Ok(8_201)
    );
}

#[test]
fn legacy_creature_spell_wire_slice_fails_closed_for_unrepresented_topology_like_cpp() {
    let victim_guid = ObjectGuid::create_player(1, 91_204);
    let caster_guid = test_creature_guid(91_205);
    let mut spell = creature_ai_test_spell_info_like_cpp(70_005, 6, 0);
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Ok(())
    );

    spell.cast_time_ms = 1_000;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::NonInstant)
    );
    spell.cast_time_ms = 0;
    spell.effects[0].implicit_target_1 = 1;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget),
        "TargetA=1 selects the caster even when SpellCastTargets names the victim"
    );

    spell.effects[0].implicit_target_1 = 6;
    spell.effects[0].implicit_target_2 = 16;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget)
    );
    spell.effects[0].implicit_target_2 = 0;
    spell.effects[0].chain_targets = 2;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget)
    );
    spell.effects[0].chain_targets = 0;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, caster_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget)
    );

    spell
        .power_costs
        .push(wow_data::spell::SpellPowerCostInfoLikeCpp {
            order_index: 0,
            power_type: 3,
            mana_cost: 0,
            mana_cost_per_level: 0,
            mana_per_second: 0,
            power_cost_pct: 0.0,
            power_cost_max_pct: 0.0,
            power_pct_per_second: 0.0,
            required_aura_spell_id: 0,
            optional_cost: 0,
        });
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Ok(()),
        "a production-shaped zero-value SpellPower row has no effective cost"
    );
    spell.power_costs[0].mana_cost = 1;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget),
        "nonzero Creature power cost remains fail-closed"
    );
    spell.power_costs[0].mana_cost = 0;
    spell.power_costs[0].mana_cost_per_level = 1;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget),
        "ManaCostPerLevel remains fail-closed"
    );
    spell.power_costs[0].mana_cost_per_level = 0;
    spell.power_costs[0].mana_per_second = 1;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget),
        "ManaPerSecond remains fail-closed"
    );
    spell.power_costs[0].mana_per_second = 0;
    spell.power_costs[0].power_pct_per_second = 1.0;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget),
        "PowerPctPerSecond remains fail-closed"
    );
    spell.power_costs[0].power_pct_per_second = 0.0;
    spell.power_costs[0].required_aura_spell_id = 123;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget),
        "RequiredAura-dependent cost remains fail-closed"
    );
    spell.power_costs[0].required_aura_spell_id = 0;
    spell.power_costs[0].optional_cost = 1;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::EffectOrTarget),
        "OptionalCost remains fail-closed"
    );
}

#[test]
fn legacy_creature_spell_projectile_payload_gate_preserves_15691_like_cpp() {
    const SPELL_ATTR0_USES_RANGED_SLOT_LIKE_CPP: u32 = 0x0000_0002;
    const SPELL_ATTR10_USES_RANGED_SLOT_COSMETIC_ONLY_LIKE_CPP: u32 = 0x0000_0004;
    const SPELL_ATTR0_CU_NEEDS_AMMO_DATA_LIKE_CPP: u32 = 0x0008_0000;

    let spell_id = 15_691_u32;
    let victim_guid = ObjectGuid::create_player(1, 91_206);
    let spell = creature_ai_test_spell_info_like_cpp(spell_id as i32, 6, 0);
    let base_config = creature_ai_spell_test_config_like_cpp(spell.clone(), false, 30.0);
    let fixture_requires_projectile =
        creature_ai_spell_requires_projectile_payload_like_cpp(spell_id, 0, &base_config);
    assert!(
        !fixture_requires_projectile,
        "Eviscerate 15691 is the issue-26 fixture and has an ordinary non-projectile START+GO shape"
    );
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(
            &spell,
            victim_guid,
            victim_guid,
            fixture_requires_projectile,
        ),
        Ok(())
    );

    for (attribute_word, attribute) in [
        (0, SPELL_ATTR0_USES_RANGED_SLOT_LIKE_CPP),
        (10, SPELL_ATTR10_USES_RANGED_SLOT_COSMETIC_ONLY_LIKE_CPP),
    ] {
        let mut attributes = [0_u32; 15];
        attributes[attribute_word] = attribute;
        let mut spell_store = wow_data::SpellStore::new();
        spell_store.insert(spell.spell_id, spell.clone());
        spell_store.insert_spell_misc_attributes_like_cpp(spell.spell_id, attributes);
        let mut config = base_config.clone();
        config.spell_store = Some(Arc::new(spell_store));
        let requires_projectile =
            creature_ai_spell_requires_projectile_payload_like_cpp(spell_id, 0, &config);
        assert!(requires_projectile);
        assert_eq!(
            creature_ai_spell_single_unit_topology_like_cpp(
                &spell,
                victim_guid,
                victim_guid,
                requires_projectile,
            ),
            Err(CreatureAiSpellRepresentationRejectionLikeCpp::ProjectileOrAmmo)
        );
    }

    let mut custom_config = base_config;
    custom_config.spell_custom_attribute_store =
        Some(Arc::new(wow_data::SpellCustomAttributeStoreLikeCpp {
            attributes_by_spell_and_difficulty: BTreeMap::from([(
                wow_data::SpellCustomAttributeKeyLikeCpp {
                    spell_id,
                    difficulty: 0,
                },
                SPELL_ATTR0_CU_NEEDS_AMMO_DATA_LIKE_CPP,
            )]),
        }));
    let requires_projectile =
        creature_ai_spell_requires_projectile_payload_like_cpp(spell_id, 0, &custom_config);
    assert!(requires_projectile);
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(
            &spell,
            victim_guid,
            victim_guid,
            requires_projectile,
        ),
        Err(CreatureAiSpellRepresentationRejectionLikeCpp::ProjectileOrAmmo)
    );
}
