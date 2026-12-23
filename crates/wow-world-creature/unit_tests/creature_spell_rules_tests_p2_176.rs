// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.176 tests:
//! 1. `Creature::CanIgnoreFeignDeath()` (`CREATURE_FLAG_EXTRA_IGNORE_FEIGN_DEATH`,
//!    `Creature.h:281`, `Creature.cpp:2634-2641`) across aggro scan, stealth alert,
//!    threat-list victim retention, and `AssistDelayEvent` revalidation.
//! 2. Remaining C++ 3.4.3 `SpellInfo::CalcPowerCost` fields on creatures
//!    (`OptionalCost`, `SPELL_ATTR4_WEAPON_SPEED_COST_SCALING`, unused
//!    `ManaCostPerLevel`, and standalone `PowerCostMaxPct` when `PowerCostPct == 0.0`).

use crate::canonical_creatures::run_canonical_creature_aggro_phase_for_test_like_cpp;
use std::sync::Arc;

use wow_constants::{
    CreatureFlagsExtra, PowerType, UnitFlags, UnitFlags2, UnitState, WeaponAttackType,
};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_POWER_COST_SCHOOL, SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
};
use wow_data::{SpellPowerCostInfoLikeCpp, SpellShapeshiftFormEntry, SpellShapeshiftFormStore};
use wow_world_entities::creature_spell_planning::{
    creature_calc_spell_power_costs_like_cpp, creature_spell_check_power_like_cpp,
    creature_spell_take_power_like_cpp,
};
use wow_world_test_support::creature_ai::{
    aggro_candidate_like_cpp, aggro_hostile_config_like_cpp, creature_ai_test_spell_info_like_cpp,
};
use wow_world_test_support::map_objects::{
    add_canonical_test_creature_on_map, shared_map_manager, test_creature_guid,
};

use super::p2_173::spell_config_with_power_and_attrs;
use crate::creature_aggro_candidate_is_targetable_for_attack_like_cpp;

fn power_cost_row(power_type: i8) -> SpellPowerCostInfoLikeCpp {
    SpellPowerCostInfoLikeCpp {
        order_index: 0,
        power_type,
        mana_cost: 0,
        mana_cost_per_level: 0,
        mana_per_second: 0,
        power_cost_pct: 0.0,
        power_cost_max_pct: 0.0,
        power_pct_per_second: 0.0,
        required_aura_spell_id: 0,
        optional_cost: 0,
    }
}

