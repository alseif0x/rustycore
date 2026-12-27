// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.178 creature `SpellInfo::CalcPowerCost` parity tests:
//! 1. `SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL` via `sNpcManaCostScalerGameTable`
//!    (`gt/NPCManaCostScaler.txt`) + `SpellLevels.db2` (`SpellInfo.cpp:4158-4167`).
//! 2. `SPELL_AURA_MOD_ADDITIONAL_POWER_COST` (`63`) optional power cost matching
//!    `MiscValue == PowerType` + `IsAffectingSpell(this)` (`SpellInfo.cpp:4067-4072`),
//!    deduplication across applied/runtime aura tables, and fail-closed authority checks.

use std::sync::Arc;
use std::time::Instant;

use wow_constants::PowerType;
use wow_core::ObjectGuid;
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_ADDITIONAL_POWER_COST, SPELL_AURA_MOD_POWER_COST_SCHOOL,
    SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
};
use wow_data::{
    SpellClassOptionsEntry, SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellLevelsEntry,
    SpellLevelsStore, SpellPowerCostInfoLikeCpp,
};
use wow_entities::{AuraApplicationLikeCpp, CreatureAddonAuraEffectLikeCpp};
use wow_world_entities::creature_spell_planning::creature_calc_spell_power_costs_like_cpp;

use super::p2_173::spell_config_with_power_and_attrs;

const SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL: u32 = 0x0008_0000;
const FIRE_SCHOOL_MASK: u8 = 0x04;
const SPELLFAMILY_MAGE: u8 = 3;
const SPELLFAMILY_PRIEST: u8 = 6;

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

fn aura_spell_info(
    spell_id: i32,
    aura_type: i32,
    base_points: i32,
    misc_1: i32,
    misc_2: i32,
    class_mask: [u32; 4],
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 6,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: 6,
            effect_aura: aura_type,
            effect_base_points: base_points,
            effect_misc_value_1: misc_1,
            effect_misc_value_2: misc_2,
            effect_spell_class_mask: class_mask,
            ..Default::default()
        }],
    }
}

