//! Session-free melee attack table, damage-taken, white-swing roll, and armor
//! reduction tests moved from `wow-world`
//! (`session/tests/scenarios_combat_4/{attack_table_outcomes,melee_damage_taken,white_swing_damage}.rs`)
//! under #1441 T1.

use crate::aura_effects::{AppliedAuraEffectLikeCpp as Effect, creature_aura_effects_like_cpp};
use crate::melee_damage::{armor_reduced_damage_like_cpp as reduced, white_swing_roll_like_cpp};
use crate::melee_rules::{
    RepresentedMeleeDamageTakenLikeCpp as Taken, melee_damage_taken_apply_like_cpp,
    melee_damage_taken_flat_pct_like_cpp, melee_outcome_presentation_like_cpp,
};
use wow_combat::{RepresentedMeleeOutcomeLikeCpp as Outcome, melee_outcome_damage_like_cpp};
use wow_core::ObjectGuid;

#[test]
fn melee_attack_table_outcome_effects_match_calculate_melee_damage_like_cpp() {
    use wow_packet::packets::combat::{
        HIT_INFO_AFFECTS_VICTIM, HIT_INFO_BLOCK, HIT_INFO_CRITICAL_HIT, HIT_INFO_CRUSHING,
        HIT_INFO_GLANCING, HIT_INFO_MISS, HIT_INFO_OFFHAND, HIT_INFO_SWING_NO_HIT_SOUND,
        VICTIM_STATE_DODGE, VICTIM_STATE_EVADES, VICTIM_STATE_HIT, VICTIM_STATE_INTACT,
        VICTIM_STATE_PARRY,
    };

    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Evade, 100, 80, 80, 1.0, 30.0),
        (0, 0, 100)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Miss, 100, 80, 80, 1.0, 30.0),
        (0, 0, 100)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Dodge, 100, 80, 80, 1.0, 30.0),
        (0, 0, 100)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Parry, 100, 80, 80, 1.0, 30.0),
        (0, 0, 100)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Hit, 100, 80, 80, 1.0, 30.0),
        (100, 0, 100)
    );
    assert_eq!(
        // C++ assigns `OriginalDamage` after the doubling, so a critical swing
        // publishes the doubled value as its original too (`Unit.cpp:1370-1378`).
        melee_outcome_damage_like_cpp(Outcome::Crit, 100, 80, 80, 1.0, 30.0),
        (200, 0, 200)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Crit, 100, 80, 80, 2.0, 30.0),
        (400, 0, 400)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Crushing, 101, 80, 80, 1.0, 30.0),
        (151, 0, 151)
    );
    // C++ `CalculatePct(damage, GetBlockPercent)` with the flat 30% creature
    // base (`Unit.h:947`).
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Block, 100, 80, 80, 1.0, 30.0),
        (70, 30, 100)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Block, 7, 80, 80, 1.0, 30.0),
        (5, 2, 7)
    );
    // C++ `leveldif = min(victimLevel - attackerLevel, 3)` then
    // `reducePercent = 1 - leveldif * 0.1`.
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Glancing, 100, 80, 81, 1.0, 30.0),
        (90, 0, 100)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Glancing, 100, 80, 84, 1.0, 30.0),
        (70, 0, 100)
    );
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Glancing, 100, 80, 90, 1.0, 30.0),
        (70, 0, 100)
    );

    // C++ returns before any band on a physical-immune victim, publishing a
    // zero `HITINFO_NORMALSWING` with `VICTIMSTATE_IS_IMMUNE`.
    assert_eq!(
        melee_outcome_damage_like_cpp(Outcome::Immune, 100, 80, 80, 1.0, 30.0),
        (0, 0, 100)
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Immune, false),
        (0, wow_packet::packets::combat::VICTIM_STATE_IS_IMMUNE)
    );

    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Evade, false),
        (
            HIT_INFO_MISS | HIT_INFO_SWING_NO_HIT_SOUND,
            VICTIM_STATE_EVADES
        )
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Miss, false),
        (HIT_INFO_MISS, VICTIM_STATE_INTACT)
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Dodge, false),
        (HIT_INFO_AFFECTS_VICTIM, VICTIM_STATE_DODGE)
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Parry, false),
        (HIT_INFO_AFFECTS_VICTIM, VICTIM_STATE_PARRY)
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Glancing, false),
        (
            HIT_INFO_AFFECTS_VICTIM | HIT_INFO_GLANCING,
            VICTIM_STATE_HIT
        )
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Block, false),
        (HIT_INFO_AFFECTS_VICTIM | HIT_INFO_BLOCK, VICTIM_STATE_HIT)
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Crit, false),
        (
            HIT_INFO_AFFECTS_VICTIM | HIT_INFO_CRITICAL_HIT,
            VICTIM_STATE_HIT
        )
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Crushing, false),
        (
            HIT_INFO_AFFECTS_VICTIM | HIT_INFO_CRUSHING,
            VICTIM_STATE_HIT
        )
    );
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Hit, false),
        (HIT_INFO_AFFECTS_VICTIM, VICTIM_STATE_HIT)
    );
    // C++ sets `HITINFO_OFFHAND` before the table for `OFF_ATTACK`.
    assert_eq!(
        melee_outcome_presentation_like_cpp(Outcome::Hit, true),
        (HIT_INFO_AFFECTS_VICTIM | HIT_INFO_OFFHAND, VICTIM_STATE_HIT)
    );
}

