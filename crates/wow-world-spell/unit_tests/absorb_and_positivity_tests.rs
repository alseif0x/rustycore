//! Session-free melee absorb and spell positivity tests moved from `wow-world` (#1441 T1).

use wow_core::ObjectGuid;

use crate::aura_effects::{
    AppliedAuraEffectLikeCpp, RepresentedAbsorbShieldLikeCpp as Shield,
    RepresentedHealAbsorbShieldLikeCpp as HealShield, RepresentedManaShieldLikeCpp as ManaShield,
};
use crate::melee_rules::{
    represented_absorb_priority_like_cpp, represented_heal_absorb_like_cpp,
    represented_melee_absorb_like_cpp, represented_melee_ignore_absorb_like_cpp,
    represented_melee_ignored_absorb_amount_like_cpp, represented_melee_mana_absorb_like_cpp,
};

fn threat_spell_info_like_cpp(spell_id: i32, effect: u32, damage: i32) -> wow_data::SpellInfo {
    wow_data::SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 0,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![wow_data::SpellEffectInfo {
            effect_index: 0,
            effect,
            effect_base_points: damage,
            ..Default::default()
        }],
    }
}

#[test]
fn represented_melee_absorb_matches_calc_absorb_resist_like_cpp() {
    let shield = |slot: u8, spell_id: i32, amount: i32| Shield {
        slot,
        effect_index: 0,
        spell_id,
        category_id: 0,
        amount,
        cannot_be_ignored: false,
    };

    let none = represented_melee_absorb_like_cpp(&[], 100, 0.0);
    assert_eq!(none.absorbed, 0);
    assert_eq!(none.damage, 100);
    assert!(none.consumed.is_empty());

    let zero = represented_melee_absorb_like_cpp(&[shield(0, 91_200, 500)], 0, 0.0);
    assert_eq!(zero.absorbed, 0);
    assert_eq!(zero.damage, 0);
    assert!(zero.consumed.is_empty());

    let partial = represented_melee_absorb_like_cpp(&[shield(3, 91_200, 30)], 10, 0.0);
    assert_eq!(partial.absorbed, 10);
    assert_eq!(partial.damage, 0);
    assert_eq!(partial.consumed.len(), 1);
    assert_eq!(partial.consumed[0].slot, 3);
    assert_eq!(partial.consumed[0].consumed, 10);
    assert_eq!(partial.consumed[0].remaining, 20);
    assert!(!partial.consumed[0].removed);

    let exact = represented_melee_absorb_like_cpp(&[shield(4, 91_200, 10)], 10, 0.0);
    assert_eq!(exact.absorbed, 10);
    assert_eq!(exact.damage, 0);
    assert_eq!(exact.consumed[0].remaining, 0);
    assert!(exact.consumed[0].removed);

    let spill = represented_melee_absorb_like_cpp(&[shield(5, 91_200, 4)], 10, 0.0);
    assert_eq!(spill.absorbed, 4);
    assert_eq!(spill.damage, 6);
    assert_eq!(spill.consumed[0].consumed, 4);
    assert!(spill.consumed[0].removed);

    let infinite = represented_melee_absorb_like_cpp(&[shield(6, 91_200, -1)], 10, 0.0);
    assert_eq!(infinite.absorbed, 0);
    assert_eq!(infinite.damage, 10);
    assert_eq!(infinite.consumed[0].consumed, 0);
    assert_eq!(infinite.consumed[0].remaining, -1);
    assert!(!infinite.consumed[0].removed);

    let ordered = represented_melee_absorb_like_cpp(
        &[
            shield(7, 91_201, 10),
            Shield {
                slot: 8,
                effect_index: 0,
                spell_id: 91_202,
                category_id: 471,
                amount: 10,
                cannot_be_ignored: false,
            },
            shield(9, 86949, 10),
        ],
        10,
        0.0,
    );
    assert_eq!(ordered.absorbed, 10);
    assert_eq!(ordered.damage, 0);
    assert_eq!(
        ordered.consumed.len(),
        1,
        "the loop stops once the damage is absorbed"
    );
    assert_eq!(
        ordered.consumed[0].slot, 8,
        "the Ice Barrier rank spends first"
    );
    assert!(ordered.consumed[0].removed);
}

#[test]
fn represented_absorb_priority_matches_absorb_aura_order_pred_like_cpp() {
    let shield = |spell_id: i32, category_id: u32| Shield {
        slot: 0,
        effect_index: 0,
        spell_id,
        category_id,
        amount: 0,
        cannot_be_ignored: false,
    };
    let fel_blossom = represented_absorb_priority_like_cpp(&shield(28527, 0));
    let ice_barrier = represented_absorb_priority_like_cpp(&shield(11426, 471));
    let sacrifice = represented_absorb_priority_like_cpp(&shield(7812, 0));
    let plain = represented_absorb_priority_like_cpp(&shield(91_203, 0));
    let cauterize = represented_absorb_priority_like_cpp(&shield(86949, 0));
    let redemption = represented_absorb_priority_like_cpp(&shield(20711, 0));
    assert!(fel_blossom < ice_barrier);
    assert!(ice_barrier < sacrifice);
    assert!(sacrifice < plain);
    assert!(plain < cauterize);
    assert!(cauterize < redemption);
}