#[test]
fn p2_178_creature_npc_mana_cost_scaler_and_gates_like_cpp() {
    const SPELL_ID: u32 = 78_100;
    let mut flat_mana = power_cost_row(PowerType::Mana as i8);
    flat_mana.mana_cost = 100;

    let mut attrs = [0_u32; 15];
    attrs[0] = SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL;

    let mut config = spell_config_with_power_and_attrs(SPELL_ID, vec![flat_mana], attrs, 1);
    let mut caster = wow_entities::Creature::new(false);
    caster.set_power_type(PowerType::Mana);
    caster.unit_mut().set_max_power(PowerType::Mana, 2_000);
    caster.unit_mut().set_power(PowerType::Mana, 1_500);
    caster.unit_mut().set_level(80);

    // 1. Missing SpellLevelsStore fails closed.
    {
        let spell = config
            .spell_store
            .as_ref()
            .unwrap()
            .get(SPELL_ID as i32)
            .unwrap();
        assert!(creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).is_err());
    }

    // 2. SpellLevelsStore present with SpellLevel = 20, but scaler table not loaded -> fails closed.
    config.spell_levels_store = Some(Arc::new(SpellLevelsStore::from_entries([
        SpellLevelsEntry {
            id: 1,
            difficulty_id: 0,
            base_level: 20,
            max_level: 80,
            spell_level: 20,
            max_passive_aura_level: 0,
            spell_id: SPELL_ID,
        },
    ])));
    {
        let spell = config
            .spell_store
            .as_ref()
            .unwrap()
            .get(SPELL_ID as i32)
            .unwrap();
        assert!(creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).is_err());
    }

    // 3. Load NPCManaCostScaler: level 20 = 1.0, level 80 = 2.5, level 10 = 0.4.
    {
        let store = Arc::get_mut(config.spell_store.as_mut().unwrap()).unwrap();
        store.insert_npc_mana_cost_scaler_like_cpp(10, 0.4);
        store.insert_npc_mana_cost_scaler_like_cpp(20, 1.0);
        store.insert_npc_mana_cost_scaler_like_cpp(80, 2.5);
    }

    // Scaling up: 100 * (2.5 / 1.0) = 250.
    let spell = config
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let up = creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).unwrap();
    assert_eq!(up[0].amount, 250);

    // Scaling down: level 10 -> 100 * (0.4 / 1.0) = 40.
    caster.unit_mut().set_level(10);
    let down = creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).unwrap();
    assert_eq!(down[0].amount, 40);

    // Out-of-range level (e.g., level 99 not in table): C++ skips scaling (no clamping) -> 100.
    caster.unit_mut().set_level(99);
    let oob = creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).unwrap();
    assert_eq!(oob[0].amount, 100);

    // Player-controlled creature skips NPC scaler -> 100 even at level 80.
    caster.unit_mut().set_level(80);
    caster
        .unit_mut()
        .subsystems_mut()
        .control
        .controlled_by_player = true;
    let controlled = creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).unwrap();
    assert_eq!(controlled[0].amount, 100);
    caster
        .unit_mut()
        .subsystems_mut()
        .control
        .controlled_by_player = false;

    // PowerCostPct != 0.0 skips NPC scaler (`G3D::fuzzyEq(power->PowerCostPct, 0.0f)`).
    let mut pct_mana = power_cost_row(PowerType::Mana as i8);
    pct_mana.mana_cost = 100;
    pct_mana.power_cost_pct = 10.0;
    caster.unit_mut().set_create_mana_like_cpp(500);
    let mut cfg_pct = spell_config_with_power_and_attrs(SPELL_ID + 1, vec![pct_mana], attrs, 1);
    cfg_pct.spell_levels_store = Some(Arc::new(SpellLevelsStore::from_entries([
        SpellLevelsEntry {
            id: 2,
            difficulty_id: 0,
            base_level: 20,
            max_level: 80,
            spell_level: 20,
            max_passive_aura_level: 0,
            spell_id: SPELL_ID + 1,
        },
    ])));
    Arc::get_mut(cfg_pct.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_npc_mana_cost_scaler_like_cpp(20, 1.0);
    Arc::get_mut(cfg_pct.spell_store.as_mut().unwrap())
        .unwrap()
        .insert_npc_mana_cost_scaler_like_cpp(80, 2.5);
    let spell_pct = cfg_pct
        .spell_store
        .as_ref()
        .unwrap()
        .get((SPELL_ID + 1) as i32)
        .unwrap();
    let pct_costs =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_pct, 0, &cfg_pct).unwrap();
    // 100 + 10% of 500 = 150 (NOT multiplied by 2.5).
    assert_eq!(pct_costs[0].amount, 150);

    // SpellLevel == 0 skips scaling even when scaler table is empty.
    let mut cfg_zero_lvl = spell_config_with_power_and_attrs(
        SPELL_ID + 2,
        vec![{
            let mut r = power_cost_row(PowerType::Mana as i8);
            r.mana_cost = 60;
            r
        }],
        attrs,
        1,
    );
    cfg_zero_lvl.spell_levels_store = Some(Arc::new(SpellLevelsStore::from_entries([])));
    let spell_zero = cfg_zero_lvl
        .spell_store
        .as_ref()
        .unwrap()
        .get((SPELL_ID + 2) as i32)
        .unwrap();
    let zero_costs =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_zero, 0, &cfg_zero_lvl).unwrap();
    assert_eq!(zero_costs[0].amount, 60);
}

