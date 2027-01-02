// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Additional unit tests for `wow_data::player::stats` (split from `stats_tests.rs`).

use super::*;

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
        rating_bonuses: [0.0; 32],
        can_parry: false,
        can_block: false,
    });

    assert_eq!(projection.stats, [178, 92, 164, 100, 111]);
    // Paladin L80 BaseHP (6934) + stamina bonus (20 + 144 * 10 = 1460) = 8394.
    assert_eq!(projection.max_health, 8_394);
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
        stat_bonus_pct: [100.0; 5],
        stat_aura_pos: [0; 5],
        stat_aura_neg: [0; 5],
        gear_stats: [100, -100, 90, 0, 0],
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
    let base = PlayerLevelStats {
        strength: 10,
        agility: 12,
        stamina: 30,
        intellect: 40,
        spirit: 20,
        base_mana: 155,
    };
    let mk = |hb, mb| {
        calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
            base,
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
            health_base_pct: hb,
            health_flat_aura: 0,
            health_total_pct: 1.0,
            mana_base_pct: mb,
            mana_flat_aura: 0,
            mana_total_pct: 1.0,
            gear_armor: 0,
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
        })
    };
    // Health: (Priest L80 BaseHP 6960 + 100) * 1.5 + stamina(170) = 10760;
    // Mana: (155 + 50) * 1.1 + int(365) = 590.5 -> round 591; base_mana unchanged.
    let p = mk(1.5, 1.1);
    assert_eq!(
        (p.create_health, p.max_health, p.base_mana, p.max_mana),
        (6_960, 10_760, 155, 591)
    );
    // Negative multipliers clamp base term to 0 without removing stamina/intellect bonuses.
    let z = mk(-2.0, -0.5);
    assert_eq!((z.max_health, z.max_mana), (170, 365));
}

#[test]
fn health_total_pct_scales_base_plus_stamina_after_base_pct() {
    let base = PlayerLevelStats {
        strength: 10,
        agility: 12,
        stamina: 30,
        intellect: 40,
        spirit: 20,
        base_mana: 155,
    };
    let mk = |hb, ht| {
        calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
            base,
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
            gear_stats: [0, 0, 5, 0, 0],
            gear_health: 100,
            gear_mana: 0,
            health_base_pct: hb,
            health_flat_aura: 0,
            health_total_pct: ht,
            mana_base_pct: 1.0,
            mana_flat_aura: 0,
            mana_total_pct: 1.0,
            gear_armor: 0,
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
        })
    };
    // Priest L80 BaseHP 6960 + gear 100 = 7060; stamina 35 -> bonus 170;
    // (7060 * 1.5 + 170) * (1.1 * 1.2) = 10760 * 1.32 = 14203.2 -> trunc 14203.
    assert_eq!(mk(1.5, 1.1_f32 * 1.2_f32).max_health, 14_203);
    // Negative total multiplier clamps to 0.
    assert_eq!(mk(1.5, -0.5).max_health, 0);
}

#[test]
fn health_flat_aura_adds_total_value_before_total_pct() {
    let base = PlayerLevelStats {
        strength: 10,
        agility: 12,
        stamina: 30,
        intellect: 40,
        spirit: 20,
        base_mana: 155,
    };
    let mk = |hb, flat, ht| {
        calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
            base,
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
            gear_stats: [0, 0, 5, 0, 0],
            gear_health: 100,
            gear_mana: 0,
            health_base_pct: hb,
            health_flat_aura: flat,
            health_total_pct: ht,
            mana_base_pct: 1.0,
            mana_flat_aura: 0,
            mana_total_pct: 1.0,
            gear_armor: 0,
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
        })
    };
    // Priest L80 BaseHP 6960 + gear 100 = 7060; stamina 35 -> bonus 170;
    // flat 80 is NOT scaled by health_base_pct (1.5), IS scaled by health_total_pct (1.25):
    // (7060 * 1.5 + 80 + 170) * 1.25 = 10840 * 1.25 = 13550.
    assert_eq!(mk(1.5, 80, 1.25).max_health, 13_550);
    // Negative flat aura reduces after base_pct and clamps at 0.
    assert_eq!(mk(1.5, -100, 1.0).max_health, 10_660);
    assert_eq!(mk(1.0, -8_000, 1.0).max_health, 0);
}

