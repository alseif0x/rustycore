// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.178 player `SpellInfo::CalcPowerCost` & `Spell::CheckPower` unit tests.

use std::time::Instant;

use wow_constants::{PowerType, SpellCastResult, SpellModOp, WeaponAttackType};
use wow_core::ObjectGuid;
use wow_data::character_progression::{PowerTypeEntry, PowerTypeStore};
use wow_data::spell::{attributes, aura_types};
use wow_data::{
    SpellClassOptionsEntry, SpellClassOptionsStore, SpellEffectInfo, SpellInfo,
    SpellPowerCostInfoLikeCpp, SpellShapeshiftFormEntry, SpellShapeshiftFormStore, SpellStore,
};
use wow_entities::{AuraApplicationLikeCpp, Player};

use super::{
    PlayerPowerCostCatalogsLikeCpp, calc_player_spell_power_costs_like_cpp,
    check_player_spell_power_costs_like_cpp,
};

const SPELL_ATTR1_USE_ALL_MANA: u32 = 0x0000_0002;
const SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON: u32 = 0x0100_0000;
const SPELL_ATTR4_WEAPON_SPEED_COST_SCALING: u32 = 0x0000_0400;
const FIRE_SCHOOL_MASK: i32 = 0x04;
const SPELLFAMILY_MAGE: u8 = 3;

fn power_row(order_index: u8, power_type: PowerType) -> SpellPowerCostInfoLikeCpp {
    SpellPowerCostInfoLikeCpp {
        order_index,
        power_type: power_type as i8,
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

fn spell_with_costs(spell_id: i32, power_costs: Vec<SpellPowerCostInfoLikeCpp>) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 2,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs,
        effects: Vec::new(),
    }
}

fn aura_spell(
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

fn rt_aura(slot: u8, spell_id: i32) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: ObjectGuid::EMPTY,
        slot,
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
    }
}

fn test_player(hp: u64, max_hp: u64, power_type: PowerType, power: i32, max_power: i32) -> Player {
    let mut p = Player::new(Some(1), false);
    p.unit_mut().set_max_health(max_hp);
    p.unit_mut().set_health(hp);
    p.unit_mut().set_power_index(power_type, Some(0));
    p.unit_mut().set_max_power(power_type, max_power);
    p.unit_mut().set_power(power_type, power);
    p.unit_mut().set_create_mana_like_cpp(1_000);
    p
}

#[test]
fn player_required_aura_use_all_mana_and_pct_costs_match_cpp() {
    const REQ_AURA: i32 = 88_001;
    let mut player = test_player(500, 1_000, PowerType::Mana, 420, 1_000);
    player.unit_mut().set_power_index(PowerType::Rage, Some(1));
    player.unit_mut().set_max_power(PowerType::Rage, 1_000);
    player.unit_mut().set_power(PowerType::Rage, 600);

    let power_types = PowerTypeStore::from_entries([PowerTypeEntry {
        id: 2,
        name_global_string_tag: String::new(),
        cost_global_string_tag: String::new(),
        power_type_enum: PowerType::Rage as i8,
        min_power: 0,
        max_base_power: 1_000,
        center_power: 0,
        default_power: 0,
        display_modifier: 10,
        regen_interrupt_time_ms: 0,
        regen_peace: 0.0,
        regen_combat: 0.0,
        flags: 0,
    }]);

    // 1. RequiredAuraSpellID gates cost row completely.
    let mut gated = power_row(0, PowerType::Mana);
    gated.mana_cost = 150;
    gated.required_aura_spell_id = REQ_AURA;
    let spell_gated = spell_with_costs(88_100, vec![gated]);
    let catalogs = PlayerPowerCostCatalogsLikeCpp {
        power_types: Some(&power_types),
        ..Default::default()
    };
    assert!(
        calc_player_spell_power_costs_like_cpp(&player, &spell_gated, 0, 1, catalogs).is_empty()
    );
    player
        .unit_mut()
        .subsystems_mut()
        .auras
        .insert_runtime_application_like_cpp(rt_aura(0, REQ_AURA));
    let charged = calc_player_spell_power_costs_like_cpp(&player, &spell_gated, 0, 1, catalogs);
    assert_eq!(charged.len(), 1);
    assert_eq!(charged[0].amount, 150);

    // 2. SPELL_ATTR1_USE_ALL_MANA drains full current Mana (420) and skips optional pass.
    let mut store = SpellStore::new();
    let mut all_mana_row = power_row(0, PowerType::Mana);
    all_mana_row.optional_cost = 50;
    let mut attrs_all = [0_u32; 15];
    attrs_all[1] = SPELL_ATTR1_USE_ALL_MANA;
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(88_101, 0, attrs_all);
    let spell_all = spell_with_costs(88_101, vec![all_mana_row]);
    let cat_store = PlayerPowerCostCatalogsLikeCpp {
        spell_store: Some(&store),
        power_types: Some(&power_types),
        ..Default::default()
    };
    let all_costs = calc_player_spell_power_costs_like_cpp(&player, &spell_all, 0, 1, cat_store);
    assert_eq!(all_costs.len(), 1);
    assert_eq!(all_costs[0].amount, 420);

    // 3. PowerCostPct on Health (25% of 1000 = 250), Mana (15% of 1000 create_mana = 150),
    // and Rage (20% of 1000 MaxBasePower = 200).
    let mut h = power_row(0, PowerType::Health);
    h.power_cost_pct = 25.0;
    let mut m = power_row(1, PowerType::Mana);
    m.power_cost_pct = 15.0;
    let mut r = power_row(2, PowerType::Rage);
    r.power_cost_pct = 20.0;
    let spell_pct = spell_with_costs(88_102, vec![h, m, r]);
    let pct_costs = calc_player_spell_power_costs_like_cpp(&player, &spell_pct, 0, 1, cat_store);
    assert_eq!(pct_costs.len(), 3);
    assert_eq!(pct_costs[0].amount, 250);
    assert_eq!(pct_costs[1].amount, 150);
    assert_eq!(pct_costs[2].amount, 200);

    // Health CheckPower: hp == 250 <= 250 -> CasterAurastate; hp == 251 -> Ok.
    player.unit_mut().set_health(250);
    assert_eq!(
        check_player_spell_power_costs_like_cpp(&player, &pct_costs),
        Err(SpellCastResult::CasterAurastate)
    );
    player.unit_mut().set_health(251);
    assert_eq!(
        check_player_spell_power_costs_like_cpp(&player, &pct_costs),
        Ok(())
    );
    // Insufficient Mana -> NoPower.
    player.unit_mut().set_power(PowerType::Mana, 100);
    assert_eq!(
        check_player_spell_power_costs_like_cpp(&player, &pct_costs),
        Err(SpellCastResult::NoPower)
    );
}

