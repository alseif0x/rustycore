// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.173 live creature-spell `SpellInfo::CalcPowerCost`,
//! `Spell::CheckPower`, and `Spell::TakePower` parity tests.

use super::*;
use wow_data::SpellPowerCostInfoLikeCpp;
use wow_data::character_progression::{PowerTypeEntry, PowerTypeStore};
use wow_data::spell::aura_types::{
    SPELL_AURA_MOD_POWER_COST_SCHOOL, SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
};
use wow_world_core::runtime_plan::RecipientRule;
use wow_world_entities::creature_spell_planning::{
    creature_calc_spell_power_costs_like_cpp, creature_spell_check_power_like_cpp,
    creature_spell_take_power_like_cpp,
};
use wow_world_entities::creature_spell_publication::creature_spell_cast_log_data_with_costs_like_cpp;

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

pub(super) fn spell_config_with_power_and_attrs(
    spell_id: u32,
    power_costs: Vec<SpellPowerCostInfoLikeCpp>,
    attributes: [u32; 15],
    school_mask: u8,
) -> wow_world_core::session::CreatureAggroConfigLikeCpp {
    let mut spell = creature_ai_test_spell_info_like_cpp(spell_id as i32, 6, 0);
    spell.power_costs = power_costs;
    let mut config = creature_ai_spell_test_config_like_cpp(spell, true, 30.0);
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
    let store = Arc::get_mut(config.spell_store.as_mut().unwrap())
        .expect("fresh test SpellStore Arc should be unique");
    let mut effective_attrs = attributes;
    effective_attrs[0] |= 0x0000_0010; // SPELL_ATTR0_IS_ABILITY
    store.insert_spell_misc_attributes_for_difficulty_like_cpp(spell_id as i32, 0, effective_attrs);
    store.insert_spell_hit_metadata_for_difficulty_like_cpp(
        spell_id as i32,
        0,
        wow_data::SpellHitMetadataLikeCpp {
            category_id: 0,
            charge_category_id: 0,
            defense_type: 2,
            spell_mechanic: 0,
            school_mask,
            effect_mechanics: [(0_u32, 0_i32)].into_iter().collect(),
        },
    );
    config
}

#[test]
fn p2_173_creature_spell_flat_mana_check_power_take_power_and_log_data() {
    const SPELL_ID: u32 = 73_100;
    let mut cost = power_cost_row(PowerType::Mana as i8);
    cost.mana_cost = 100;
    let config = spell_config_with_power_and_attrs(SPELL_ID, vec![cost], [0; 15], 1);

    let (mut manager, creature_guid, _victim_guid) = spawn_p2_164_combat_pair(
        73_001,
        73_002,
        "TurretAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    {
        let c = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(creature_guid)
            .unwrap();
        c.set_power_type(PowerType::Mana);
        c.unit_mut().set_max_power(PowerType::Mana, 500);
        c.unit_mut().set_power(PowerType::Mana, 120);
        c.ai_ownership_mut().last_swing_ms = 0;
        c.ai_ownership_mut().swing_timer_ms = 0;
    }

    // Cast 1: 120 >= 100 mana -> succeeds, deducts 100 -> 20, and SMSG_SPELL_GO log
    // carries post-TakePower amount (20) and cost (100) per Spell.cpp:3819 -> 3843.
    let out1 = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(out1.casts_ready, 1, "out1={out1:?}");
    assert_eq!(out1.canonical_cast_power_rejections, 0);
    let (mana_after_1, post_log) = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(creature_guid, |c| {
            let costs = vec![wow_data::SpellPowerCostLikeCpp {
                power_type: PowerType::Mana as i8,
                amount: 100,
            }];
            (
                c.unit().get_power(PowerType::Mana),
                creature_spell_cast_log_data_with_costs_like_cpp(c, &costs, 0),
            )
        })
        .unwrap();
    assert_eq!(
        mana_after_1, 20,
        "TakePower must deduct 100 mana (120 -> 20)"
    );
    let post_log = post_log.expect("accredited post-TakePower SpellCastLogData");
    assert!(
        post_log.power_data.iter().any(|row| {
            row.power_type == PowerType::Mana as i32 && row.amount == 20 && row.cost == 100
        }),
        "expected post-TakePower mana row (amount=20, cost=100), got {:?}",
        post_log.power_data
    );

    // Verify the published full_go_packet_bytes embeds the post-TakePower (Mana=0, amount=20, cost=100) tuple.
    let (basic_len, full_bytes) = out1
        .plan
        .events
        .iter()
        .find_map(|event| match &event.recipients {
            RecipientRule::NearbyVisibleDurableSpellCast {
                basic_go_packet_bytes,
                full_go_packet_bytes,
                ..
            } => Some((basic_go_packet_bytes.len(), full_go_packet_bytes.as_slice())),
            _ => None,
        })
        .expect("committed cast should publish NearbyVisibleDurableSpellCast");
    assert!(full_bytes.len() > basic_len);
    let mut expected_power_row_bytes = Vec::with_capacity(12);
    expected_power_row_bytes.extend_from_slice(&(PowerType::Mana as i32).to_le_bytes());
    expected_power_row_bytes.extend_from_slice(&20_i32.to_le_bytes());
    expected_power_row_bytes.extend_from_slice(&100_i32.to_le_bytes());
    assert!(
        full_bytes
            .windows(expected_power_row_bytes.len())
            .any(|w| w == expected_power_row_bytes.as_slice()),
        "SMSG_SPELL_GO full log payload must encode post-TakePower (power_type=0, amount=20, cost=100)"
    );

    // Re-arm turret swing timer & runtime RNG authority so Cast 2 attempts with only 20 mana.
    {
        let c = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(creature_guid)
            .unwrap();
        c.advance_runtime_clock_like_cpp(15_000);
        c.ai_ownership_mut().last_swing_ms = 0;
        c.ai_ownership_mut().swing_timer_ms = 0;
        c.runtime_like_cpp_mut()
            .seed_runtime_rng_like_cpp(0x73_0002);
    }

    // Cast 2: 20 < 100 mana -> CheckPower rejects with PowerRejected; mana unchanged;
    // TurretAI still resets BASE_ATTACK per UnitAI::DoSpellAttackIfReady.
    let out2 = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(out2.casts_ready, 0, "out2={out2:?}");
    assert_eq!(out2.canonical_cast_power_rejections, 1, "out2={out2:?}");
    let (mana_after_2, can_swing_after_2) = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(creature_guid, |c| {
            (c.unit().get_power(PowerType::Mana), c.can_swing())
        })
        .unwrap();
    assert_eq!(mana_after_2, 20);
    assert!(
        !can_swing_after_2,
        "TurretAI DoSpellAttackIfReady must reset BASE_ATTACK even when CheckPower fails"
    );
}