#[test]
fn creature_aura_effects_resolve_the_applied_mask_like_cpp() {
    use wow_data::spell::aura_types::{
        SPELL_AURA_MOD_DAMAGE_TAKEN, SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN,
    };

    let caster = ObjectGuid::create_player(1, 91);
    let mut spell_store = wow_data::SpellStore::new();
    spell_store.insert(
        91_130,
        wow_data::SpellInfo {
            spell_id: 91_130,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
            effect_base_points: -50,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(SPELL_AURA_MOD_DAMAGE_TAKEN),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![
                wow_data::SpellEffectInfo {
                    effect_index: 0,
                    effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    effect_aura: SPELL_AURA_MOD_DAMAGE_TAKEN,
                    effect_misc_value_1: 0x01,
                    effect_base_points: -50,
                    ..Default::default()
                },
                wow_data::SpellEffectInfo {
                    effect_index: 1,
                    effect: wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
                    effect_aura: SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN,
                    effect_misc_value_1: 0,
                    effect_base_points: -5,
                    ..Default::default()
                },
            ],
        },
    );

    // Only effect 0 is applied, so only its aura type is resolved.
    let effects = creature_aura_effects_like_cpp(
        &[wow_entities::AppliedAuraRef::new(91_130, caster, 0, 0b1)],
        &spell_store,
        0,
        None,
    );
    assert_eq!(effects.len(), 1);
    assert_eq!(effects[0].aura_type, SPELL_AURA_MOD_DAMAGE_TAKEN);
    assert_eq!(effects[0].misc_value, 0x01);
    assert_eq!(effects[0].amount, -50);
    assert_eq!(effects[0].caster_guid, caster);

    // Both effects when the application's mask covers both slots.
    let effects = creature_aura_effects_like_cpp(
        &[wow_entities::AppliedAuraRef::new(91_130, caster, 0, 0b11)],
        &spell_store,
        0,
        None,
    );
    assert_eq!(effects.len(), 2);
    assert_eq!(effects[1].aura_type, SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN);
    assert_eq!(effects[1].amount, -5);
}