#[test]
fn p2_176_creature_ignore_feign_death_aggro_threat_and_negative_gates_like_cpp() {
    let normal_guid = test_creature_guid(91_760);
    let detector_guid = test_creature_guid(91_761);
    let player_guid = ObjectGuid::create_player(1, 91_762);
    let config = aggro_hostile_config_like_cpp();

    let mut normal = wow_entities::Creature::new(false);
    normal
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(normal_guid);
    assert!(!normal.can_ignore_feign_death_like_cpp());

    let mut detector = wow_entities::Creature::new(false);
    detector
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(detector_guid);
    detector.set_flags_extra_runtime_like_cpp(CreatureFlagsExtra::IGNORE_FEIGN_DEATH.bits());
    assert!(detector.can_ignore_feign_death_like_cpp());

    // Feign-deathing player: UNIT_STATE_DIED + UNIT_FLAG2_FEIGN_DEATH.
    let mut feigned = aggro_candidate_like_cpp(player_guid, Position::new(10.0, 10.0, 0.0, 0.0));
    feigned.player_unit_state |= UnitState::DIED.bits();
    feigned.player_unit_flags2 |= UnitFlags2::FEIGN_DEATH.bits();
    assert!(
        !creature_aggro_candidate_is_targetable_for_attack_like_cpp(&normal, &feigned),
        "creature without IGNORE_FEIGN_DEATH must reject feign-deathing player"
    );
    assert!(
        creature_aggro_candidate_is_targetable_for_attack_like_cpp(&detector, &feigned),
        "creature with IGNORE_FEIGN_DEATH must see through UNIT_STATE_DIED + UNIT_FLAG2_FEIGN_DEATH"
    );

    // Negative: UNIT_STATE_DIED without UNIT_FLAG2_FEIGN_DEATH is still rejected even by detector.
    let mut died_without_flag2 = feigned.clone();
    died_without_flag2.player_unit_flags2 = 0;
    assert!(
        !creature_aggro_candidate_is_targetable_for_attack_like_cpp(&detector, &died_without_flag2),
        "C++ Creature::_IsTargetAcceptable requires UNIT_FLAG2_FEIGN_DEATH alongside UNIT_STATE_DIED"
    );

    // Negative: GM, IN_FLIGHT, and NON_ATTACKABLE remain rejected even with IGNORE_FEIGN_DEATH + FEIGN_DEATH.
    let mut feigned_gm = feigned.clone();
    feigned_gm.player_is_game_master = true;
    assert!(!creature_aggro_candidate_is_targetable_for_attack_like_cpp(
        &detector,
        &feigned_gm
    ));

    let mut feigned_in_flight = feigned.clone();
    feigned_in_flight.player_unit_state |= UnitState::IN_FLIGHT.bits();
    assert!(!creature_aggro_candidate_is_targetable_for_attack_like_cpp(
        &detector,
        &feigned_in_flight
    ));

    let mut feigned_non_attackable = feigned.clone();
    feigned_non_attackable.player_unit_flags |= UnitFlags::NON_ATTACKABLE.bits();
    assert!(!creature_aggro_candidate_is_targetable_for_attack_like_cpp(
        &detector,
        &feigned_non_attackable
    ));

    // End-to-end aggro phase: detector aggros feigned player while normal creature skips them,
    // and on a second tick in combat detector keeps the feigned player on its threat list while
    // a normal creature already fighting them evades.
    let canonical = shared_map_manager();
    let creature_pos = Position::new(11.0, 10.0, 0.0, 0.0);
    add_canonical_test_creature_on_map(&canonical, normal_guid, 1200, creature_pos, 0, 0, 0);
    add_canonical_test_creature_on_map(&canonical, detector_guid, 1201, creature_pos, 0, 0, 0);
    {
        let mut manager = canonical.lock().unwrap();
        let map = manager.find_map_mut(0, 0).unwrap().map_mut();
        map.with_creature_mut_like_cpp(normal_guid, |c| {
            c.unit_mut().set_level(25);
            c.unit_mut().set_faction(14);
        });
        map.with_creature_mut_like_cpp(detector_guid, |c| {
            c.unit_mut().set_level(25);
            c.unit_mut().set_faction(14);
            c.set_flags_extra_runtime_like_cpp(CreatureFlagsExtra::IGNORE_FEIGN_DEATH.bits());
        });
    }

    let outcome = run_canonical_creature_aggro_phase_for_test_like_cpp(
        &canonical,
        std::slice::from_ref(&feigned),
        config.clone(),
    );
    assert_eq!(outcome.aggro_starts, 1);
    assert_eq!(outcome.targetability_rejections, 1);
    assert_eq!(outcome.commands.len(), 1);
    assert_eq!(outcome.commands[0].attacker_guid, detector_guid);
    assert_eq!(outcome.commands[0].victim_guid, player_guid);

    // Put the normal creature into combat with the feigned player and run another tick:
    // normal creature must evade while detector stays engaged with the feigned player.
    {
        let mut manager = canonical.lock().unwrap();
        let map = manager.find_map_mut(0, 0).unwrap().map_mut();
        map.with_creature_mut_like_cpp(normal_guid, |c| {
            c.enter_combat(player_guid);
            c.unit_mut()
                .subsystems_mut()
                .combat
                .add_threat(player_guid, 100.0);
        });
    }
    let threat_outcome = run_canonical_creature_aggro_phase_for_test_like_cpp(
        &canonical,
        std::slice::from_ref(&feigned),
        config,
    );
    assert_eq!(
        threat_outcome.evades_started, 1,
        "only the normal creature must evade on Feign Death; detector keeps threat"
    );
    let detector_target = {
        let manager = canonical.lock().unwrap();
        manager
            .find_map(0, 0)
            .unwrap()
            .map()
            .with_creature_like_cpp(detector_guid, |c| c.ai_ownership().combat_target)
            .flatten()
    };
    assert_eq!(detector_target, Some(player_guid));
}

