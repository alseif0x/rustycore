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
