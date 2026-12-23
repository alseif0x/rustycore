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
        Ok(()),
        "non-instant single-unit damage spells are scheduled via PendingCreatureNonInstantCastLikeCpp (P2.180)"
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
        Ok(()),
        "flat ManaCost is evaluated live via CalcPowerCost/CheckPower/TakePower (P2.173)"
    );
    spell.power_costs[0].mana_cost = 0;
    spell.power_costs[0].mana_cost_per_level = 1;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Ok(()),
        "ManaCostPerLevel is unused in C++ 3.4.3 SpellInfo::CalcPowerCost (P2.176)"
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
        Ok(()),
        "RequiredAuraSpellID is evaluated live against caster auras in CalcPowerCost (P2.173)"
    );
    spell.power_costs[0].required_aura_spell_id = 0;
    spell.power_costs[0].optional_cost = 1;
    assert_eq!(
        creature_ai_spell_single_unit_topology_like_cpp(&spell, victim_guid, victim_guid, false),
        Ok(()),
        "OptionalCost is evaluated live via CalcPowerCost/CheckPower/TakePower (P2.176)"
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
            Ok(()),
            "P2.187 represents creature projectile/ammo casts via CAST_FLAG_PROJECTILE + Spell::GetSpellCastDataAmmo"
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
        Ok(()),
        "P2.187 represents custom SPELL_ATTR0_CU_NEEDS_AMMO_DATA creature casts"
    );
}