#[test]
fn melee_damage_taken_matches_cpp_like_cpp() {
    use wow_data::spell::aura_types::{
        SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, SPELL_AURA_MOD_DAMAGE_TAKEN,
        SPELL_AURA_MOD_MELEE_DAMAGE_FROM_CASTER, SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN,
        SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT,
    };

    let attacker = ObjectGuid::create_player(1, 92);
    let effect = |aura_type, misc_value, amount, caster_guid| Effect {
        slot: 0,
        spell_id: 1,
        caster_guid,
        aura_type,
        misc_value,
        misc_value_b: 0,
        amount,
    };

    // A normal-school `MOD_DAMAGE_TAKEN` and a `MOD_MELEE_DAMAGE_TAKEN` sum
    // into the flat benefit; a fire-school row does not cover normal damage.
    let effects = [
        effect(SPELL_AURA_MOD_DAMAGE_TAKEN, 0x01, -20, attacker),
        effect(SPELL_AURA_MOD_DAMAGE_TAKEN, 0x04, -100, attacker),
        effect(SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN, 0, -5, attacker),
    ];
    let taken = melee_damage_taken_flat_pct_like_cpp(&effects, &[], attacker, 0x01);
    assert_eq!(
        taken,
        Taken {
            flat: -25,
            pct: 1.0
        }
    );
    assert_eq!(melee_damage_taken_apply_like_cpp(taken, 100), 75);
    // C++ returns zero before the arithmetic when the flat benefit absorbs the
    // whole hit.
    assert_eq!(melee_damage_taken_apply_like_cpp(taken, 10), 0);

    // Percent terms multiply: school mask, caster-restricted and the melee
    // taken percentage.
    let effects = [
        effect(SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, 0x01, -50, attacker),
        effect(SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT, 0, -50, attacker),
        effect(SPELL_AURA_MOD_MELEE_DAMAGE_FROM_CASTER, 0, 100, attacker),
        // Another caster's aura must not apply.
        effect(
            SPELL_AURA_MOD_MELEE_DAMAGE_FROM_CASTER,
            0,
            100,
            ObjectGuid::create_player(1, 93),
        ),
    ];
    let taken = melee_damage_taken_flat_pct_like_cpp(&effects, &[], attacker, 0x01);
    // `0.5 * 0.5 * 2.0`.
    assert_eq!(taken.pct, 0.5);
    assert_eq!(melee_damage_taken_apply_like_cpp(taken, 101), 50);

    // The Sanctified Wrath bypass shrinks the reduction with the attacker's
    // normal-school `SPELL_AURA_MOD_IGNORE_TARGET_RESIST`.
    let taken = melee_damage_taken_flat_pct_like_cpp(
        &[effect(
            SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
            0x01,
            -50,
            attacker,
        )],
        &[(0x01, 100)],
        attacker,
        0x01,
    );
    assert_eq!(taken.pct, 1.0);
    // A bypass that does not cover the school leaves the reduction alone.
    let taken = melee_damage_taken_flat_pct_like_cpp(
        &[effect(
            SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
            0x01,
            -50,
            attacker,
        )],
        &[(0x04, 100)],
        attacker,
        0x01,
    );
    assert_eq!(taken.pct, 0.5);
}

#[test]
fn white_swing_roll_bounds_follow_calculate_damage_like_cpp() {
    // C++ `Unit::CalculateDamage` clamps both bounds at zero, orders them and
    // truncates to `uint32` before the roll (`Unit.cpp:2426-2435`).
    assert_eq!(white_swing_roll_like_cpp(0.0, 0.0), 0);
    assert_eq!(white_swing_roll_like_cpp(-4.0, -2.0), 0);
    // An inverted, fractional range is ordered and truncated: `urand(5, 9)`.
    for _ in 0..64 {
        let rolled = white_swing_roll_like_cpp(9.9, 5.2);
        assert!((5..=9).contains(&rolled), "rolled {rolled} outside [5, 9]");
    }
}

#[test]
fn armor_reduction_matches_calc_armor_reduced_damage_like_cpp() {
    // C++ `Unit::CalcArmorReducedDamage` (`Unit.cpp:1623-1685`) with a level-80
    // attacker: `levelModifier = 80 + 4.5 * 21 = 174.5`. Rows are
    // `(damage, attacker level, victim level, armour, CR_ARMOR_PENETRATION %,
    //   MOD_TARGET_RESISTANCE sum, MOD_IGNORE_TARGET_RESIST %, BYPASS_ARMOR %, expected)`.
    let cases: &[(u32, u8, u8, i32, f32, i32, f32, f32, u32)] = &[
        // No armour.
        (1_000, 80, 80, 0, 0.0, 0, 0.0, 0.0, 1_000),
        // 5,000 armour: `ceil(1000 * (1 - 0.247127))`.
        (1_000, 80, 80, 5_000, 0.0, 0, 0.0, 0.0, 753),
        // A 25% CR_ARMOR_PENETRATION rating ignores a quarter of the armour.
        (1_000, 80, 80, 5_000, 25.0, 0, 0.0, 0.0, 803),
        // 100% of that rating removes the whole armour value.
        (1_000, 80, 80, 5_000, 100.0, 0, 0.0, 0.0, 1_000),
        // The reduction clamps at 75%.
        (1_000, 80, 80, 10_000_000, 0.0, 0, 0.0, 0.0, 250),
        // A negative MOD_TARGET_RESISTANCE sum cancels the armour.
        (1_000, 80, 80, 5_000, 0.0, -5_000, 0.0, 0.0, 1_000),
        // A victim below level 60 uses `maxArmorPen = 400 + 85 * level`.
        (1_000, 80, 10, 500, 0.0, 0, 0.0, 0.0, 969),
        // `std::floor(AddPct(armor, -amount))` per ignore-resist effect.
        (1_000, 80, 80, 5_000, 0.0, 0, 50.0, 0.0, 860),
        (1_000, 80, 80, 5_000, 0.0, 0, 100.0, 0.0, 1_000),
        (1_000, 80, 80, 5_000, 0.0, 0, -50.0, 0.0, 671),
        // `CalculatePct(armor, 100 - min(bypass, 100))` for
        // `SPELL_AURA_BYPASS_ARMOR_FOR_CASTER`, applied before the
        // target-resistance sum (884 if applied after).
        (1_000, 80, 80, 5_000, 0.0, 0, 0.0, 50.0, 860),
        (1_000, 80, 80, 5_000, 0.0, 0, 0.0, 100.0, 1_000),
        (1_000, 80, 80, 5_000, 0.0, 0, 0.0, 150.0, 1_000),
        (1_000, 80, 80, 5_000, 0.0, -1_000, 0.0, 50.0, 911),
        (1_000, 80, 80, 5_000, 0.0, 0, 0.0, -50.0, 671),
    ];
    for &(damage, attacker, victim, armor, pen, target_resist, ignore, bypass, expected) in cases {
        assert_eq!(
            reduced(
                damage,
                attacker,
                victim,
                armor,
                pen,
                target_resist,
                ignore,
                bypass
            ),
            expected,
            "armour {armor}, pen {pen}, targetResist {target_resist}, ignore {ignore}, bypass {bypass}"
        );
    }
}

