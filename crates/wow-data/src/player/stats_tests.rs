// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for `wow_data::player::stats`.

use super::*;
use crate::BaseMpEntryLikeCpp;

fn base_mp_fixture() -> BaseMpGameTableLikeCpp {
    BaseMpGameTableLikeCpp::from_rows([
        BaseMpEntryLikeCpp::from_columns([
            0.0, 31.0, 0.0, 155.0, 31.0, 155.0, 31.0, 155.0, 0.0, 0.0, 155.0, 0.0,
        ]),
        BaseMpEntryLikeCpp::from_columns([
            0.0, 34.0, 0.0, 170.0, 34.0, 170.0, 34.0, 170.0, 0.0, 0.0, 170.0, 0.0,
        ]),
    ])
}

#[test]
fn combines_class_stats_race_modifiers_and_base_mp_like_cpp() {
    let store = PlayerStatsStore::from_cpp_sources(
        [(1, 5), (2, 5)],
        [(1, [3, -1, 2, 4, 0]), (2, [-2, 1, 0, -3, 5])],
        [(5, 1, [10, 11, 12, 13, 14])],
        &base_mp_fixture(),
        1,
    )
    .expect("valid C++ sources");

    assert_eq!(
        store.get(1, 5, 1),
        Some(&PlayerLevelStats {
            strength: 13,
            agility: 10,
            stamina: 14,
            intellect: 17,
            spirit: 14,
            base_mana: 155,
        })
    );
    assert_eq!(
        store.get(2, 5, 1).unwrap().primary_stats_like_cpp(),
        [8, 12, 12, 10, 19]
    );
}

#[test]
fn fills_missing_class_level_from_previous_level_like_cpp() {
    let store = PlayerStatsStore::from_cpp_sources(
        [(1, 11)],
        [(1, [0; 5])],
        [(11, 1, [1, 2, 3, 4, 5]), (11, 3, [10, 20, 30, 40, 50])],
        &base_mp_fixture(),
        3,
    )
    .expect("valid gapped C++ sources");

    assert_eq!(
        store.get(1, 11, 2).unwrap().primary_stats_like_cpp(),
        [1, 2, 3, 4, 5]
    );
    assert_eq!(
        store.get(1, 11, 3).unwrap().primary_stats_like_cpp(),
        [10, 20, 30, 40, 50]
    );
    assert_eq!(store.get(1, 11, 2).unwrap().base_mana, 34);
    assert_eq!(store.get(1, 11, 3).unwrap().base_mana, 0);
}

#[test]
fn rejects_class_without_level_one_like_cpp() {
    let error = PlayerStatsStore::from_cpp_sources(
        [(1, 5)],
        [(1, [0; 5])],
        [(5, 2, [10; 5])],
        &base_mp_fixture(),
        2,
    )
    .err()
    .expect("missing level 1 must fail");

    assert!(error.to_string().contains("level 1"));
}

#[test]
fn only_builds_and_validates_playercreateinfo_combinations_like_cpp() {
    let store = PlayerStatsStore::from_cpp_sources(
        [(1, 5)],
        [(2, [50; 5])],
        [
            (5, 1, [10, 11, 12, 13, 14]),
            // This unused class has no level-1 row. C++ never allocates
            // levelInfo for it without a matching playercreateinfo row.
            (8, 2, [20; 5]),
        ],
        &base_mp_fixture(),
        2,
    )
    .expect("unused race/class combinations must not affect integrity");

    assert_eq!(
        store.get(1, 5, 1).unwrap().primary_stats_like_cpp(),
        [10, 11, 12, 13, 14],
        "a race missing from player_racestats uses C++ zero modifiers"
    );
    assert!(store.get(2, 5, 1).is_none());
    assert!(store.get(1, 8, 2).is_none());
}