#[test]
fn p2_173_combat_ai_power_rejection_preserves_repeat_schedule_and_rng() {
    const SPELL_ID: u32 = 73_101;
    let mut cost = power_cost_row(PowerType::Mana as i8);
    cost.mana_cost = 80;
    let config = spell_config_with_power_and_attrs(SPELL_ID, vec![cost], [0; 15], 1);

    let (mut manager, creature_guid, _victim_guid) = spawn_p2_164_combat_pair(
        73_011,
        73_012,
        "CombatAI",
        SPELL_ID,
        wow_core::Position::new(10.0, 10.0, 0.0, 0.0),
        wow_core::Position::new(12.0, 10.0, 0.0, 0.0),
    );
    {
        let c = manager
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_creature_mut(creature_guid)
            .unwrap();
        c.set_power_type(PowerType::Mana);
        c.unit_mut().set_max_power(PowerType::Mana, 200);
        c.unit_mut().set_power(PowerType::Mana, 10);
    }

    let out = run_p2_164_spell_tick(&mut manager, &config);
    assert_eq!(out.casts_ready, 0, "out={out:?}");
    assert_eq!(out.canonical_cast_power_rejections, 1);
    let mana_after = manager
        .find_map(0, 0)
        .unwrap()
        .map()
        .with_creature_like_cpp(creature_guid, |c| c.unit().get_power(PowerType::Mana))
        .unwrap();
    assert_eq!(mana_after, 10, "rejected cast must not deduct mana");
}