#[test]
fn melee_damage_taken_cheat_death_45182_reduces_white_swings_like_cpp() {
    use wow_data::spell::aura_types::SPELL_AURA_DUMMY;

    let attacker = ObjectGuid::create_player(1, 94);
    let victim = ObjectGuid::create_player(1, 95);
    let effects = [
        Effect {
            slot: 0,
            spell_id: 45_182,
            caster_guid: victim,
            aura_type: SPELL_AURA_DUMMY,
            misc_value: 0,
            misc_value_b: 0,
            amount: -90,
        },
        // Non-45182 dummy aura must not reduce melee damage taken.
        Effect {
            slot: 1,
            spell_id: 99_999,
            caster_guid: victim,
            aura_type: SPELL_AURA_DUMMY,
            misc_value: 0,
            misc_value_b: 0,
            amount: -50,
        },
    ];
    let taken = melee_damage_taken_flat_pct_like_cpp(&effects, &[], attacker, 0x01);
    assert!(
        (taken.pct - 0.1).abs() < 1e-6,
        "expected 0.1, got {}",
        taken.pct
    );
    assert_eq!(melee_damage_taken_apply_like_cpp(taken, 1_000), 100);
}

#[test]
fn victim_melee_spell_damage_taken_covers_melee_ranged_shred_bleed_dot_cheat_death_and_bypass_like_cpp()
 {
    use crate::aura_session::{
        apply_melee_damage_bonus_taken_like_cpp, victim_melee_spell_damage_taken_like_cpp,
    };
    use wow_data::spell::aura_types::{
        SPELL_AURA_DUMMY, SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, SPELL_AURA_MOD_DAMAGE_TAKEN,
        SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT, SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN,
        SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT, SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN,
        SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN, SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT,
        SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER,
    };
    use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    use wow_data::{SpellClassOptionsEntry, SpellClassOptionsStore, SpellEffectInfo, SpellInfo};
    use wow_entities::AuraApplicationLikeCpp;

    let caster = ObjectGuid::create_player(1, 201);
    let other_caster = ObjectGuid::create_player(1, 202);
    let victim = ObjectGuid::create_player(1, 203);

    let mk_spell = |id: i32, aura_type: i32, bp: i32, misc1: i32| SpellInfo {
        spell_id: id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_APPLY_AURA,
        effect_base_points: bp,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(aura_type),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: aura_type,
            effect_base_points: bp,
            effect_misc_value_1: misc1,
            ..Default::default()
        }],
    };
    let mk_aura = |slot: u8, spell_id: i32, caster_guid: ObjectGuid| AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: 1,
        aura_flags: 0,
        effect_mask: 0b1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: std::time::Instant::now(),
    };

    let mut store = wow_data::SpellStore::new();
    store.insert(1001, mk_spell(1001, SPELL_AURA_MOD_DAMAGE_TAKEN, 20, 0x01));
    store.insert(
        1002,
        mk_spell(1002, SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN, 30, 0),
    );
    store.insert(
        1003,
        mk_spell(1003, SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN, 40, 0),
    );
    store.insert(
        1004,
        mk_spell(1004, SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN, -50, 0x01),
    );
    store.insert(
        1005,
        mk_spell(1005, SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT, 20, 0),
    );
    store.insert(
        1006,
        mk_spell(1006, SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT, 50, 0),
    );
    store.insert(
        1007,
        mk_spell(
            1007,
            SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER,
            25,
            0x01,
        ),
    );
    store.insert(
        1008,
        mk_spell(1008, SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT, 30, 15),
    );
    store.insert(
        1009,
        mk_spell(1009, SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN, 10, 0x01),
    );
    store.insert(45_182, mk_spell(45_182, SPELL_AURA_DUMMY, -90, 0));

    let class_options = SpellClassOptionsStore::from_entries([SpellClassOptionsEntry {
        id: 1,
        spell_id: 5221, // Shred
        modal_next_spell: 0,
        spell_class_set: 7, // SPELLFAMILY_DRUID
        spell_class_mask: [0x0000_8000, 0, 0, 0],
    }]);

    // 1. Melee direct hit: flat 14 (+20) + 125 (+30) = +50 (ignores ranged 113);
    // pct 87 (0.5) * 126 (1.2) * caster-matched 270 (1.25) = 0.75 (ignores 114, other-caster 270, 295).
    let mut victim_auras = wow_entities::AuraSubsystem::default();
    for aura in [
        mk_aura(0, 1001, victim),
        mk_aura(1, 1002, victim),
        mk_aura(2, 1003, victim),
        mk_aura(3, 1004, victim),
        mk_aura(4, 1005, victim),
        mk_aura(5, 1006, victim),
        mk_aura(6, 1007, caster),
        mk_aura(7, 1007, other_caster),
        mk_aura(8, 1009, victim),
    ] {
        victim_auras.insert_runtime_application_like_cpp(aura);
    }
    let (flat, pct) = victim_melee_spell_damage_taken_like_cpp(
        &victim_auras,
        Some(&store),
        None,
        Some(&class_options),
        caster,
        0x01,
        9999,
        0,
        0,
        false,
        false,
        &[],
    );
    assert_eq!(flat, 50);
    assert!((pct - 0.75).abs() < 1e-5, "expected 0.75, got {pct}");
    assert_eq!(apply_melee_damage_bonus_taken_like_cpp(150, flat, pct), 150);

    // 2. Ranged direct hit: flat 14 (+20) + 113 (+40) = +60; pct 87 (0.5) * 114 (1.5) * 270 (1.25) = 0.9375.
    let (flat_r, pct_r) = victim_melee_spell_damage_taken_like_cpp(
        &victim_auras,
        Some(&store),
        None,
        Some(&class_options),
        caster,
        0x01,
        9999,
        0,
        0,
        true,
        false,
        &[],
    );
    assert_eq!(flat_r, 60);
    assert!(
        (pct_r - 0.9375).abs() < 1e-5,
        "expected 0.9375, got {pct_r}"
    );

    // 3. Druid Shred injects MECHANIC_BLEED (15) -> picks up 255 (+30%), and is_dot picks up 295 (+10%),
    // while Cheat Death 45182 multiplies by 0.1 and Sanctified Wrath 123 (+50% bypass) halves the total
    // damage reduction `1.0 - TakenTotalMod` at the end of `MeleeDamageBonusTaken` (`Unit.cpp:7758-7773`).
    let mut shred_victim_auras = wow_entities::AuraSubsystem::default();
    for aura in [
        mk_aura(0, 1004, victim),   // -50% taken (0.5)
        mk_aura(1, 1008, victim),   // +30% bleed taken (1.3)
        mk_aura(2, 1009, victim),   // +10% periodic taken (1.1)
        mk_aura(3, 45_182, victim), // -90% Cheat Death (0.1)
    ] {
        shred_victim_auras.insert_runtime_application_like_cpp(aura);
    }
    let (flat_s, pct_s) = victim_melee_spell_damage_taken_like_cpp(
        &shred_victim_auras,
        Some(&store),
        None,
        Some(&class_options),
        caster,
        0x01,
        5221,
        0,
        0,
        false,
        true,
        &[50],
    );
    assert_eq!(flat_s, 0);
    let raw_pct: f32 = 0.5 * 1.3 * 1.1 * 0.1;
    let expected_pct = 1.0 - (1.0 - raw_pct) * 0.5;
    assert!(
        (pct_s - expected_pct).abs() < 1e-5,
        "expected {expected_pct}, got {pct_s}"
    );
    assert_eq!(apply_melee_damage_bonus_taken_like_cpp(100, -150, 2.0), 0);
}