#[test]
fn stat_system_uses_create_health_zero_base_mp_and_chrclasses_ap_coefficients() {
    let projection = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 10,
            agility: 12,
            stamina: 30,
            intellect: 40,
            spirit: 20,
            base_mana: 155,
        },
        class: 5,
        level: 80,
        attack_power_per_strength: 0,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0, 0, 5, 3, 0],
        gear_health: 100,
        gear_mana: 50,
        gear_armor: 25,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 17,
        gear_ranged_attack_power: 4,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    });

    assert_eq!(projection.create_health, 0);
    assert_eq!(projection.max_health, 100 + 20 + 15 * 10);
    assert_eq!(projection.base_mana, 155);
    assert_eq!(projection.max_mana, 155 + 50 + 20 + 23 * 15);
    assert_eq!(projection.armor, 12 * 2 + 25);
    assert_eq!(projection.attack_power, -20);
    assert_eq!(projection.attack_power_mod_pos, 17);
    // C++ `Unit::GetTotalAttackPowerValue` clamps the base plus modifier at
    // zero before the multiplier, so -20 + 17 yields zero.
    assert_eq!(projection.total_attack_power, 0);
    assert_eq!(projection.attack_power_multiplier, 0.0);
    assert_eq!(projection.ranged_attack_power, -10);
    assert_eq!(projection.ranged_attack_power_mod_pos, 21);
    assert_eq!(projection.total_ranged_attack_power, 11);
    assert_eq!(projection.ranged_attack_power_multiplier, 0.0);
}

#[test]
fn stat_system_applies_cpp_attack_power_aura_producers_like_cpp() {
    // C++ `Player::UpdateAttackPowerAndDamage` (`StatSystem.cpp:333-403`)
    // and `Unit::GetTotalAttackPowerValue`: gear plus the
    // `MOD_ATTACK_POWER`/`MOD_RANGED_ATTACK_POWER` flats form the modifier,
    // the `..._PCT` auras form `TOTAL_PCT - 1.0`, and the total clamps the
    // base plus modifier at zero before multiplying.
    let input = PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 10,
            agility: 10,
            stamina: 10,
            intellect: 40,
            spirit: 30,
            base_mana: 0,
        },
        class: 1,
        level: 80,
        attack_power_per_strength: 2,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 50,
        gear_ranged_attack_power: 20,
        attack_power_flat_aura: 100,
        attack_power_total_pct: 1.5,
        ranged_attack_power_flat_aura: 40,
        ranged_attack_power_total_pct: 2.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    };
    let projection = calculate_player_stat_system_like_cpp(input);

    // Class 1 (warrior): 10 Strength * 2 + (80 * 3 - 20) = 240 base AP,
    // and (80 + 10) * 0 - 10 = -10 ranged.
    assert_eq!(projection.attack_power, 240);
    assert_eq!(projection.attack_power_mod_pos, 150);
    assert_eq!(projection.attack_power_multiplier, 0.5);
    assert_eq!(projection.total_attack_power, 585);
    assert_eq!(projection.ranged_attack_power, -10);
    assert_eq!(projection.ranged_attack_power_mod_pos, 110);
    assert_eq!(projection.ranged_attack_power_multiplier, 1.0);
    assert_eq!(projection.total_ranged_attack_power, 200);
}

#[test]
fn stat_system_applies_cpp_armor_aura_producers_order_like_cpp() {
    // C++ `Player::UpdateArmor` (`StatSystem.cpp:251-276`): item BASE_VALUE
    // scaled by BASE_PCT, plus agility, plus the aura flat TOTAL_VALUE and
    // `MOD_RESISTANCE_OF_STAT_PERCENT` terms, then TOTAL_PCT and
    // `MOD_BONUS_ARMOR_PCT`, truncated by `int32(value)`.
    let projection = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 10,
            agility: 12,
            stamina: 30,
            intellect: 40,
            spirit: 20,
            base_mana: 155,
        },
        class: 5,
        level: 80,
        attack_power_per_strength: 0,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 100,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.5,
        armor_flat_aura: 40,
        // 50% of the final Agility (12) is added before the multipliers.
        armor_of_stat_percent: [0, 50, 0, 0, 0],
        armor_total_pct: 1.25,
        armor_bonus_pct: 1.1,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    });

    // ((100 * 1.5) + 12 * 2 + 40 + 12 * 50 / 100) * 1.25 * 1.1 = 302.5
    assert_eq!(projection.armor, 302);
}