#[test]
fn mana_flat_and_total_pct_auras_apply_in_cpp_order() {
    let base = PlayerLevelStats {
        strength: 10,
        agility: 12,
        stamina: 30,
        intellect: 40,
        spirit: 20,
        base_mana: 155,
    };
    let mk = |mb, flat, mt| {
        calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
            base,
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
            gear_stats: [0, 0, 0, 3, 0],
            gear_health: 0,
            gear_mana: 45,
            health_base_pct: 1.0,
            health_flat_aura: 0,
            health_total_pct: 1.0,
            mana_base_pct: mb,
            mana_flat_aura: flat,
            mana_total_pct: mt,
            gear_armor: 0,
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
        })
    };
    // int 43 -> bonus 20 + 23*15 = 365; base+gear = 200.
    // flat 100 is NOT scaled by mana_base_pct (1.1), IS scaled by mana_total_pct (1.05):
    // (200 * 1.1 + 100 + 365) * 1.05 = 685 * 1.05 = 719.25 -> round 719.
    assert_eq!(mk(1.1, 100, 1.05).max_mana, 719);
    // Negative flat and negative total multiplier clamp at 0; base_mana untouched.
    assert_eq!(mk(1.0, -1_000, 1.0).max_mana, 0);
    assert_eq!(mk(1.0, 100, -0.5).max_mana, 0);
    assert_eq!(mk(1.1, 100, 1.05).base_mana, 155);
}

#[test]
fn stat_bonus_pct_scales_gear_only_and_flat_mod_stat_applies_after_base_pct() {
    let base = PlayerLevelStats {
        strength: 20,
        agility: 10,
        stamina: 30,
        intellect: 40,
        spirit: 10,
        base_mana: 100,
    };
    let proj = calculate_player_stat_system_like_cpp(PlayerStatSystemInputLikeCpp {
        base,
        class: 1,
        level: 80,
        attack_power_per_strength: 2,
        attack_power_per_agility: 0,
        ranged_attack_power_per_agility: 0,
        stat_base_multipliers: [1.2, 1.0, 1.0, 1.0, 1.0],
        stat_total_multipliers: [1.1, 1.0, 1.0, 1.0, 1.0],
        stat_buff_total_multipliers: [1.1, 1.0, 1.0, 1.0, 1.0],
        stat_bonus_pct: [150.0, 100.0, 110.0, 100.0, -200.0],
        stat_aura_pos: [30, 0, 10, 0, 0],
        stat_aura_neg: [-5, 0, 0, 0, 0],
        gear_stats: [100, 0, 50, 0, 20],
        gear_health: 0,
        gear_mana: 0,
        health_base_pct: 1.0,
        health_flat_aura: 0,
        health_total_pct: 1.0,
        mana_base_pct: 1.0,
        mana_flat_aura: 0,
        mana_total_pct: 1.0,
        gear_armor: 0,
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
    // Strength (0): scaled_gear = 100 * 150 / 100 = 150; + create(20) = 170;
    // * BASE_PCT(1.2) = 204; + flat_aura(30 - 5 = 25) = 229; * TOTAL_PCT(1.1) = 251.9 -> 251.
    assert_eq!(proj.stats[0], 251);
    // UpdateStatBuffMod: mod_pos = (150 + 30) * 1.2 * 1.1 = 237.6 -> 237;
    // mod_neg = (0 - 5) * 1.2 * 1.1 = -6.6 -> -6.
    assert_eq!(proj.stat_pos_buff[0], 237);
    assert_eq!(proj.stat_neg_buff[0], -6);
    // Warrior L80 BaseHP 8121 + Stamina(95 -> bonus 770) = 8891.
    assert_eq!(proj.stats[2], 95);
    assert_eq!(proj.max_health, 8_891);
    // Spirit (4): -200% clamps at -100% -> 20 * -100 / 100 = -20 + create(10) = -10.
    assert_eq!(proj.stats[4], -10);
}