fn p2_164_spell_config(spell_id: u32) -> wow_world_core::session::CreatureAggroConfigLikeCpp {
    let mut config = creature_ai_spell_test_config_like_cpp(
        creature_ai_test_spell_info_like_cpp(spell_id as i32, 6, 0),
        true,
        30.0,
    );
    config.disable_mgr = Some(Arc::new(wow_data::DisableMgrLikeCpp::default()));
    config.map_store = Some(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 0,
            instance_type: wow_data::map::MAP_COMMON,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    config
}

fn spawn_p2_164_combat_pair(
    creature_low: i64,
    player_low: i64,
    ai_name: &str,
    spell_id: u32,
    creature_pos: wow_core::Position,
    player_pos: wow_core::Position,
) -> (wow_map::MapManager, ObjectGuid, ObjectGuid) {
    let mut manager = wow_map::MapManager::new(300_000, 10);
    manager.create_world_map(0, 0);

    let creature_guid = test_creature_guid(creature_low);
    let player_guid = ObjectGuid::create_player(1, player_low);

    let mut player = wow_entities::Player::new(Some(player_low as u64), false);
    player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(player_guid);
    player.unit_mut().set_faction(1);
    player.unit_mut().set_level(80);
    player.unit_mut().set_max_health(5_000);
    player.unit_mut().set_health(5_000);
    player
        .unit_mut()
        .set_death_state(wow_constants::DeathState::Alive);
    player
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_hit_aura_authority_inert_like_cpp(true);
    player.unit_mut().world_mut().object_mut().add_to_world();
    let handle = manager
        .install_detached_player_like_cpp(Box::new(player))
        .unwrap();
    manager
        .attach_player_like_cpp(handle, wow_map::MapKey::new(0, 0), player_pos)
        .unwrap();

    let mut creature = wow_entities::Creature::new(false);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(creature_guid);
    creature.unit_mut().world_mut().set_map(0, 0).unwrap();
    creature.unit_mut().world_mut().relocate(creature_pos);
    creature.unit_mut().set_level(80);
    creature.set_faction(14);
    creature.unit_mut().set_max_health(5_000);
    creature.unit_mut().set_health(5_000);
    creature
        .unit_mut()
        .set_death_state(wow_constants::DeathState::Alive);
    creature
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_cast_log_aura_authority_inert_like_cpp(true);
    creature
        .unit_mut()
        .subsystems_mut()
        .auras
        .set_spell_hit_aura_authority_inert_like_cpp(true);
    creature.unit_mut().world_mut().object_mut().add_to_world();
    creature.set_ai_identity_names_runtime_like_cpp(ai_name, "");
    creature.set_spell(0, spell_id);
    creature.enter_combat(player_guid);
    creature
        .unit_mut()
        .subsystems_mut()
        .combat
        .add_threat(player_guid, 100.0);

    let _ = manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(wow_entities::MapObjectRecord::new_creature(creature).unwrap());

    (manager, creature_guid, player_guid)
}

fn run_p2_164_spell_tick(
    manager: &mut wow_map::MapManager,
    config: &wow_world_core::session::CreatureAggroConfigLikeCpp,
) -> crate::CreatureSpellTickOutcomeLikeCpp {
    let (maps, objects) =
        crate::canonical_creatures::all_canonical_creatures_selection_like_cpp(manager);
    let mut outcome = crate::CreatureSpellTickOutcomeLikeCpp::default();
    crate::run_creature_spell_phase_on_manager_like_cpp(
        manager,
        &maps,
        &objects,
        config,
        &mut outcome,
    );
    outcome
}

#[test]
fn p2_164_forced_reputation_ranks_override_creature_spell_target_hostility() {
    use wow_constants::reputation::ReputationRankLikeCpp;
    use wow_world_core::canonical_player_access::canonical_player_forced_reputation_ranks_like_cpp;
    use wow_world_test_support::creature_ai::aggro_hostile_config_like_cpp;

    let config = aggro_hostile_config_like_cpp();
    let (mut manager, creature_guid, player_guid) = spawn_p2_164_combat_pair(
        64_001,
        64_002,
        "CombatAI",
        0,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let attributes = [0u32; 15];

    let check_valid = |mgr: &wow_map::MapManager| {
        let map = mgr.find_map(0, 0).unwrap().map();
        map.with_creature_like_cpp(creature_guid, |creature| {
            crate::creature_spell_target_is_valid_attack_target_like_cpp(
                creature,
                map.get_typed_player(player_guid).unwrap(),
                &attributes,
                &config,
            )
        })
        .unwrap()
    };
    assert!(check_valid(&manager));

    let faction_id = u32::from(
        config
            .faction_template_store
            .as_ref()
            .unwrap()
            .get(14)
            .unwrap()
            .faction,
    );
    assert_ne!(faction_id, 0);

    {
        let player = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player
            .reputation_mut_like_cpp()
            .set_forced_reaction_like_cpp(faction_id, Some(ReputationRankLikeCpp::Friendly));
        assert_eq!(
            canonical_player_forced_reputation_ranks_like_cpp(player),
            vec![(faction_id, ReputationRankLikeCpp::Friendly)]
        );
    }
    assert!(
        !check_valid(&manager),
        "forced Friendly reputation must block creature attack spells"
    );

    {
        let player = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(player_guid)
            .unwrap();
        player
            .reputation_mut_like_cpp()
            .set_forced_reaction_like_cpp(faction_id, Some(ReputationRankLikeCpp::Hostile));
        assert_eq!(
            canonical_player_forced_reputation_ranks_like_cpp(player),
            vec![(faction_id, ReputationRankLikeCpp::Hostile)]
        );
    }
    assert!(
        check_valid(&manager),
        "forced Hostile reputation must allow creature attack spells"
    );
}

#[test]
fn p2_164_creature_spell_shapeshift_gate_evaluates_live_creature_form() {
    use wow_constants::ShapeShiftForm;
    use wow_world_core::session::CreatureSpellShapeshiftDecisionLikeCpp;

    const SPELL_ID: u32 = 64_100;
    let mut config = p2_164_spell_config(SPELL_ID);
    Arc::get_mut(config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_spell_shapeshift_masks_like_cpp(SPELL_ID as i32, 1, 0);

    assert_eq!(
        config.evaluate_creature_shapeshift_like_cpp(ShapeShiftForm::None as u8, SPELL_ID, 0),
        CreatureSpellShapeshiftDecisionLikeCpp::Rejected
    );
    assert_eq!(
        config.evaluate_creature_shapeshift_like_cpp(ShapeShiftForm::CatForm as u8, SPELL_ID, 0),
        CreatureSpellShapeshiftDecisionLikeCpp::Allowed
    );

    let (mut mgr_unshifted, _, _) = spawn_p2_164_combat_pair(
        64_010,
        64_011,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let out_unshifted = run_p2_164_spell_tick(&mut mgr_unshifted, &config);
    assert_eq!(out_unshifted.casts_ready, 0);
    assert_eq!(out_unshifted.spell_casting_requirements_unrepresented, 0);

    let (mut mgr_cat, cat_guid, _) = spawn_p2_164_combat_pair(
        64_012,
        64_013,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    mgr_cat
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(cat_guid, |c| {
            c.unit_mut()
                .set_shapeshift_form_like_cpp(ShapeShiftForm::CatForm);
        });
    let out_cat = run_p2_164_spell_tick(&mut mgr_cat, &config);
    assert_eq!(out_cat.casts_ready, 1, "out_cat={out_cat:?}");
    assert_eq!(out_cat.spell_casting_requirements_unrepresented, 0);

    Arc::get_mut(config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_spell_shapeshift_masks_like_cpp(SPELL_ID as i32, 0, 1);
    assert_eq!(
        config.evaluate_creature_shapeshift_like_cpp(ShapeShiftForm::CatForm as u8, SPELL_ID, 0),
        CreatureSpellShapeshiftDecisionLikeCpp::Rejected
    );
    assert_eq!(
        config.evaluate_creature_shapeshift_like_cpp(ShapeShiftForm::None as u8, SPELL_ID, 0),
        CreatureSpellShapeshiftDecisionLikeCpp::Allowed
    );
}

#[test]
fn p2_164_creature_spell_caster_aura_restrictions_evaluate_live_auras() {
    use wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp;

    const SPELL_ID: u32 = 64_110;
    const REQ_AURA: u32 = 64_901;
    const EXCL_AURA: u32 = 64_902;

    let mut config = p2_164_spell_config(SPELL_ID);
    config.spell_aura_restrictions_store = Some(Arc::new(
        wow_data::SpellAuraRestrictionsStore::from_entries([
            wow_data::SpellAuraRestrictionsEntry {
                id: 1,
                difficulty_id: 0,
                caster_aura_state: 0,
                target_aura_state: 0,
                exclude_caster_aura_state: 0,
                exclude_target_aura_state: 0,
                caster_aura_spell: REQ_AURA as i32,
                target_aura_spell: 0,
                exclude_caster_aura_spell: EXCL_AURA as i32,
                exclude_target_aura_spell: 0,
                spell_id: SPELL_ID,
            },
        ]),
    ));

    assert_eq!(
        config.evaluate_creature_caster_aura_restrictions_like_cpp(
            SPELL_ID,
            0,
            |id| id == REQ_AURA,
            |_| false,
        ),
        CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed
    );
    assert_eq!(
        config.evaluate_creature_caster_aura_restrictions_like_cpp(
            SPELL_ID,
            0,
            |id| id == REQ_AURA || id == EXCL_AURA,
            |_| false,
        ),
        CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected
    );

    let (mut mgr_missing, _, _) = spawn_p2_164_combat_pair(
        64_020,
        64_021,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let out_missing = run_p2_164_spell_tick(&mut mgr_missing, &config);
    assert_eq!(out_missing.casts_ready, 0);
    assert_eq!(out_missing.spell_effects_unrepresented, 0);
    assert_eq!(out_missing.spell_hit_results_unrepresented, 0);

    let (mut mgr_present, c_guid, _) = spawn_p2_164_combat_pair(
        64_022,
        64_023,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    mgr_present
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(c_guid, |c| {
            let _ = c
                .unit_mut()
                .subsystems_mut()
                .auras
                .add_self_cast_addon_aura_application_with_effects_slot_like_cpp(
                    REQ_AURA,
                    c_guid,
                    1,
                    0x100,
                    &[wow_entities::CreatureAddonAuraEffectLikeCpp {
                        aura_type: 4,
                        amount: 0,
                        misc_value: 0,
                        effect_index: 0,
                    }],
                );
        });
    let out_present = run_p2_164_spell_tick(&mut mgr_present, &config);
    assert_eq!(out_present.spell_effects_unrepresented, 0);
    assert_eq!(
        out_present.casts_ready + out_present.spell_hit_results_unrepresented,
        1,
        "caster with REQ_AURA must clear caster aura restrictions and enter cast validation: out_present={out_present:?}"
    );
}

#[test]
fn p2_164_creature_spell_facing_infront_and_peaceful_only_enforce_cpp_rules() {
    const FACING_SPELL_ID: u32 = 64_120;
    let mut config = p2_164_spell_config(FACING_SPELL_ID);
    config.spell_casting_requirements_store = Some(Arc::new(
        wow_data::SpellCastingRequirementsStore::from_entries([
            wow_data::SpellCastingRequirementsEntry {
                id: 1,
                spell_id: FACING_SPELL_ID as i32,
                facing_caster_flags: wow_data::spell::cast_prerequisites::SPELL_FACING_FLAG_INFRONT,
                min_faction_id: 0,
                min_reputation: 0,
                required_areas_id: 0,
                required_aura_vision: 0,
                requires_spell_focus: 0,
            },
        ]),
    ));

    let (mut mgr_behind, _, _) = spawn_p2_164_combat_pair(
        64_030,
        64_031,
        "CombatAI",
        FACING_SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, std::f32::consts::PI),
        wow_core::Position::new(14.0, 10.0, 0.0, 0.0),
    );
    let out_behind = run_p2_164_spell_tick(&mut mgr_behind, &config);
    assert_eq!(out_behind.spell_casting_requirements_unrepresented, 0);
    assert_eq!(
        out_behind.canonical_cast_target_rejections, 1,
        "out_behind={out_behind:?}"
    );
    assert_eq!(out_behind.canonical_cast_preconditions_passed, 0);

    let (mut mgr_front, _, _) = spawn_p2_164_combat_pair(
        64_032,
        64_033,
        "CombatAI",
        FACING_SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(14.0, 10.0, 0.0, 0.0),
    );
    let out_front = run_p2_164_spell_tick(&mut mgr_front, &config);
    assert_eq!(out_front.spell_casting_requirements_unrepresented, 0);
    assert_eq!(out_front.canonical_cast_target_rejections, 0);
    assert_eq!(out_front.casts_ready, 1);

    let mut attrs = represented_creature_spell_test_attributes_like_cpp(true);
    attrs[0] |= wow_data::spell::attributes::SPELL_ATTR0_NOT_IN_COMBAT_ONLY_PEACEFUL;
    Arc::get_mut(config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_spell_misc_attributes_like_cpp(FACING_SPELL_ID as i32, attrs);
    let (mut mgr_peaceful, _, _) = spawn_p2_164_combat_pair(
        64_034,
        64_035,
        "CombatAI",
        FACING_SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(14.0, 10.0, 0.0, 0.0),
    );
    let out_peaceful = run_p2_164_spell_tick(&mut mgr_peaceful, &config);
    assert_eq!(out_peaceful.casts_ready, 0);
    assert_eq!(out_peaceful.spell_effects_unrepresented, 0);
}

#[test]
fn p2_167_creature_spell_target_aura_restrictions_evaluate_live_player_auras_and_health_states() {
    use wow_world_core::session::CreatureSpellAuraRestrictionDecisionLikeCpp;

    const SPELL_ID: u32 = 67_100;
    const REQ_TARGET_AURA: u32 = 67_901;
    const EXCL_TARGET_AURA: u32 = 67_902;
    const AURA_STATE_WOUNDED_20_PCT: u8 = 2;
    const AURA_STATE_HEALTHY_75_PCT: u8 = 23;

    let mut config = p2_164_spell_config(SPELL_ID);
    config.spell_aura_restrictions_store = Some(Arc::new(
        wow_data::SpellAuraRestrictionsStore::from_entries([
            wow_data::SpellAuraRestrictionsEntry {
                id: 1,
                difficulty_id: 0,
                caster_aura_state: 0,
                target_aura_state: AURA_STATE_WOUNDED_20_PCT,
                exclude_caster_aura_state: 0,
                exclude_target_aura_state: AURA_STATE_HEALTHY_75_PCT,
                caster_aura_spell: 0,
                target_aura_spell: REQ_TARGET_AURA as i32,
                exclude_caster_aura_spell: 0,
                exclude_target_aura_spell: EXCL_TARGET_AURA as i32,
                spell_id: SPELL_ID,
            },
        ]),
    ));

    // Direct evaluator checks: target aura state skipped when caster is vehicle / target is charmer-or-owner.
    assert_eq!(
        config.evaluate_creature_target_aura_restrictions_like_cpp(
            SPELL_ID,
            0,
            false,
            |id| id == REQ_TARGET_AURA,
            |state| state == AURA_STATE_WOUNDED_20_PCT,
        ),
        CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed
    );
    assert_eq!(
        config.evaluate_creature_target_aura_restrictions_like_cpp(
            SPELL_ID,
            0,
            false,
            |id| id == REQ_TARGET_AURA || id == EXCL_TARGET_AURA,
            |state| state == AURA_STATE_WOUNDED_20_PCT,
        ),
        CreatureSpellAuraRestrictionDecisionLikeCpp::Rejected
    );
    assert_eq!(
        config.evaluate_creature_target_aura_restrictions_like_cpp(
            SPELL_ID,
            0,
            true,
            |id| id == REQ_TARGET_AURA,
            |_| false,
        ),
        CreatureSpellAuraRestrictionDecisionLikeCpp::Allowed
    );

    // Healthy player without REQ_TARGET_AURA -> live TargetRejected (not unrepresented).
    let (mut mgr_fail, _, _) = spawn_p2_164_combat_pair(
        67_001,
        67_002,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    let out_fail = run_p2_164_spell_tick(&mut mgr_fail, &config);
    assert_eq!(out_fail.spell_effects_unrepresented, 0);
    assert_eq!(out_fail.canonical_cast_target_rejections, 1);
    assert_eq!(out_fail.casts_ready, 0);

    // Wounded (<20%) player WITH REQ_TARGET_AURA -> passes target aura gate and enters cast validation.
    let (mut mgr_pass, c_guid, p_guid) = spawn_p2_164_combat_pair(
        67_003,
        67_004,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    {
        let player = mgr_pass
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p_guid)
            .unwrap();
        player.unit_mut().set_health(500);
        player.insert_player_visible_aura_like_cpp(wow_entities::AuraApplicationLikeCpp {
            spell_id: REQ_TARGET_AURA as i32,
            difficulty_id: 0,
            caster_guid: c_guid,
            slot: 0,
            duration_total: 10_000,
            duration_remaining: 10_000,
            stack_count: 1,
            aura_flags: 0,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: std::time::Instant::now(),
        });
    }
    let out_pass = run_p2_164_spell_tick(&mut mgr_pass, &config);
    assert_eq!(out_pass.spell_effects_unrepresented, 0);
    assert_eq!(out_pass.canonical_cast_target_rejections, 0);
    assert_eq!(
        out_pass.casts_ready + out_pass.spell_hit_results_unrepresented,
        1,
        "wounded player with required aura must pass TargetAuraRestrictions: out_pass={out_pass:?}"
    );
}

#[test]
fn p2_167_combat_ai_select_target_filters_enemy_and_debuff_threat_candidates_like_cpp() {
    const SPELL_ID: u32 = 67_110;
    const SPELL_ATTR3_ONLY_ON_PLAYER: u32 = 0x0000_0100;
    const SPELL_ATTR5_NOT_ON_PLAYER: u32 = 0x0000_0080;

    let mut debuff_spell = creature_ai_test_spell_info_like_cpp(SPELL_ID as i32, 6, 0);
    debuff_spell.effect_type = wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    debuff_spell.effects[0].effect = wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    let mut config = creature_ai_spell_test_config_like_cpp(debuff_spell, false, 30.0);

    let (mut manager, creature_guid, victim_guid) = spawn_p2_164_combat_pair(
        67_010,
        67_011,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(15.0, 10.0, 0.0, 0.0),
    );
    let second_player_guid = ObjectGuid::create_player(1, 67_012);
    let mut second_player = wow_entities::Player::new(Some(67_012), false);
    second_player
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(second_player_guid);
    second_player.unit_mut().set_faction(1);
    second_player.unit_mut().set_level(80);
    second_player.unit_mut().set_max_health(5_000);
    second_player.unit_mut().set_health(5_000);
    second_player
        .unit_mut()
        .set_death_state(wow_constants::DeathState::Alive);
    second_player
        .unit_mut()
        .world_mut()
        .object_mut()
        .add_to_world();
    let handle2 = manager
        .install_detached_player_like_cpp(Box::new(second_player))
        .unwrap();
    manager
        .attach_player_like_cpp(
            handle2,
            wow_map::MapKey::new(0, 0),
            wow_core::Position::new(20.0, 10.0, 0.0, 0.0),
        )
        .unwrap();

    // Add second player + a third far-away NPC to threat list.
    let npc_guid = test_creature_guid(67_013);
    let mut npc = wow_entities::Creature::new(false);
    npc.unit_mut().world_mut().object_mut().create(npc_guid);
    npc.unit_mut().world_mut().set_map(0, 0).unwrap();
    npc.unit_mut()
        .world_mut()
        .relocate(wow_core::Position::new(25.0, 10.0, 0.0, 0.0));
    npc.unit_mut().world_mut().object_mut().add_to_world();
    {
        let map = manager.find_map_mut(0, 0).unwrap().map_mut();
        let _ =
            map.insert_map_object_record(wow_entities::MapObjectRecord::new_creature(npc).unwrap());
        map.with_creature_mut_like_cpp(creature_guid, |c| {
            let combat = &mut c.unit_mut().subsystems_mut().combat;
            combat.add_threat(second_player_guid, 80.0);
            combat.add_threat(npc_guid, 60.0);
        });
    }

    // 1. Debuff without NOT_VICTIM picks victim directly without RNG draw.
    let map = manager.find_map(0, 0).unwrap().map();
    assert_eq!(
        crate::creature_spell_tick::collect_combat_ai_threat_candidates_on_map_like_cpp(
            map,
            creature_guid,
            victim_guid,
            CreatureAiSpellTargetLikeCpp::Debuff,
            SPELL_ID,
            0,
            &config,
        ),
        crate::creature_spell_tick::CombatAiThreatCandidatesLikeCpp::DirectVictim(victim_guid)
    );

    // 2. Give victim the debuff aura -> Debuff selector skips victim and pools [second_player, npc].
    {
        let victim = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(victim_guid)
            .unwrap();
        victim.insert_player_visible_aura_like_cpp(wow_entities::AuraApplicationLikeCpp {
            spell_id: SPELL_ID as i32,
            difficulty_id: 0,
            caster_guid: creature_guid,
            slot: 0,
            duration_total: 10_000,
            duration_remaining: 10_000,
            stack_count: 1,
            aura_flags: 0,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: std::time::Instant::now(),
        });
    }
    let map = manager.find_map(0, 0).unwrap().map();
    assert_eq!(
        crate::creature_spell_tick::collect_combat_ai_threat_candidates_on_map_like_cpp(
            map,
            creature_guid,
            victim_guid,
            CreatureAiSpellTargetLikeCpp::Debuff,
            SPELL_ID,
            0,
            &config,
        ),
        crate::creature_spell_tick::CombatAiThreatCandidatesLikeCpp::RandomPool(vec![
            second_player_guid,
            npc_guid,
        ])
    );

    // 3. SPELL_ATTR3_ONLY_ON_PLAYER filters out the NPC candidate.
    let mut only_player_attrs = represented_creature_spell_test_attributes_like_cpp(true);
    only_player_attrs[3] |= SPELL_ATTR3_ONLY_ON_PLAYER;
    Arc::get_mut(config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_spell_misc_attributes_like_cpp(SPELL_ID as i32, only_player_attrs);
    let map = manager.find_map(0, 0).unwrap().map();
    assert_eq!(
        crate::creature_spell_tick::collect_combat_ai_threat_candidates_on_map_like_cpp(
            map,
            creature_guid,
            victim_guid,
            CreatureAiSpellTargetLikeCpp::Debuff,
            SPELL_ID,
            0,
            &config,
        ),
        crate::creature_spell_tick::CombatAiThreatCandidatesLikeCpp::RandomPool(vec![
            second_player_guid,
        ])
    );

    // 4. SPELL_ATTR5_NOT_ON_PLAYER filters out all players -> Enemy pool has only NPC;
    //    when NPC is offline, CombatAI tick returns NoEligibleTarget without invalidating RNG!
    let mut not_on_player_attrs = represented_creature_spell_test_attributes_like_cpp(true);
    not_on_player_attrs[5] |= SPELL_ATTR5_NOT_ON_PLAYER;
    Arc::get_mut(config.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_spell_misc_attributes_like_cpp(SPELL_ID as i32, not_on_player_attrs);
    {
        let map = manager.find_map_mut(0, 0).unwrap().map_mut();
        map.with_creature_mut_like_cpp(creature_guid, |c| {
            c.unit_mut()
                .subsystems_mut()
                .combat
                .set_threat_online_state(npc_guid, wow_entities::ThreatOnlineState::Offline);
        });
    }
    let init = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(init.schedules_initialized, 1);
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(creature_guid, |c| {
            c.advance_runtime_clock_like_cpp(60_000);
        });
    let no_target = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(no_target.spell_effects_unrepresented, 0);
    assert_eq!(no_target.casts_ready, 0);
    let (rng_ok, rearmed) = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(creature_guid, |c| {
            (
                c.runtime_rng_authority_complete_like_cpp(),
                c.runtime_like_cpp().creature_spell_due_at_ms_like_cpp[0].is_some(),
            )
        })
        .unwrap();
    assert!(
        rng_ok,
        "empty SelectTarget must preserve exact RNG authority"
    );
    assert!(
        rearmed,
        "CombatAI must rearm EventMap after empty SelectTarget"
    );
}

#[test]
fn p2_167_creature_spell_charge_consumption_rejection_and_recovery_like_cpp() {
    const SPELL_ID: u32 = 67_120;
    const CHARGE_CAT: u32 = 91;

    let mut config = p2_164_spell_config(SPELL_ID);
    let miss_attrs = represented_creature_spell_test_attributes_like_cpp(false);
    let spell_store = Arc::get_mut(config.spell_store.as_mut().unwrap()).unwrap();
    spell_store.insert_spell_misc_attributes_like_cpp(SPELL_ID as i32, miss_attrs);
    spell_store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        SPELL_ID as i32,
        0,
        wow_data::SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: CHARGE_CAT,
            defense_type: 2,
            spell_mechanic: 0,
            school_mask: 0x01,
            effect_mechanics: BTreeMap::from([(0, 0)]),
        },
    );
    config.spell_cooldowns_store = Some(Arc::new(wow_data::SpellCooldownsStore::from_entries([
        wow_data::SpellCooldownsEntry {
            id: 67_121,
            difficulty_id: 0,
            recovery_time: 60_000,
            category_recovery_time: 0,
            start_recovery_time: 0,
            spell_id: SPELL_ID,
        },
    ])));

    // Missing SpellCategory row fails closed.
    config.spell_category_store = Some(Arc::new(wow_data::SpellCategoryStore::from_entries([])));
    assert!(
        !crate::creature_ai_spell_has_represented_cooldown_semantics_like_cpp(SPELL_ID, 0, &config)
    );

    // Event-gated charge category fails closed.
    config.spell_category_store = Some(Arc::new(wow_data::SpellCategoryStore::from_entries([
        wow_data::SpellCategoryEntry {
            id: CHARGE_CAT,
            name: String::new(),
            flags: 0x04,
            uses_per_week: 0,
            max_charges: 2,
            charge_recovery_time: 15_000,
            type_mask: 0,
        },
    ])));
    assert!(
        !crate::creature_ai_spell_has_represented_cooldown_semantics_like_cpp(SPELL_ID, 0, &config)
    );

    // Normal 2-charge category with 15s recharge time is fully represented.
    config.spell_category_store = Some(Arc::new(wow_data::SpellCategoryStore::from_entries([
        wow_data::SpellCategoryEntry {
            id: CHARGE_CAT,
            name: String::new(),
            flags: 0,
            uses_per_week: 0,
            max_charges: 2,
            charge_recovery_time: 15_000,
            type_mask: 0,
        },
    ])));
    assert!(
        crate::creature_ai_spell_has_represented_cooldown_semantics_like_cpp(SPELL_ID, 0, &config)
    );

    // Find a deterministic seed where all 3 casts roll Miss (< 500), preserving RNG authority.
    let miss_seed = (0_u64..100_000)
        .find(|&seed| {
            let mut probe = wow_entities::Creature::new(false);
            probe.runtime_like_cpp_mut().seed_runtime_rng_like_cpp(seed);
            probe.random_creature_spell_hit_roll_like_cpp() < Some(500)
                && probe.random_creature_spell_hit_roll_like_cpp() < Some(500)
                && probe.random_creature_spell_hit_roll_like_cpp() < Some(500)
        })
        .unwrap();

    let (mut manager, creature_guid, _) = spawn_p2_164_combat_pair(
        67_020,
        67_021,
        "TurretAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(15.0, 10.0, 0.0, 0.0),
    );
    let prep_turret_ready = |mgr: &mut wow_map::MapManager, advance_ms: u32| {
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .with_creature_mut_like_cpp(creature_guid, |c| {
                if advance_ms > 0 {
                    c.advance_runtime_clock_like_cpp(advance_ms);
                }
                c.ai_ownership_mut().last_swing_ms = 0;
                c.ai_ownership_mut().swing_timer_ms = 0;
            });
    };
    manager
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(creature_guid, |c| {
            c.runtime_like_cpp_mut()
                .seed_runtime_rng_like_cpp(miss_seed);
        });

    // Cast 1: consumes charge 1; does NOT start normal 60s spell cooldown (C++ HandleCooldowns early return).
    prep_turret_ready(&mut manager, 1_000);
    let cast1 = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(cast1.casts_ready, 1, "cast1={cast1:?}");
    assert_eq!(cast1.spell_misses, 1);
    assert_eq!(cast1.canonical_cast_cooldown_rejections, 0);
    let (consumed_after_1, has_normal_cd) = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(creature_guid, |c| {
            let h = &c.unit().subsystems().spells.history;
            (
                h.consumed_charges(CHARGE_CAT),
                h.cooldown(SPELL_ID).is_some(),
            )
        })
        .unwrap();
    assert_eq!(consumed_after_1, 1);
    assert!(
        !has_normal_cd,
        "ConsumeCharge must return early without starting normal 60s cooldown"
    );

    // Cast 2 (+3s): consumes charge 2 chained off charge 1's recharge_end_ms.
    prep_turret_ready(&mut manager, 3_000);
    let cast2 = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(cast2.casts_ready, 1, "cast2={cast2:?}");
    assert_eq!(cast2.spell_misses, 1);

    // Attempt 3 (+5s -> elapsed ~9s < 16s): both charges recharging -> CooldownRejected!
    prep_turret_ready(&mut manager, 5_000);
    let blocked = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(blocked.casts_ready, 0, "blocked={blocked:?}");
    assert_eq!(blocked.canonical_cast_cooldown_rejections, 1);

    // Attempt 4 (+10s -> elapsed ~19s >= 16s): charge 1 recovered -> succeeds and chains charge 3!
    prep_turret_ready(&mut manager, 10_000);
    let cast3 = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(cast3.casts_ready, 1, "cast3={cast3:?}");
    assert_eq!(cast3.spell_misses, 1);
    assert_eq!(cast3.canonical_cast_cooldown_rejections, 0);
    let consumed_after_3 = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(creature_guid, |c| {
            c.unit()
                .subsystems()
                .spells
                .history
                .consumed_charges(CHARGE_CAT)
        })
        .unwrap();
    assert_eq!(
        consumed_after_3, 2,
        "expired charge 1 must be popped before consuming the recovered charge"
    );
}

#[path = "creature_spell_rules_tests_p2_171.rs"]
mod p2_171;

#[path = "creature_spell_rules_tests_p2_173.rs"]
mod p2_173;

#[path = "creature_spell_rules_tests_p2_176.rs"]
mod p2_176;

#[path = "creature_spell_rules_tests_p2_178.rs"]
mod p2_178;