#[test]
fn stat_system_applies_cpp_avoidance_aura_percentages_like_cpp() {
    // C++ `Player::UpdateBlockPercentage`/`UpdateParryPercentage`/
    // `UpdateDodgePercentage` (`StatSystem.cpp:483-499`, `659-679`,
    // `700-717`): the aura `GetTotalAuraModifier` terms are flat
    // percentages added to the non-diminishing side.
    let warrior = PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 10,
            agility: 12,
            stamina: 30,
            intellect: 40,
            spirit: 20,
            base_mana: 0,
        },
        class: 1,
        level: 80,
        attack_power_per_strength: 2,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 10.0,
        spell_parry_pct: 3.0,
        spell_block_pct: 7.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses: [0.0; 32],
        can_parry: true,
        can_block: true,
    };
    let projection = calculate_player_stat_system_like_cpp(warrior);

    // With no rating bonus the diminishing term is zero, so the result is
    // exactly the non-diminishing side.
    assert_eq!(projection.dodge_pct, 10.0);
    assert_eq!(projection.parry_pct, 8.0);
    assert_eq!(projection.block_pct, 12.0);

    // A class whose parry cap is zero keeps parry at zero even with the
    // aura and `can_parry` set, matching `UpdateParryPercentage`.
    let priest = PlayerStatSystemInputLikeCpp {
        class: 5,
        can_block: false,
        ..warrior
    };
    let projection = calculate_player_stat_system_like_cpp(priest);
    assert_eq!(projection.parry_pct, 0.0);
}

#[test]
fn stat_system_applies_cpp_crit_aura_percentages_like_cpp() {
    // C++ `Player::UpdateAllCritPercentages`/`UpdateCritPercentage`
    // (`StatSystem.cpp:502-538`) and `UpdateSpellCritChance` (`718-731`):
    // every group starts at 5% and adds its own aura flat sum.
    let input = PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 10,
            agility: 12,
            stamina: 30,
            intellect: 40,
            spirit: 20,
            base_mana: 0,
        },
        class: 1,
        level: 80,
        attack_power_per_strength: 2,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 2.0,
        crit_offhand_aura_pct: 3.0,
        crit_ranged_aura_pct: 4.0,
        spell_crit_aura_pct: 5.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    };
    let projection = calculate_player_stat_system_like_cpp(input);

    assert_eq!(projection.crit_pct, 7.0);
    assert_eq!(projection.offhand_crit_pct, 8.0);
    assert_eq!(projection.ranged_crit_pct, 9.0);
    assert_eq!(projection.spell_crit_pct, [10.0; 7]);
}

#[test]
fn stat_system_uses_cpp_rating_and_diminishing_return_branches() {
    let mut rating_bonuses = [0.0; 32];
    rating_bonuses[2] = 10.0;
    rating_bonuses[3] = 10.0;
    rating_bonuses[4] = 2.0;
    rating_bonuses[8] = 3.0;
    rating_bonuses[9] = 4.0;
    rating_bonuses[10] = 5.0;

    let projection = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats::default(),
        class: 1,
        level: 80,
        attack_power_per_strength: 2,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses,
        can_parry: true,
        can_block: true,
    });

    let expected_dodge = 65.631440 * 10.0 / (10.0 + 65.631440 * 0.9560);
    let expected_parry = expected_dodge + 5.0;
    assert!((projection.dodge_pct - expected_dodge).abs() < 0.00001);
    assert!((projection.parry_pct - expected_parry).abs() < 0.00001);
    assert_eq!(projection.block_pct, 7.0);
    assert_eq!(projection.crit_pct, 8.0);
    assert_eq!(projection.ranged_crit_pct, 9.0);
    assert_eq!(projection.spell_crit_pct, [10.0; 7]);
    assert_eq!(projection.dodge_from_attr, 0.0);
    assert_eq!(projection.parry_from_attr, 0.0);
}

#[test]
fn stat_system_applies_total_stat_percentage_before_dependent_stats_like_cpp() {
    let projection = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 173,
            agility: 90,
            stamina: 160,
            intellect: 98,
            spirit: 108,
            base_mana: 4_880,
        },
        class: 2,
        level: 80,
        attack_power_per_strength: 2,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.03; 5],
        stat_buff_total_multipliers: [1.03; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    });

    assert_eq!(projection.stats, [178, 92, 164, 100, 111]);
    assert_eq!(projection.max_health, 1_460);
    assert_eq!(projection.max_mana, 6_100);
    assert_eq!(projection.armor, 184);
    assert_eq!(projection.attack_power, 576);
}