#[test]
fn p2_176_calc_power_cost_optional_cost_weapon_speed_and_343_unused_fields_like_cpp() {
    const SPELL_ID: u32 = 76_100;
    const FIRE_SCHOOL_MASK: u8 = 0x04;
    const SPELL_ATTR3_REQUIRES_MAIN_HAND_WEAPON: u32 = 0x0000_0400;
    const SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON: u32 = 0x0100_0000;
    const SPELL_ATTR4_WEAPON_SPEED_COST_SCALING: u32 = 0x0000_0400;

    let mut caster = wow_entities::Creature::new(false);
    caster.set_power_type(PowerType::Energy);
    caster
        .unit_mut()
        .set_power_index(PowerType::Energy, Some(1));
    caster.unit_mut().set_max_power(PowerType::Energy, 200);
    caster
        .unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_400);
    caster
        .unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, 1_500);

    // 1. OptionalCost clamping against remaining power (base 40 + optional 50):
    //    - 40 energy -> remaining 0 -> total 40
    //    - 65 energy -> remaining 25 -> total 65
    //    - 150 energy -> remaining 110 -> total 90
    let mut opt_row = power_cost_row(PowerType::Energy as i8);
    opt_row.mana_cost = 40;
    opt_row.optional_cost = 50;
    opt_row.mana_cost_per_level = 9; // Unused in C++ 3.4.3 CalcPowerCost.
    opt_row.power_cost_max_pct = 25.0; // Ignored when PowerCostPct == 0.0 in C++ 3.4.3.
    let cfg_opt = spell_config_with_power_and_attrs(SPELL_ID, vec![opt_row.clone()], [0; 15], 1);
    let spell_opt = cfg_opt
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();

    caster.unit_mut().set_power(PowerType::Energy, 40);
    let costs_40 =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_opt, 0, &cfg_opt).unwrap();
    assert_eq!(costs_40[0].amount, 40);

    caster.unit_mut().set_power(PowerType::Energy, 65);
    let costs_65 =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_opt, 0, &cfg_opt).unwrap();
    assert_eq!(costs_65[0].amount, 65);
    assert!(creature_spell_check_power_like_cpp(&caster, &costs_65));
    creature_spell_take_power_like_cpp(&mut caster, &costs_65);
    assert_eq!(caster.unit().get_power(PowerType::Energy), 0);

    caster.unit_mut().set_power(PowerType::Energy, 150);
    let costs_150 =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_opt, 0, &cfg_opt).unwrap();
    assert_eq!(costs_150[0].amount, 90);

    // 2. Flat school cost aura (73) skips OptionalCost while pct aura (72) applies to both
    //    (SpellInfo.cpp:4096-4121): base (40 + 20) * 50% = 30; optional 50 * 50% = 25 -> total 55.
    let mut cfg_aura =
        spell_config_with_power_and_attrs(SPELL_ID, vec![opt_row], [0; 15], FIRE_SCHOOL_MASK);
    {
        let store = Arc::get_mut(cfg_aura.spell_store.as_mut().unwrap()).unwrap();
        let mut flat_spell = creature_ai_test_spell_info_like_cpp(76_101, 1, 0);
        flat_spell.effects[0].effect = wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
        flat_spell.effects[0].effect_aura = SPELL_AURA_MOD_POWER_COST_SCHOOL;
        flat_spell.effects[0].effect_base_points = 20;
        flat_spell.effects[0].effect_misc_value_1 = i32::from(FIRE_SCHOOL_MASK);
        flat_spell.effects[0].effect_misc_value_2 = 1 << (PowerType::Energy as i32);
        store.insert(76_101, flat_spell);

        let mut pct_spell = creature_ai_test_spell_info_like_cpp(76_102, 1, 0);
        pct_spell.effects[0].effect = wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
        pct_spell.effects[0].effect_aura = SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT;
        pct_spell.effects[0].effect_base_points = -50;
        pct_spell.effects[0].effect_misc_value_1 = i32::from(FIRE_SCHOOL_MASK);
        pct_spell.effects[0].effect_misc_value_2 = 1 << (PowerType::Energy as i32);
        store.insert(76_102, pct_spell);
    }
    caster
        .unit_mut()
        .subsystems_mut()
        .auras
        .add_self_cast_addon_aura_application_with_effects_like_cpp(
            76_101,
            ObjectGuid::EMPTY,
            1,
            0,
            &[wow_entities::CreatureAddonAuraEffectLikeCpp {
                effect_index: 0,
                aura_type: SPELL_AURA_MOD_POWER_COST_SCHOOL,
                amount: 20,
                misc_value: i32::from(FIRE_SCHOOL_MASK),
            }],
        );
    caster
        .unit_mut()
        .subsystems_mut()
        .auras
        .add_self_cast_addon_aura_application_with_effects_like_cpp(
            76_102,
            ObjectGuid::EMPTY,
            1,
            0,
            &[wow_entities::CreatureAddonAuraEffectLikeCpp {
                effect_index: 0,
                aura_type: SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
                amount: -50,
                misc_value: i32::from(FIRE_SCHOOL_MASK),
            }],
        );
    let spell_aura = cfg_aura
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_aura =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_aura, 0, &cfg_aura).unwrap();
    assert_eq!(
        costs_aura[0].amount, 55,
        "flat aura 73 must apply only to base cost, pct aura 72 to both base and optional cost"
    );

    // 3. SPELL_ATTR4_WEAPON_SPEED_COST_SCALING: OFF_ATTACK vs BASE_ATTACK vs shapeshift CombatRoundTime.
    let mut shiv_caster = wow_entities::Creature::new(false);
    shiv_caster.set_power_type(PowerType::Energy);
    shiv_caster
        .unit_mut()
        .set_power_index(PowerType::Energy, Some(1));
    shiv_caster.unit_mut().set_max_power(PowerType::Energy, 200);
    shiv_caster.unit_mut().set_power(PowerType::Energy, 200);
    shiv_caster
        .unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_400);
    shiv_caster
        .unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, 1_500);

    let mut shiv_row = power_cost_row(PowerType::Energy as i8);
    shiv_row.mana_cost = 20;

    // Off-hand only (`!REQUIRES_MAIN_HAND && REQUIRES_OFF_HAND`): speed = 1500 -> +15 base (35) + 15 optional = 50.
    let mut attrs_off = [0; 15];
    attrs_off[3] = SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON;
    attrs_off[4] = SPELL_ATTR4_WEAPON_SPEED_COST_SCALING;
    let cfg_off = spell_config_with_power_and_attrs(SPELL_ID, vec![shiv_row.clone()], attrs_off, 1);
    let spell_off = cfg_off
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_off =
        creature_calc_spell_power_costs_like_cpp(&shiv_caster, spell_off, 0, &cfg_off).unwrap();
    assert_eq!(costs_off[0].amount, 50);

    // Main-hand + off-hand both set -> C++ uses BASE_ATTACK (2400 -> +24 base (44) + 24 optional = 68).
    let mut attrs_both = [0; 15];
    attrs_both[3] = SPELL_ATTR3_REQUIRES_MAIN_HAND_WEAPON | SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON;
    attrs_both[4] = SPELL_ATTR4_WEAPON_SPEED_COST_SCALING;
    let cfg_both =
        spell_config_with_power_and_attrs(SPELL_ID, vec![shiv_row.clone()], attrs_both, 1);
    let spell_both = cfg_both
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_both =
        creature_calc_spell_power_costs_like_cpp(&shiv_caster, spell_both, 0, &cfg_both).unwrap();
    assert_eq!(costs_both[0].amount, 68);

    // Shapeshifted: fails closed without SpellShapeshiftFormStore, then uses CombatRoundTime (1000 -> +10 base (30) + 10 opt = 40).
    shiv_caster.unit_mut().set_shapeshift_form_id_like_cpp(1);
    assert!(
        creature_calc_spell_power_costs_like_cpp(&shiv_caster, spell_off, 0, &cfg_off).is_err(),
        "shapeshifted creature with SPELL_ATTR4_WEAPON_SPEED_COST_SCALING must fail closed without SpellShapeshiftFormStore"
    );
    let mut cfg_form = cfg_off;
    cfg_form.spell_shapeshift_form_store =
        Some(Arc::new(SpellShapeshiftFormStore::from_entries([
            SpellShapeshiftFormEntry {
                id: 1,
                name: "Cat Form".to_string(),
                creature_type: 1,
                flags: 0,
                attack_icon_file_id: 0,
                bonus_action_bar: 0,
                combat_round_time: 1_000,
                damage_variance: 0.0,
                mount_type_id: 0,
                creature_display_id: [0; 4],
                preset_spell_id: [0; 8],
            },
        ])));
    let spell_form = cfg_form
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_form =
        creature_calc_spell_power_costs_like_cpp(&shiv_caster, spell_form, 0, &cfg_form).unwrap();
    assert_eq!(costs_form[0].amount, 40);
}