#[test]
fn represented_melee_mana_absorb_matches_calc_absorb_resist_like_cpp() {
    let shield = |slot: u8, amount: i32, mana_multiplier: f32| ManaShield {
        slot,
        effect_index: 0,
        spell_id: 91_520,
        amount,
        mana_multiplier,
        cannot_be_ignored: false,
    };

    let none = represented_melee_mana_absorb_like_cpp(&[], 10, 100, 0.0);
    assert_eq!((none.absorbed, none.damage, none.mana_spent), (0, 10, 0));
    let zero = represented_melee_mana_absorb_like_cpp(&[shield(0, 30, 1.0)], 0, 100, 0.0);
    assert_eq!((zero.absorbed, zero.damage, zero.mana_spent), (0, 0, 0));

    let full = represented_melee_mana_absorb_like_cpp(&[shield(1, 30, 1.0)], 10, 100, 0.0);
    assert_eq!((full.absorbed, full.damage, full.mana_spent), (10, 0, 10));
    assert_eq!(full.consumed[0].remaining, 20);
    assert!(!full.consumed[0].removed);

    let limited = represented_melee_mana_absorb_like_cpp(&[shield(1, 30, 1.0)], 10, 3, 0.0);
    assert_eq!(
        (limited.absorbed, limited.damage, limited.mana_spent),
        (3, 7, 3)
    );
    assert_eq!(limited.consumed[0].remaining, 27);

    let doubled = represented_melee_mana_absorb_like_cpp(&[shield(1, 30, 2.0)], 10, 100, 0.0);
    assert_eq!(
        (doubled.absorbed, doubled.damage, doubled.mana_spent),
        (10, 0, 20)
    );

    let capped = represented_melee_mana_absorb_like_cpp(&[shield(1, 4, 1.0)], 10, 100, 0.0);
    assert_eq!(
        (capped.absorbed, capped.damage, capped.mana_spent),
        (4, 6, 4)
    );
    assert_eq!(capped.consumed[0].remaining, 0);
    assert!(capped.consumed[0].removed);

    let negative = represented_melee_mana_absorb_like_cpp(&[shield(1, -1, 1.0)], 10, 100, 0.0);
    assert_eq!(
        (negative.absorbed, negative.damage, negative.mana_spent),
        (0, 10, 0)
    );
    assert_eq!(negative.consumed[0].remaining, -1);
    assert!(!negative.consumed[0].removed);

    let dry = represented_melee_mana_absorb_like_cpp(&[shield(1, 30, 1.0)], 10, 0, 0.0);
    assert_eq!((dry.absorbed, dry.damage, dry.mana_spent), (0, 10, 0));
    assert_eq!(dry.consumed[0].remaining, 30);
    assert!(!dry.consumed[0].removed);
}

#[test]
fn represented_heal_absorb_matches_calc_heal_absorb_like_cpp() {
    let shield = |slot: u8, amount: i32| HealShield {
        slot,
        effect_index: 0,
        amount,
    };

    let none = represented_heal_absorb_like_cpp(&[], 20);
    assert_eq!((none.absorbed, none.heal), (0, 20));
    assert!(none.consumed.is_empty());

    let zero = represented_heal_absorb_like_cpp(&[shield(0, 30)], 0);
    assert_eq!((zero.absorbed, zero.heal), (0, 0));

    let partial = represented_heal_absorb_like_cpp(&[shield(2, 30)], 20);
    assert_eq!((partial.absorbed, partial.heal), (20, 0));
    assert_eq!(partial.consumed[0].consumed, 20);
    assert_eq!(partial.consumed[0].remaining, 10);
    assert!(!partial.consumed[0].removed);

    let exact = represented_heal_absorb_like_cpp(&[shield(3, 20)], 20);
    assert_eq!((exact.absorbed, exact.heal), (20, 0));
    assert_eq!(exact.consumed[0].remaining, 0);
    assert!(exact.consumed[0].removed);

    let spill = represented_heal_absorb_like_cpp(&[shield(4, 7)], 20);
    assert_eq!((spill.absorbed, spill.heal), (7, 13));
    assert!(spill.consumed[0].removed);

    let infinite = represented_heal_absorb_like_cpp(&[shield(5, -1)], 20);
    assert_eq!((infinite.absorbed, infinite.heal), (0, 20));
    assert_eq!(infinite.consumed[0].remaining, -1);
    assert!(!infinite.consumed[0].removed);

    let ordered = represented_heal_absorb_like_cpp(&[shield(6, 8), shield(7, 8)], 20);
    assert_eq!((ordered.absorbed, ordered.heal), (16, 4));
    assert_eq!(ordered.consumed.len(), 2);
    assert_eq!(ordered.consumed[0].slot, 6);
    assert_eq!(ordered.consumed[1].slot, 7);
}