#[test]
fn stat_system_scales_base_stats_and_positive_negative_buffs_like_cpp() {
    let input = PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 10,
            agility: 200,
            stamina: 10,
            intellect: 10,
            spirit: 3,
            base_mana: 0,
        },
        class: 1,
        level: 1,
        attack_power_per_strength: 2,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [0.5, 0.5, 1.0, 1.0, 0.5],
        stat_total_multipliers: [1.03, 1.03, 1.03, 1.03, 1.5],
        stat_buff_total_multipliers: [1.03; 5],
        gear_stats: [100, -100, 90, 0, 0],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    };
    let projection = calculate_player_stat_system_like_cpp(input);

    assert_eq!(projection.stats[..3], [56, 51, 103]);
    assert_eq!(
        projection.stats[4], 2,
        "BASE_PCT and TOTAL_PCT stay in f32 until the final truncation"
    );
    assert_eq!(projection.stat_pos_buff[..3], [51, 0, 92]);
    assert_eq!(projection.stat_neg_buff[..2], [0, -51]);

    let restored = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        stat_base_multipliers: [1.0; 5],
        ..input
    });
    assert_eq!(restored.stats[..3], [113, 103, 103]);
    assert_eq!(restored.stats[4], 4);
    assert_eq!(restored.stat_pos_buff[..3], [103, 0, 92]);
    assert_eq!(restored.stat_neg_buff[..2], [0, -103]);
}

#[test]
fn stat_system_overrides_attack_power_by_spell_power_like_cpp() {
    let input = PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 10,
            agility: 10,
            stamina: 10,
            intellect: 10,
            spirit: 10,
            base_mana: 0,
        },
        class: 1,
        level: 80,
        attack_power_per_strength: 0,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(),
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    };
    let baseline = calculate_player_stat_system_like_cpp(input);
    assert_eq!(baseline.attack_power, 220);
    assert_eq!(baseline.ranged_attack_power, -10);

    // C++ `CalculatePct(1234.0f, 12.5f)` = 154.25, truncated by the
    // `int32(base_attPower)` store; both attack mods share the base.
    let overridden = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        attack_power_override_by_spell_power_pct: Some(12.5),
        spell_bonus: PlayerSpellBonusInputLikeCpp {
            base_spell_power: 1_234,
            ..Default::default()
        },
        ..input
    });
    assert_eq!(overridden.attack_power, 154);
    assert_eq!(overridden.ranged_attack_power, 154);

    // `HasAuraType` presence alone overrides: an active effect whose summed
    // percent is zero yields `CalculatePct(spellPower, 0.0) == 0`.
    let zeroed = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        attack_power_override_by_spell_power_pct: Some(0.0),
        spell_bonus: PlayerSpellBonusInputLikeCpp {
            base_spell_power: 1_234,
            ..Default::default()
        },
        ..input
    });
    assert_eq!(zeroed.attack_power, 0);
    assert_eq!(zeroed.ranged_attack_power, 0);
}

#[test]
fn weapon_damage_ranges_apply_flat_before_the_total_pct_like_cpp() {
    let input = PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats::default(),
        class: 1,
        // Level 1 keeps the class-specific attack-power term negative, so
        // `GetTotalAttackPowerValue` clamps to zero and the range isolates
        // the flat/percentage arithmetic.
        level: 1,
        attack_power_per_strength: 0,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp {
            weapon_damage_pct: [1.5, 0.75, 1.0],
            weapon_damage_flat: [20.0, 40.0, 0.0],
            ..Default::default()
        },
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    };
    let projection = calculate_player_stat_system_like_cpp(input);
    // `CalculateMinMaxDamage`: `((weapon 10 + ap 0) * 1.0 + flat) * pct`.
    let ranges =
        effective_weapon_damage_ranges_like_cpp(projection, [[10.0, 20.0]; 3], [2_000; 3], None);
    assert_eq!(ranges[0], [45.0, 60.0]);
    assert_eq!(ranges[1], [37.5, 45.0]);
    assert_eq!(ranges[2], [10.0, 20.0]);

    // C++ `Player::CalculateMinMaxDamage` (`StatSystem.cpp:461-467`) rescales
    // the base weapon damage by `CombatRoundTime / 1000 / GetAPMultiplier`
    // while a feral form is active. With a 2 s delay the multiplier is 2.0,
    // so a 1000 ms round time halves the weapon part before the
    // attack-power term is added back.
    let feral = effective_weapon_damage_ranges_like_cpp(
        projection,
        [[20.0, 40.0]; 3],
        [2_000; 3],
        Some(1_000.0),
    );
    assert_eq!(feral[0], [45.0, 60.0]);
    // A zero round time is the unshaped branch.
    let unchanged = effective_weapon_damage_ranges_like_cpp(
        projection,
        [[20.0, 40.0]; 3],
        [2_000; 3],
        Some(0.0),
    );
    assert_eq!(unchanged[0], [60.0, 90.0]);

    let fractional_projection = PlayerStatSystemProjectionLikeCpp {
        weapon_damage_pct: [0.25, 0.5, 0.25],
        weapon_damage_flat: [0.0; 3],
        ..projection
    };
    let unarmed = effective_weapon_damage_ranges_like_cpp(
        fractional_projection,
        [[0.0, 0.0]; 3],
        [0; 3],
        None,
    );
    assert_eq!(unarmed, [[0.25, 0.5], [0.0, 0.0], [0.25, 0.5]]);

    let fractional_items = effective_weapon_damage_ranges_like_cpp(
        fractional_projection,
        [[0.25, 0.5]; 3],
        [2_000; 3],
        None,
    );
    assert_eq!(
        fractional_items,
        [[0.0625, 0.125], [0.125, 0.25], [0.0625, 0.125]]
    );

    let offhand_modifiers = PlayerStatSystemProjectionLikeCpp {
        total_attack_power: 14,
        weapon_damage_flat: [0.0, 4.0, 0.0],
        ..fractional_projection
    };
    let missing_offhand_keeps_ap_and_flat =
        effective_weapon_damage_ranges_like_cpp(offhand_modifiers, [[0.0, 0.0]; 3], [0; 3], None);
    assert_eq!(missing_offhand_keeps_ap_and_flat[1], [3.0, 3.0]);
}