#[test]
fn p2_173_calc_power_costs_pct_health_mana_powertype_required_aura_use_all_and_school_auras() {
    const SPELL_ID: u32 = 73_200;
    const FIRE_SCHOOL_MASK: u8 = 0x04;
    const SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL: u32 = 0x0008_0000;
    const SPELL_ATTR1_USE_ALL_MANA: u32 = 0x0000_0002;
    const SPELL_ATTR4_WEAPON_SPEED_COST_SCALING: u32 = 0x0000_0400;

    let mut caster = wow_entities::Creature::new(false);
    caster.unit_mut().set_max_health(1_000);
    caster.unit_mut().set_health(101);
    caster.set_power_type(PowerType::Mana);
    caster.unit_mut().set_create_mana_like_cpp(500);
    caster.unit_mut().set_max_power(PowerType::Mana, 600);
    caster.unit_mut().set_power(PowerType::Mana, 250);
    caster
        .unit_mut()
        .set_power_index(PowerType::Energy, Some(1));
    caster.unit_mut().set_max_power(PowerType::Energy, 100);
    caster.unit_mut().set_power(PowerType::Energy, 30);

    // 1. Health pct (10% of 1000 = 100): CheckPower rejects <= 100 and accepts 101 -> TakePower leaves 1 HP.
    let mut hp_row = power_cost_row(PowerType::Health as i8);
    hp_row.power_cost_pct = 10.0;
    let cfg_hp = spell_config_with_power_and_attrs(SPELL_ID, vec![hp_row], [0; 15], 1);
    let spell_hp = cfg_hp
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_hp = creature_calc_spell_power_costs_like_cpp(&caster, spell_hp, 0, &cfg_hp).unwrap();
    assert_eq!(costs_hp.len(), 1);
    assert_eq!(costs_hp[0].amount, 100);
    assert!(creature_spell_check_power_like_cpp(&caster, &costs_hp));
    creature_spell_take_power_like_cpp(&mut caster, &costs_hp);
    assert_eq!(caster.current_health(), 1);
    caster.unit_mut().set_health(100);
    assert!(
        !creature_spell_check_power_like_cpp(&caster, &costs_hp),
        "C++ Spell.cpp:7185 rejects POWER_HEALTH when health <= cost"
    );

    // 2. Mana pct (20% of create_mana 500 = 100).
    let mut mana_pct = power_cost_row(PowerType::Mana as i8);
    mana_pct.power_cost_pct = 20.0;
    let cfg_mana = spell_config_with_power_and_attrs(SPELL_ID, vec![mana_pct], [0; 15], 1);
    let spell_mana = cfg_mana
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_mana =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_mana, 0, &cfg_mana).unwrap();
    assert_eq!(costs_mana[0].amount, 100);

    // 3. Energy pct (25% of PowerType.db2 MaxBasePower 100 = 25): fail-closed without PowerTypeStore.
    let mut energy_pct = power_cost_row(PowerType::Energy as i8);
    energy_pct.power_cost_pct = 25.0;
    let mut cfg_energy = spell_config_with_power_and_attrs(SPELL_ID, vec![energy_pct], [0; 15], 1);
    let spell_energy = cfg_energy
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    assert!(
        creature_calc_spell_power_costs_like_cpp(&caster, spell_energy, 0, &cfg_energy).is_err(),
        "non-mana/non-health PowerCostPct must fail closed when PowerTypeStore is absent"
    );
    cfg_energy.power_type_store = Some(Arc::new(PowerTypeStore::from_entries([PowerTypeEntry {
        id: 1,
        name_global_string_tag: "ENERGY".to_string(),
        cost_global_string_tag: "ENERGY_COST".to_string(),
        power_type_enum: PowerType::Energy as i8,
        min_power: 0,
        max_base_power: 100,
        center_power: 0,
        default_power: 100,
        display_modifier: 1,
        regen_interrupt_time_ms: 0,
        regen_peace: 10.0,
        regen_combat: 10.0,
        flags: 0x0080,
    }])));
    let costs_energy =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_energy, 0, &cfg_energy).unwrap();
    assert_eq!(costs_energy[0].amount, 25);

    // 4. RequiredAuraSpellID skips cost unless caster has the aura.
    let mut req_row = power_cost_row(PowerType::Mana as i8);
    req_row.mana_cost = 75;
    req_row.required_aura_spell_id = 8888;
    let cfg_req = spell_config_with_power_and_attrs(SPELL_ID, vec![req_row], [0; 15], 1);
    let spell_req = cfg_req
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    assert!(
        creature_calc_spell_power_costs_like_cpp(&caster, spell_req, 0, &cfg_req)
            .unwrap()
            .is_empty()
    );
    caster
        .unit_mut()
        .subsystems_mut()
        .auras
        .add_self_cast_addon_aura_like_cpp(8888, ObjectGuid::EMPTY);
    let costs_req =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_req, 0, &cfg_req).unwrap();
    assert_eq!(costs_req.len(), 1);
    assert_eq!(costs_req[0].amount, 75);

    // 5. SPELL_ATTR1_USE_ALL_MANA drains current mana (250).
    let mut attrs_all = [0; 15];
    attrs_all[1] = SPELL_ATTR1_USE_ALL_MANA;
    let cfg_all = spell_config_with_power_and_attrs(
        SPELL_ID,
        vec![power_cost_row(PowerType::Mana as i8)],
        attrs_all,
        1,
    );
    let spell_all = cfg_all
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_all =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_all, 0, &cfg_all).unwrap();
    assert_eq!(costs_all[0].amount, 250);

    // 6. SPELL_AURA_MOD_POWER_COST_SCHOOL (+20) + SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT (-50%)
    // on Fire mana spell (base 100 -> 120 -> 60).
    let mut fire_mana = power_cost_row(PowerType::Mana as i8);
    fire_mana.mana_cost = 100;
    let mut cfg_aura =
        spell_config_with_power_and_attrs(SPELL_ID, vec![fire_mana], [0; 15], FIRE_SCHOOL_MASK);
    {
        let store = Arc::get_mut(cfg_aura.spell_store.as_mut().unwrap())
            .expect("fresh test SpellStore Arc should be unique");
        let mut flat_aura_spell = creature_ai_test_spell_info_like_cpp(73_201, 1, 0);
        flat_aura_spell.effects[0].effect =
            wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
        flat_aura_spell.effects[0].effect_aura = SPELL_AURA_MOD_POWER_COST_SCHOOL;
        flat_aura_spell.effects[0].effect_base_points = 20;
        flat_aura_spell.effects[0].effect_misc_value_1 = i32::from(FIRE_SCHOOL_MASK);
        flat_aura_spell.effects[0].effect_misc_value_2 = 1 << (PowerType::Mana as i32);
        store.insert(73_201, flat_aura_spell);

        let mut pct_aura_spell = creature_ai_test_spell_info_like_cpp(73_202, 1, 0);
        pct_aura_spell.effects[0].effect =
            wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
        pct_aura_spell.effects[0].effect_aura = SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT;
        pct_aura_spell.effects[0].effect_base_points = -50;
        pct_aura_spell.effects[0].effect_misc_value_1 = i32::from(FIRE_SCHOOL_MASK);
        pct_aura_spell.effects[0].effect_misc_value_2 = 1 << (PowerType::Mana as i32);
        store.insert(73_202, pct_aura_spell);
    }

    caster
        .unit_mut()
        .subsystems_mut()
        .auras
        .add_self_cast_addon_aura_application_with_effects_like_cpp(
            73_201,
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
            73_202,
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
    let spell_fire = cfg_aura
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_fire =
        creature_calc_spell_power_costs_like_cpp(&caster, spell_fire, 0, &cfg_aura).unwrap();
    assert_eq!(costs_fire[0].amount, 60);

    // 7. Fail-closed check: SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL on flat mana
    // (awaiting sNpcManaCostScalerGameTable), while SPELL_ATTR4_WEAPON_SPEED_COST_SCALING
    // is now evaluated live (P2.176). Use a fresh caster without section-6 auras so
    // the fresh SpellStore tests the attribute gates directly.
    let mut attr_caster = wow_entities::Creature::new(false);
    attr_caster.set_power_type(PowerType::Mana);
    attr_caster.unit_mut().set_max_power(PowerType::Mana, 600);
    attr_caster.unit_mut().set_power(PowerType::Mana, 250);
    attr_caster
        .unit_mut()
        .set_base_attack_time_like_cpp(wow_constants::WeaponAttackType::BaseAttack, 2_000);

    let mut attrs_scale = [0; 15];
    attrs_scale[0] = SPELL_ATTR0_SCALES_WITH_CREATURE_LEVEL;
    let mut flat_mana = power_cost_row(PowerType::Mana as i8);
    flat_mana.mana_cost = 40;
    let cfg_scale =
        spell_config_with_power_and_attrs(SPELL_ID, vec![flat_mana.clone()], attrs_scale, 1);
    let spell_scale = cfg_scale
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    assert!(
        creature_calc_spell_power_costs_like_cpp(&attr_caster, spell_scale, 0, &cfg_scale).is_err()
    );

    let mut attrs_shiv = [0; 15];
    attrs_shiv[4] = SPELL_ATTR4_WEAPON_SPEED_COST_SCALING;
    let cfg_shiv = spell_config_with_power_and_attrs(SPELL_ID, vec![flat_mana], attrs_shiv, 1);
    let spell_shiv = cfg_shiv
        .spell_store
        .as_ref()
        .unwrap()
        .get(SPELL_ID as i32)
        .unwrap();
    let costs_shiv =
        creature_calc_spell_power_costs_like_cpp(&attr_caster, spell_shiv, 0, &cfg_shiv).unwrap();
    // Base 40 + speed/100 (20) = 60, plus optional pass speed/100 (20) clamped to remaining mana -> 80.
    assert_eq!(costs_shiv[0].amount, 80);
}