#[test]
fn player_optional_aura_63_spell_mods_weapon_speed_and_ignore_modifiers_match_cpp() {
    const SPELL_ID: i32 = 88_200;
    const AURA_ADD_63: i32 = 88_201;
    const AURA_FLAT_107: i32 = 88_202;
    const AURA_PCT_108: i32 = 88_203;
    const AURA_SCHOOL_FLAT_73: i32 = 88_204;
    const AURA_SCHOOL_PCT_72: i32 = 88_205;

    let mut store = SpellStore::new();
    store.insert(
        AURA_ADD_63,
        aura_spell(
            AURA_ADD_63,
            aura_types::SPELL_AURA_MOD_ADDITIONAL_POWER_COST,
            40,
            PowerType::Mana as i32,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    store.insert(
        AURA_FLAT_107,
        aura_spell(
            AURA_FLAT_107,
            aura_types::SPELL_AURA_ADD_FLAT_MODIFIER,
            -20,
            SpellModOp::PowerCost0 as i32,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    store.insert(
        AURA_PCT_108,
        aura_spell(
            AURA_PCT_108,
            aura_types::SPELL_AURA_ADD_PCT_MODIFIER,
            -50,
            SpellModOp::PowerCost0 as i32,
            0,
            [0x01, 0, 0, 0],
        ),
    );
    store.insert(
        AURA_SCHOOL_FLAT_73,
        aura_spell(
            AURA_SCHOOL_FLAT_73,
            aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL,
            10,
            FIRE_SCHOOL_MASK,
            1 << (PowerType::Mana as i32),
            [0; 4],
        ),
    );
    store.insert(
        AURA_SCHOOL_PCT_72,
        aura_spell(
            AURA_SCHOOL_PCT_72,
            aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
            100,
            FIRE_SCHOOL_MASK,
            1 << (PowerType::Mana as i32),
            [0; 4],
        ),
    );

    let class_options = SpellClassOptionsStore::from_entries([
        SpellClassOptionsEntry {
            id: 1,
            spell_id: SPELL_ID,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0x01, 0, 0, 0],
        },
        SpellClassOptionsEntry {
            id: 2,
            spell_id: AURA_ADD_63,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 3,
            spell_id: AURA_FLAT_107,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
        SpellClassOptionsEntry {
            id: 4,
            spell_id: AURA_PCT_108,
            modal_next_spell: 0,
            spell_class_set: SPELLFAMILY_MAGE,
            spell_class_mask: [0; 4],
        },
    ]);

    let mut row = power_row(0, PowerType::Mana);
    row.mana_cost = 100;
    row.optional_cost = 20;
    let spell = spell_with_costs(SPELL_ID, vec![row]);

    let mut player = test_player(1_000, 1_000, PowerType::Mana, 1_000, 1_000);
    {
        let auras = &mut player.unit_mut().subsystems_mut().auras;
        auras.insert_runtime_application_like_cpp(rt_aura(0, AURA_ADD_63));
        auras.insert_runtime_application_like_cpp(rt_aura(1, AURA_FLAT_107));
        auras.insert_runtime_application_like_cpp(rt_aura(2, AURA_PCT_108));
        auras.insert_runtime_application_like_cpp(rt_aura(3, AURA_SCHOOL_FLAT_73));
        auras.insert_runtime_application_like_cpp(rt_aura(4, AURA_SCHOOL_PCT_72));
    }

    let catalogs = PlayerPowerCostCatalogsLikeCpp {
        spell_store: Some(&store),
        class_options: Some(&class_options),
        ..Default::default()
    };

    // Base pass:
    //   100 + 10 (school flat 73) = 110
    //   + 100% (school pct 72) = 220
    //   SpellMod PowerCost0: (220 - 20 flat) * 0.50 = 100
    // Optional pass:
    //   20 (OptionalCost) + 40 (aura 63) = 60
    //   NO school flat 73!
    //   + 100% (school pct 72) = 120
    //   SpellMod PowerCost0 optional (pct ONLY, flat -20 ignored on result): 120 * 0.50 = 60
    // Total = 100 + 60 = 160.
    let costs = calc_player_spell_power_costs_like_cpp(
        &player,
        &spell,
        0,
        FIRE_SCHOOL_MASK,
        catalogs,
    );
    assert_eq!(costs[0].amount, 160);

    // SPELL_ATTR3_IGNORE_CASTER_MODIFIERS bypasses SpellMod PowerCost0 on both passes:
    // Base: 220, Optional: 120 -> Total = 340.
    let mut ignore_attrs = [0_u32; 15];
    ignore_attrs[3] = attributes::SPELL_ATTR3_IGNORE_CASTER_MODIFIERS;
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(SPELL_ID, 0, ignore_attrs);
    let catalogs_ignore = PlayerPowerCostCatalogsLikeCpp {
        spell_store: Some(&store),
        class_options: Some(&class_options),
        ..Default::default()
    };
    let ignored = calc_player_spell_power_costs_like_cpp(
        &player,
        &spell,
        0,
        FIRE_SCHOOL_MASK,
        catalogs_ignore,
    );
    assert_eq!(ignored[0].amount, 340);

    // Weapon-speed cost scaling: off-hand (1400 ms -> +14 per pass) vs shapeshift (1000 ms -> +10 per pass).
    let mut rogue = test_player(1_000, 1_000, PowerType::Energy, 100, 100);
    rogue
        .unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::BaseAttack, 2_600);
    rogue
        .unit_mut()
        .set_base_attack_time_like_cpp(WeaponAttackType::OffAttack, 1_400);
    let mut shiv_attrs = [0_u32; 15];
    shiv_attrs[3] = SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON;
    shiv_attrs[4] = SPELL_ATTR4_WEAPON_SPEED_COST_SCALING;
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(88_210, 0, shiv_attrs);
    let mut shiv_row = power_row(0, PowerType::Energy);
    shiv_row.mana_cost = 20;
    let shiv_spell = spell_with_costs(88_210, vec![shiv_row]);

    let forms = SpellShapeshiftFormStore::from_entries([SpellShapeshiftFormEntry {
        id: 1,
        name: "Cat".into(),
        creature_type: 0,
        flags: 0,
        attack_icon_file_id: 0,
        bonus_action_bar: 0,
        combat_round_time: 1_000,
        damage_variance: 0.0,
        mount_type_id: 0,
        creature_display_id: [0; 4],
        preset_spell_id: [0; wow_data::MAX_SHAPESHIFT_SPELLS],
    }]);
    let cat_shiv = PlayerPowerCostCatalogsLikeCpp {
        spell_store: Some(&store),
        shapeshift_forms: Some(&forms),
        ..Default::default()
    };
    // OH 1400 ms -> base 20 + 14 = 34, optional 0 + 14 = 14 -> total 48.
    let oh_costs = calc_player_spell_power_costs_like_cpp(&rogue, &shiv_spell, 0, 1, cat_shiv);
    assert_eq!(oh_costs[0].amount, 48);

    // Shapeshift form 1 (CombatRoundTime 1000 ms) overrides weapon speed -> base 20+10=30, opt 10 -> 40.
    rogue.unit_mut().set_shapeshift_form_id_like_cpp(1);
    let cat_costs = calc_player_spell_power_costs_like_cpp(&rogue, &shiv_spell, 0, 1, cat_shiv);
    assert_eq!(cat_costs[0].amount, 40);
}