#[test]
fn stat_system_publishes_spell_damage_and_healing_bonuses_like_cpp() {
    let input = PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 10,
            agility: 10,
            stamina: 10,
            intellect: 40,
            spirit: 30,
            base_mana: 1_000,
        },
        class: 5,
        level: 80,
        attack_power_per_strength: 0,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        mana_base_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 0.0,
        crit_mainhand_aura_pct: 0.0,
        crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0,
        spell_crit_aura_pct: 0.0,
        gear_attack_power: 0,
        gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0,
        attack_power_total_pct: 1.0,
        ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0,
        attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp {
            base_spell_power: 100,
            // School 1 (holy) has a +30 aura; school 2 (fire) has a +20
            // aura and a -50 aura, so the C++ net sum is -30 while the
            // negative field is -50.
            damage_done_flat: [0, 30, -30, 0, 0, 0, 0],
            damage_done_neg: [0, 0, -50, 0, 0, 0, 0],
            damage_of_stat_percent: [[0; 5]; 7],
            healing_done_flat: 40,
            healing_of_stat_percent: [0; 5],
            override_spell_power_by_ap_pct: 0.0,
            // School 1 has (1 + 0.5) * (1 + 1.0) = 3.0, school 2 1.25.
            damage_done_percent: [1.0, 3.0, 1.25, 1.0, 1.0, 1.0, 1.0],
            // `UpdateHealingDonePercentMod` starts from 1.0.
            healing_done_percent: 2.0,
            // Mainhand/ranged 1.0 and offhand 0.5 with a +50% physical aura.
            weapon_damage_pct: [1.5, 0.75, 1.5],
            weapon_damage_flat: [20.0, 20.0, 0.0],
            versatility_bonus_aura: 200,
            // `ModTargetResistance = aura - item penetration`.
            target_resistance_aura: 20,
            item_spell_penetration: 15,
            target_physical_resistance_aura: 30,
        },
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    };
    let projection = calculate_player_stat_system_like_cpp(input);
    assert_eq!(projection.mod_damage_done_pos[0], 0);
    // Holy: 100 base + 30 aura.
    assert_eq!(projection.mod_damage_done_pos[1], 130);
    // Fire: (100 - 30) - (-50) leaves the +20 aura.
    assert_eq!(projection.mod_damage_done_pos[2], 120);
    assert_eq!(projection.mod_damage_done_neg[2], -50);
    // Healing: 100 base + 40 aura + max(0, intellect 40).
    assert_eq!(projection.mod_healing_done_pos, 180);
    assert_eq!(
        projection.mod_damage_done_percent,
        [1.0, 3.0, 1.25, 1.0, 1.0, 1.0, 1.0]
    );
    assert_eq!(projection.mod_healing_done_percent, 2.0);
    assert_eq!(projection.mod_target_resistance, 5);
    assert_eq!(projection.mod_target_physical_resistance, 30);
    assert_eq!(projection.override_spell_power_by_ap_percent, 0.0);
    assert_eq!(projection.override_ap_by_spell_power_percent, 0.0);
    assert_eq!(projection.versatility_bonus, 200.0);
    assert_eq!(projection.weapon_damage_pct, [1.5, 0.75, 1.5]);
    assert_eq!(projection.weapon_damage_flat, [20.0, 20.0, 0.0]);

    // `SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT` replaces both bonuses with
    // `int32(CalculatePct(GetTotalAttackPowerValue(BASE_ATTACK), pct) + 0.5)`:
    // melee AP is `max(0, -20 + 500) = 480`, so 50% rounds to 240.
    // `SetUpdateFieldStatValue` clamps a negative aura sum at zero.
    let negative_versatility =
        calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
            spell_bonus: PlayerSpellBonusInputLikeCpp {
                versatility_bonus_aura: -50,
                ..input.spell_bonus
            },
            ..input
        });
    assert_eq!(negative_versatility.versatility_bonus, 0.0);

    let overridden = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        attack_power_flat_aura: 500,
        spell_bonus: PlayerSpellBonusInputLikeCpp {
            override_spell_power_by_ap_pct: 50.0,
            ..input.spell_bonus
        },
        ..input
    });
    assert_eq!(overridden.mod_damage_done_pos[1], 240);
    assert_eq!(overridden.mod_damage_done_pos[2], 290);
    assert_eq!(overridden.mod_healing_done_pos, 240);
    assert_eq!(overridden.override_spell_power_by_ap_percent, 50.0);
}