#[test]
fn represented_melee_ignore_absorb_matches_calc_absorb_resist_like_cpp() {
    let effect = |misc_value: i32, amount: i32| AppliedAuraEffectLikeCpp {
        slot: 0,
        spell_id: 91_300,
        caster_guid: ObjectGuid::create_null(),
        aura_type: wow_data::spell::aura_types::SPELL_AURA_MOD_TARGET_ABSORB_SCHOOL,
        misc_value,
        misc_value_b: 0,
        amount,
    };

    assert_eq!(represented_melee_ignore_absorb_like_cpp(&[], 0x01), 0.0);
    assert_eq!(
        represented_melee_ignore_absorb_like_cpp(&[effect(0x04, 50)], 0x01),
        0.0,
        "a different school's modifier does not match"
    );
    assert_eq!(
        represented_melee_ignore_absorb_like_cpp(&[effect(0x01, 50)], 0x01),
        50.0
    );
    assert_eq!(
        represented_melee_ignore_absorb_like_cpp(&[effect(0x01, 25), effect(0x01, 40)], 0x01),
        40.0
    );
    assert_eq!(
        represented_melee_ignore_absorb_like_cpp(&[effect(0x01, -10)], 0x01),
        0.0,
        "the maximum starts at zero"
    );
    assert_eq!(
        represented_melee_ignore_absorb_like_cpp(&[effect(0x01, 150)], 0x01),
        100.0
    );

    assert_eq!(
        represented_melee_ignored_absorb_amount_like_cpp(100, 50.0),
        50
    );
    assert_eq!(represented_melee_ignored_absorb_amount_like_cpp(7, 50.0), 3);
    assert_eq!(
        represented_melee_ignored_absorb_amount_like_cpp(100, 0.0),
        0
    );

    let shield = |amount: i32, cannot_be_ignored: bool| Shield {
        slot: 1,
        effect_index: 0,
        spell_id: 91_200,
        category_id: 0,
        amount,
        cannot_be_ignored,
    };
    let ignored = represented_melee_absorb_like_cpp(&[shield(100, false)], 100, 50.0);
    assert_eq!((ignored.absorbed, ignored.damage), (50, 50));
    let protected = represented_melee_absorb_like_cpp(&[shield(100, true)], 100, 50.0);
    assert_eq!((protected.absorbed, protected.damage), (100, 0));

    let mana_shield = |amount: i32, cannot_be_ignored: bool| ManaShield {
        slot: 1,
        effect_index: 0,
        spell_id: 91_520,
        amount,
        mana_multiplier: 1.0,
        cannot_be_ignored,
    };
    let mana_ignored =
        represented_melee_mana_absorb_like_cpp(&[mana_shield(100, false)], 100, 1_000, 50.0);
    assert_eq!(
        (
            mana_ignored.absorbed,
            mana_ignored.damage,
            mana_ignored.mana_spent
        ),
        (50, 50, 50)
    );
    let mana_protected =
        represented_melee_mana_absorb_like_cpp(&[mana_shield(100, true)], 100, 1_000, 50.0);
    assert_eq!(
        (
            mana_protected.absorbed,
            mana_protected.damage,
            mana_protected.mana_spent
        ),
        (100, 0, 100)
    );
}

#[test]
fn represented_spell_positivity_covers_common_cpp_buffs_and_debuffs() {
    let mut periodic_heal = threat_spell_info_like_cpp(
        18_146,
        wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA,
        10,
    );
    periodic_heal.effects[0].effect_aura = wow_data::spell::aura_types::SPELL_AURA_PERIODIC_HEAL;
    periodic_heal.effects[0].implicit_target_1 = 21; // TARGET_UNIT_TARGET_ALLY
    assert!(wow_data::represented_spell_is_positive_like_cpp(
        &periodic_heal
    ));

    let mut absorb = periodic_heal.clone();
    absorb.effects[0].effect_aura = wow_data::spell::aura_types::SPELL_AURA_SCHOOL_ABSORB;
    assert!(wow_data::represented_spell_is_positive_like_cpp(&absorb));

    let mut stat_buff = periodic_heal.clone();
    stat_buff.effects[0].effect_aura = wow_data::spell::aura_types::SPELL_AURA_MOD_STAT;
    assert!(wow_data::represented_spell_is_positive_like_cpp(&stat_buff));
    stat_buff.effects[0].effect_base_points = -10;
    assert!(!wow_data::represented_spell_is_positive_like_cpp(
        &stat_buff
    ));

    let mut enemy_periodic_damage = periodic_heal;
    enemy_periodic_damage.effects[0].effect_aura =
        wow_data::spell::aura_types::SPELL_AURA_PERIODIC_DAMAGE;
    enemy_periodic_damage.effects[0].implicit_target_1 = 6; // TARGET_UNIT_TARGET_ENEMY
    assert!(!wow_data::represented_spell_is_positive_like_cpp(
        &enemy_periodic_damage
    ));
}