#[test]
fn p2_178_creature_additional_power_cost_aura_63_and_dedup_like_cpp() {
    const SPELL_ID: u32 = 78_200;
    const AURA_MATCH_MANA: i32 = 78_201;
    const AURA_WRONG_POWER: i32 = 78_202;
    const AURA_WRONG_FAMILY: i32 = 78_203;
    const AURA_WRONG_MASK: i32 = 78_204;
    const AURA_FAMILY_ZERO: i32 = 78_205;
    const AURA_FLAT_73: i32 = 78_206;
    const AURA_PCT_72: i32 = 78_207;

    let mut row = power_cost_row(PowerType::Mana as i8);
    row.mana_cost = 100;
    row.optional_cost = 20;

    let mut config =
        spell_config_with_power_and_attrs(SPELL_ID, vec![row], [0; 15], FIRE_SCHOOL_MASK);
    {
        let store = Arc::get_mut(config.spell_store.as_mut().unwrap()).unwrap();
        store.insert(
            AURA_MATCH_MANA,
            aura_spell_info(
                AURA_MATCH_MANA,
                SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
                30,
                PowerType::Mana as i32,
                0,
                [0x01, 0, 0, 0],
            ),
        );
        store.insert(
            AURA_WRONG_POWER,
            aura_spell_info(
                AURA_WRONG_POWER,
                SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
                99,
                PowerType::Rage as i32,
                0,
                [0x01, 0, 0, 0],
            ),
        );
        store.insert(
            AURA_WRONG_FAMILY,
            aura_spell_info(
                AURA_WRONG_FAMILY,
                SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
                99,
                PowerType::Mana as i32,
                0,
                [0x01, 0, 0, 0],
            ),
        );
        store.insert(
            AURA_WRONG_MASK,
            aura_spell_info(
                AURA_WRONG_MASK,
                SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
                99,
                PowerType::Mana as i32,
                0,
                [0x02, 0, 0, 0],
            ),
        );
        store.insert(
            AURA_FAMILY_ZERO,
            aura_spell_info(
                AURA_FAMILY_ZERO,
                SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
                10,
                PowerType::Mana as i32,
                0,
                [0, 0, 0, 0],
            ),
        );
        store.insert(
            AURA_FLAT_73,
            aura_spell_info(
                AURA_FLAT_73,
                SPELL_AURA_MOD_POWER_COST_SCHOOL,
                10,
                i32::from(FIRE_SCHOOL_MASK),
                1 << (PowerType::Mana as i32),
                [0; 4],
            ),
        );
        store.insert(
            AURA_PCT_72,
            aura_spell_info(
                AURA_PCT_72,
                SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
                50,
                i32::from(FIRE_SCHOOL_MASK),
                1 << (PowerType::Mana as i32),
                [0; 4],
            ),
        );
    }

    let mut caster = wow_entities::Creature::new(false);
    caster.set_power_type(PowerType::Mana);
    caster.unit_mut().set_max_power(PowerType::Mana, 500);
    caster.unit_mut().set_power(PowerType::Mana, 500);
    assert!(
        caster
            .unit_mut()
            .subsystems_mut()
            .auras
            .add_self_cast_addon_aura_application_with_effects_like_cpp(
                AURA_MATCH_MANA as u32,
                ObjectGuid::EMPTY,
                1,
                0,
                &[CreatureAddonAuraEffectLikeCpp {
                    effect_index: 0,
                    aura_type: SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
                    amount: 30,
                    misc_value: PowerType::Mana as i32,
                }],
            )
    );
    let slot = caster
        .unit()
        .subsystems()
        .auras
        .applied_aura_effects_of_type_like_cpp(SPELL_AURA_MOD_ADDITIONAL_POWER_COST)[0]
        .0;

    // 1. Active aura 63 without SpellClassOptionsStore fails closed.
    {
        let spell = config
            .spell_store
            .as_ref()
            .unwrap()
            .get(SPELL_ID as i32)
            .unwrap();
        assert!(creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).is_err());
    }

    // 2. Wire SpellClassOptionsStore + duplicate the same slot in runtime_applications_like_cpp
    // to prove no double-counting occurs.
    config.spell_class_options_store = Some(Arc::new(SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_ID as i32,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: AURA_MATCH_MANA,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: AURA_WRONG_POWER,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: AURA_WRONG_FAMILY,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_PRIEST,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 5,
            spell_id: AURA_WRONG_MASK,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
    ])));

    let rt_aura = |s: u8, id: i32| AuraApplicationLikeCpp {
        spell_id: id,
        difficulty_id: 0,
        caster_guid: ObjectGuid::EMPTY,
        slot: s,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0b01,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    };
    {
        let auras = &mut caster.unit_mut().subsystems_mut().auras;
        // Same slot as applied aura -> must be deduplicated, NOT +60!
        auras.insert_runtime_application_like_cpp(rt_aura(slot, AURA_MATCH_MANA));
        // Non-matching power/family/mask must be ignored:
        auras.insert_runtime_application_like_cpp(rt_aura(10, AURA_WRONG_POWER));
        auras.insert_runtime_application_like_cpp(rt_aura(11, AURA_WRONG_FAMILY));
        auras.insert_runtime_application_like_cpp(rt_aura(12, AURA_WRONG_MASK));
        // Family 0 aura affects every spell (`SpellInfo::IsAffected` returns true): +10.
        auras.insert_runtime_application_like_cpp(rt_aura(13, AURA_FAMILY_ZERO));
        // Flat 73 (+10) applies ONLY to base pass; Pct 72 (+50%) applies to BOTH passes.
        auras.insert_runtime_application_like_cpp(rt_aura(14, AURA_FLAT_73));
        auras.insert_runtime_application_like_cpp(rt_aura(15, AURA_PCT_72));
    }

    // Base: (100 + 10 flat) * 1.50 = 165.
    // Optional: (20 + 30 match + 10 family0) = 60 -> NO flat 73! -> * 1.50 = 90.
    // Total with 500 mana: 165 + 90 = 255.
    let spell = config
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let full = creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).unwrap();
    assert_eq!(full[0].amount, 255);

    // Remaining-power clamp: with 200 mana, remaining after 165 base is 35 < 90 -> total 200.
    caster.unit_mut().set_power(PowerType::Mana, 200);
    let clamped = creature_calc_spell_power_costs_like_cpp(&caster, spell, 0, &config).unwrap();
    assert_eq!(clamped[0].amount, 200);
}