#[test]
fn stats_limits_cap_percentages_only_when_enabled_like_cpp() {
    let disabled = StatsLimitsLikeCpp::default();
    assert!(!disabled.enabled);
    assert_eq!(disabled.dodge, 95.0);
    assert_eq!(disabled.parry, 95.0);
    assert_eq!(disabled.block, 95.0);
    assert_eq!(disabled.crit, 95.0);
    assert_eq!(disabled.clamp_dodge_like_cpp(120.0), 120.0);
    assert_eq!(disabled.clamp_crit_like_cpp(120.0), 120.0);

    let enabled = StatsLimitsLikeCpp {
        enabled: true,
        dodge: 40.0,
        parry: 50.0,
        block: 60.0,
        crit: 70.0,
    };
    assert_eq!(enabled.clamp_dodge_like_cpp(120.0), 40.0);
    assert_eq!(enabled.clamp_parry_like_cpp(120.0), 50.0);
    assert_eq!(enabled.clamp_block_like_cpp(120.0), 60.0);
    assert_eq!(enabled.clamp_crit_like_cpp(120.0), 70.0);
    // C++ is `value > limit`, so the boundary and negatives are untouched.
    assert_eq!(enabled.clamp_dodge_like_cpp(40.0), 40.0);
    assert_eq!(enabled.clamp_block_like_cpp(-5.0), -5.0);
}

#[test]
fn base_health_and_mana_pct_scale_base_value_only() {
    let base = PlayerLevelStats { strength: 10, agility: 12, stamina: 30, intellect: 40, spirit: 20, base_mana: 155 };
    let mk = |hb, mb| calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        base, class: 5, level: 80, attack_power_per_strength: 0, attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0, stat_base_multipliers: [1.0; 5], stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5], gear_stats: [0, 0, 5, 3, 0], gear_health: 100, gear_mana: 50,
        health_base_pct: hb, mana_base_pct: mb, gear_armor: 0, armor_base_pct: 1.0, armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5], armor_total_pct: 1.0, armor_bonus_pct: 1.0, spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0, spell_block_pct: 0.0, crit_mainhand_aura_pct: 0.0, crit_offhand_aura_pct: 0.0,
        crit_ranged_aura_pct: 0.0, spell_crit_aura_pct: 0.0, gear_attack_power: 0, gear_ranged_attack_power: 0,
        attack_power_flat_aura: 0, attack_power_total_pct: 1.0, ranged_attack_power_flat_aura: 0,
        ranged_attack_power_total_pct: 1.0, attack_power_override_by_spell_power_pct: None,
        spell_bonus: PlayerSpellBonusInputLikeCpp::default(), rating_bonuses: [0.0; 32], can_parry: false, can_block: false,
    });
    // Health: 100 * 1.5 + stamina(170) = 320; Mana: (155 + 50) * 1.1 + int(365) = 590.5 -> round 591; base_mana unchanged.
    let p = mk(1.5, 1.1);
    assert_eq!((p.create_health, p.max_health, p.base_mana, p.max_mana), (0, 320, 155, 591));
    // Negative multipliers clamp base term to 0 without removing stamina/intellect bonuses.
    let z = mk(-2.0, -0.5);
    assert_eq!((z.max_health, z.max_mana), (170, 365));
}
