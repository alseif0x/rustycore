// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests for `wow_data::player::stats`.

use super::*;
use crate::{BaseMpEntryLikeCpp, BaseMpGameTableLikeCpp, PlayerStatsStore};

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
        stat_bonus_pct: [100.0; 5],
        stat_aura_pos: [0; 5],
        stat_aura_neg: [0; 5],
        gear_stats: [0, 0, 5, 3, 0],
        gear_health: 100,
        gear_mana: 50,
        gear_armor: 25,
        health_base_pct: 1.0,
        health_flat_aura: 0,
        health_total_pct: 1.0,
        mana_base_pct: 1.0,
        mana_flat_aura: 0,
        mana_total_pct: 1.0,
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

    assert_eq!(projection.create_health, 6_960);
    assert_eq!(projection.max_health, 6_960 + 100 + 20 + 15 * 10);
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
        stat_bonus_pct: [100.0; 5],
        stat_aura_pos: [0; 5],
        stat_aura_neg: [0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        health_flat_aura: 0,
        health_total_pct: 1.0,
        mana_base_pct: 1.0,
        mana_flat_aura: 0,
        mana_total_pct: 1.0,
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
        stat_bonus_pct: [100.0; 5],
        stat_aura_pos: [0; 5],
        stat_aura_neg: [0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 100,
        health_base_pct: 1.0,
        health_flat_aura: 0,
        health_total_pct: 1.0,
        mana_base_pct: 1.0,
        mana_flat_aura: 0,
        mana_total_pct: 1.0,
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
        stat_bonus_pct: [100.0; 5],
        stat_aura_pos: [0; 5],
        stat_aura_neg: [0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        health_flat_aura: 0,
        health_total_pct: 1.0,
        mana_base_pct: 1.0,
        mana_flat_aura: 0,
        mana_total_pct: 1.0,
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

    // With no rating bonus or bonus agility the diminishing term is zero, so
    // dodge equals `GetDodgeFromAgility` non-diminishing + `spell_dodge_pct`.
    let (_, agi_nondim) = wotlk_dodge_from_agility_like_cpp(1, 80, 12.0, 12);
    assert!((projection.dodge_pct - (agi_nondim + 10.0)).abs() < 1e-4);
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
        stat_bonus_pct: [100.0; 5],
        stat_aura_pos: [0; 5],
        stat_aura_neg: [0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        health_flat_aura: 0,
        health_total_pct: 1.0,
        mana_base_pct: 1.0,
        mana_flat_aura: 0,
        mana_total_pct: 1.0,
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

    let expected_melee_base = wotlk_melee_crit_from_agility_like_cpp(1, 80, 12);
    assert!((projection.crit_pct - (expected_melee_base + 2.0)).abs() < 1e-4);
    assert!((projection.offhand_crit_pct - (expected_melee_base + 3.0)).abs() < 1e-4);
    assert!((projection.ranged_crit_pct - (expected_melee_base + 4.0)).abs() < 1e-4);
    // Warrior (class 1) gets 0% spell crit from Intellect; school 0 stays 0.0,
    // magic schools 1..7 get the 5.0% aura.
    assert_eq!(
        projection.spell_crit_pct,
        [0.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0]
    );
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
        stat_bonus_pct: [100.0; 5],
        stat_aura_pos: [0; 5],
        stat_aura_neg: [0; 5],
        gear_stats: [0; 5],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        health_flat_aura: 0,
        health_total_pct: 1.0,
        mana_base_pct: 1.0,
        mana_flat_aura: 0,
        mana_total_pct: 1.0,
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

    let expected_dodge = 88.129021 * 10.0 / (10.0 + 88.129021 * 0.9560) + 3.6640;
    let expected_parry = 47.003525 * 10.0 / (10.0 + 47.003525 * 0.9560) + 5.0;
    assert!((projection.dodge_pct - expected_dodge).abs() < 0.0001);
    assert!((projection.parry_pct - expected_parry).abs() < 0.0001);
    assert_eq!(projection.block_pct, 7.0);
    assert!((projection.crit_pct - (3.1891 + 3.0)).abs() < 0.0001);
    assert!((projection.ranged_crit_pct - (3.1891 + 4.0)).abs() < 0.0001);
    assert_eq!(
        projection.spell_crit_pct,
        [0.0, 5.0, 5.0, 5.0, 5.0, 5.0, 5.0]
    );
    assert!((projection.dodge_from_attr - 3.6640).abs() < 0.0001);
    assert_eq!(projection.parry_from_attr, 0.0);
}

#[test]
fn wotlk_derived_stats_base_hp_crit_dodge_defense_and_block_match_cpp() {
    // 1. Level 80 base HP restored for Warrior (8121), Rogue (7604), Mage (6963).
    assert_eq!(wotlk_base_health_like_cpp(1, 80), 8_121);
    assert_eq!(wotlk_base_health_like_cpp(4, 80), 7_604);
    assert_eq!(wotlk_base_health_like_cpp(8, 80), 6_963);

    // 2. Level 80 Rogue melee crit from Agility (-0.2950% + 500 * 0.0120% = 5.705%).
    let rogue_crit = wotlk_melee_crit_from_agility_like_cpp(4, 80, 500);
    assert!((rogue_crit - 5.705).abs() < 1e-3, "got {rogue_crit}");

    // 3. Level 80 Mage spell crit from Intellect (0.9075% + 1000 * 0.0060% = 6.9075%).
    let mage_crit = wotlk_spell_crit_from_intellect_like_cpp(8, 80, 1_000);
    assert!((mage_crit - 6.9075).abs() < 1e-3, "got {mage_crit}");

    // 4. Level 80 Warrior with Defense rating (140 defense skill -> +5.6% block/dodge/parry)
    //    and +100 bonus Agility contributes to diminishing dodge and block_pct.
    let mut rating_bonuses = [0.0; 32];
    rating_bonuses[1] = 140.0; // CR_DEFENSE_SKILL = 140 defense skill (+5.6% each)
    rating_bonuses[4] = 4.0; // CR_BLOCK = +4.0%
    let warrior = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        base: PlayerLevelStats {
            strength: 174,
            agility: 113,
            stamina: 159,
            intellect: 36,
            spirit: 59,
            base_mana: 0,
        },
        class: 1,
        level: 80,
        attack_power_per_strength: 2,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 1,
        stat_base_multipliers: [1.0; 5],
        stat_total_multipliers: [1.0; 5],
        stat_buff_total_multipliers: [1.0; 5],
        stat_bonus_pct: [100.0; 5],
        stat_aura_pos: [0; 5],
        stat_aura_neg: [0; 5],
        gear_stats: [0, 100, 0, 0, 0],
        gear_health: 0,
        gear_mana: 0,
        gear_armor: 0,
        health_base_pct: 1.0,
        health_flat_aura: 0,
        health_total_pct: 1.0,
        mana_base_pct: 1.0,
        mana_flat_aura: 0,
        mana_total_pct: 1.0,
        armor_base_pct: 1.0,
        armor_flat_aura: 0,
        armor_of_stat_percent: [0; 5],
        armor_total_pct: 1.0,
        armor_bonus_pct: 1.0,
        spell_dodge_pct: 0.0,
        spell_parry_pct: 0.0,
        spell_block_pct: 5.0,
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
    // Base HP 8121 + Stamina(159 -> 20 + 1390 = 1410) = 9531.
    assert_eq!(warrior.create_health, 8_121);
    assert_eq!(warrior.max_health, 9_531);
    // Block = 5.0 base + 5.6 defense + 5.0 aura + 4.0 rating = 19.6%.
    assert!(
        (warrior.block_pct - 19.6).abs() < 1e-4,
        "got {}",
        warrior.block_pct
    );
    // Dodge includes both base agility (non-dim), bonus agility (dim), and defense (dim).
    assert!(warrior.dodge_pct > 10.0 && warrior.dodge_from_attr > 5.0);
    // Parry includes base 5.0 + DR(5.6 defense).
    assert!(warrior.parry_pct > 9.5 && warrior.parry_pct < 11.0);
}
