// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;
use wow_core::ObjectGuid;
use wow_data::spell::aura_types;

#[test]
fn wotlk_aura_summary_maps_movement_combat_and_scale_effects_like_cpp() {
    let mut s = WotlkAuraEffectSummaryLikeCpp::default();
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_WATER_WALK, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_FEATHER_FALL, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_HOVER, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DISARM, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DISARM_OFFHAND, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DISARM_RANGED, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_FEIGN_DEATH, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_UNATTACKABLE, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_ARENA_PREPARATION, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_SET_FFA_PVP, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_CLONE_CASTER, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SCALE, 50);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SCALE_2, -20);

    assert!(s.water_walk && s.feather_fall && s.hover && s.ffa_pvp);
    assert!(s.unit_flags.contains(UnitFlags::DISARMED));
    assert!(s.unit_flags.contains(UnitFlags::NON_ATTACKABLE_2));
    assert!(s.unit_flags.contains(UnitFlags::PREPARATION));
    assert!(
        s.unit_flags
            .contains(UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT)
    );
    assert!(s.unit_flags2.contains(UnitFlags2::FEIGN_DEATH));
    assert!(s.unit_flags2.contains(UnitFlags2::MIRROR_IMAGE));
    assert!(s.unit_flags2.contains(UnitFlags2::DISARM_OFFHAND));
    assert!(s.unit_flags2.contains(UnitFlags2::DISARM_RANGED));
    assert!(s.unit_flags3.contains(UnitFlags3::FAKE_DEAD));
    assert!(s.has_scale_aura);
    assert!((s.scale_multiplier - 1.2).abs() < 1e-5);

    // Batch 3
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STEALTH, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INVISIBILITY, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_WATER_BREATHING, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_PREVENTS_FLEEING, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RESISTANCE_PCT, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POWER_REGEN_PERCENT, 25);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INCREASE_ENERGY_PERCENT, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT, 20);
    assert!(s.stealthed && s.invisible && s.water_breathing && s.prevents_fleeing);
    assert_eq!(s.resistance_pct_bonus, 15);
    assert_eq!(s.power_regen_pct_bonus, 25);
    assert_eq!(s.max_power_pct_bonus, 10);
    assert_eq!(s.max_health_pct_bonus, 20);

    // Batch 4
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_PARRY_PERCENT, 5);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DODGE_PERCENT, 4);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BLOCK_PERCENT, 8);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_WEAPON_CRIT_PERCENT, 3);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPELL_HIT_CHANCE, 6);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPELL_CRIT_CHANCE, 7);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACK_POWER, 550);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_OFFHAND_DAMAGE_PCT, 50);
    assert_eq!(s.parry_pct_bonus, 5);
    assert_eq!(s.dodge_pct_bonus, 4);
    assert_eq!(s.block_pct_bonus, 8);
    assert_eq!(s.weapon_crit_pct_bonus, 3);
    assert_eq!(s.spell_hit_pct_bonus, 6);
    assert_eq!(s.spell_crit_pct_bonus, 7);
    assert_eq!(s.attack_power_bonus, 550);
    assert_eq!(s.offhand_damage_pct_bonus, 50);

    // Batch 5
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_DONE, 12);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HEALTH_REGEN_PERCENT, 30);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_ATTACK_POWER, 300);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HEALING_DONE, 220);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HEALING_DONE_PERCENT, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_HASTE, 20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_HASTE, 18);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACK_POWER_PCT, 10);
    assert_eq!(s.damage_done_pct_bonus, 12);
    assert_eq!(s.health_regen_pct_bonus, 30);
    assert_eq!(s.ranged_attack_power_bonus, 300);
    assert_eq!(s.healing_done_bonus, 220);
    assert_eq!(s.healing_done_pct_bonus, 15);
    assert_eq!(s.melee_haste_pct_bonus, 20);
    assert_eq!(s.ranged_haste_pct_bonus, 18);
    assert_eq!(s.attack_power_pct_bonus, 10);

    // Batch 6
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACKSPEED, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RESISTANCE, 130);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STAT, 45);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HIT_CHANCE, 3);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_PERCENT_STAT, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_REGEN, 50);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POWER_REGEN, 90);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_REGEN_DURING_COMBAT, 50);
    assert_eq!(s.attack_speed_pct_bonus, 15);
    assert_eq!(s.resistance_flat_bonus, 130);
    assert_eq!(s.stat_flat_bonus, 45);
    assert_eq!(s.melee_hit_pct_bonus, 3);
    assert_eq!(s.stat_pct_bonus, 10);
    assert_eq!(s.health_regen_flat_bonus, 50);
    assert_eq!(s.power_regen_flat_bonus, 90);
    assert_eq!(s.combat_regen_pct_bonus, 50);

    // Batch 7
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK, 20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BASE_RESISTANCE, 240);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_TARGET_RESISTANCE, -35);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MANA_REGEN_INTERRUPT, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BASE_RESISTANCE_PCT, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_CRIT_DAMAGE_BONUS, 50);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_RANGED_HASTE, 12);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_HASTE_SPELLS, 5);
    assert_eq!(s.casting_speed_pct_bonus, 20);
    assert_eq!(s.base_resistance_flat_bonus, 240);
    assert_eq!(s.target_resistance_mod, -35);
    assert_eq!(s.mana_regen_interrupt_pct, 15);
    assert_eq!(s.base_resistance_pct_bonus, 10);
    assert_eq!(s.crit_damage_pct_bonus, 50);
    assert_eq!(s.melee_ranged_haste_pct_bonus, 12);
    assert_eq!(s.spell_haste_pct_bonus, 5);

    // Batch 8
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_THREAT, 45);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DAMAGE_DONE, 120);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_CRITICAL_HEALING_AMOUNT, 75);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT, -10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL, -25);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_TOTAL_STAT_PERCENTAGE, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_REPUTATION_GAIN, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_ATTACK_POWER_PCT, 15);
    assert_eq!(s.threat_pct_bonus, 45);
    assert_eq!(s.damage_done_flat_bonus, 120);
    assert_eq!(s.crit_healing_flat_bonus, 75);
    assert_eq!(s.power_cost_pct_mod, -10);
    assert_eq!(s.power_cost_flat_mod, -25);
    assert_eq!(s.total_stat_pct_bonus, 10);
    assert_eq!(s.reputation_gain_pct_bonus, 10);
    assert_eq!(s.ranged_attack_power_pct_bonus, 15);

    // Batch 9
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MECHANIC_RESISTANCE, 30);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN, -40);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT, -10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_REDUCE_PUSHBACK, 70);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HEALTH_REGEN_IN_COMBAT, 35);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPELL_DAMAGE_OF_STAT_PERCENT, 12);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPELL_HEALING_OF_STAT_PERCENT, 18);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_XP_PCT, 10);
    assert_eq!(s.mechanic_resistance_pct_bonus, 30);
    assert_eq!(s.melee_damage_taken_flat_mod, -40);
    assert_eq!(s.melee_damage_taken_pct_mod, -10);
    assert_eq!(s.pushback_reduction_pct, 70);
    assert_eq!(s.health_regen_in_combat_flat_bonus, 35);
    assert_eq!(s.spell_damage_of_stat_pct_bonus, 12);
    assert_eq!(s.spell_healing_of_stat_pct_bonus, 18);
    assert_eq!(s.xp_gain_pct_bonus, 10);

    // Batch 10
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STEALTH_DETECT, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RESISTANCE_OF_STAT_PERCENT, 25);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE, -3);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACKER_MELEE_CRIT_CHANCE, -6);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MANA_REGEN_FROM_STAT, 20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_EXPERTISE, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_PREVENT_DURABILITY_LOSS, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_CRIT_PCT, 5);
    assert_eq!(s.stealth_detect_bonus, 15);
    assert_eq!(s.resistance_of_stat_pct_bonus, 25);
    assert_eq!(s.attacker_melee_hit_pct_mod, -3);
    assert_eq!(s.attacker_melee_crit_pct_mod, -6);
    assert_eq!(s.mana_regen_from_stat_pct_bonus, 20);
    assert_eq!(s.expertise_bonus, 10);
    assert!(s.prevent_durability_loss);
    assert_eq!(s.all_crit_pct_bonus, 5);

    // Batch 11
    s.observe_effect_like_cpp(
        aura_types::SPELL_AURA_MOD_ATTACKER_SPELL_AND_WEAPON_CRIT_CHANCE,
        -2,
    );
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DETAUNT, 25);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ENEMY_DODGE, -5);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_PREVENT_REGENERATE_POWER, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_AUTOATTACK_CRIT_CHANCE, 8);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DURABILITY_LOSS, -50);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MONEY_GAIN, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MANA_REGEN_PCT, 15);
    assert_eq!(s.attacker_all_crit_pct_mod, -2);
    assert_eq!(s.detaunt_pct, 25);
    assert_eq!(s.enemy_dodge_pct_mod, -5);
    assert!(s.prevent_power_regen);
    assert_eq!(s.autoattack_crit_pct_bonus, 8);
    assert_eq!(s.durability_loss_pct_mod, -50);
    assert_eq!(s.money_gain_pct_bonus, 10);
    assert_eq!(s.mana_regen_pct_bonus, 15);

    // Batch 12
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INCREASE_HEALTH, 250);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DETECT_RANGE, 5);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_DETECTED_RANGE, -4);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_NO_PVP_CREDIT, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MELEE_SLOW, -20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_PREVENT_RESURRECTION, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_CAST_WHILE_WALKING_ALL, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_IGNORE_DUAL_WIELD_HIT_PENALTY, 0);
    assert_eq!(s.max_health_flat_bonus, 250);
    assert_eq!(s.detect_range_mod, 5);
    assert_eq!(s.detected_range_mod, -4);
    assert!(s.no_pvp_credit);
    assert_eq!(s.melee_slow_pct_mod, -20);
    assert!(s.prevent_resurrection);
    assert!(s.cast_while_walking_all);
    assert!(s.ignore_dual_wield_hit_penalty);

    // Batch 13
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN, -30);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_SAFE_FALL, 20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_AUTOATTACK_RANGE, 3);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE, -4);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT, 25);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BLOCK_CRIT_CHANCE, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_IGNORE_HIT_DIRECTION, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_VENDOR_ITEMS_PRICES, -10);
    assert_eq!(s.ranged_damage_taken_flat_mod, -30);
    assert_eq!(s.safe_fall_bonus, 20);
    assert_eq!(s.autoattack_range_mod, 3);
    assert_eq!(s.attacker_ranged_hit_pct_mod, -4);
    assert_eq!(s.rage_from_damage_dealt_pct_bonus, 25);
    assert_eq!(s.block_crit_pct_bonus, 15);
    assert!(s.ignore_hit_direction);
    assert_eq!(s.vendor_items_price_pct_mod, -10);

    // Batch 14
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_UNTRACKABLE, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_REMOVE_BARBER_SHOP_COST, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MAX_HEALTH, 100);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_2, 50);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_CAN_TURN_WHILE_FALLING, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_IGNORE_MOVEMENT_FORCES, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BONUS_ARMOR, 120);
    s.observe_effect_like_cpp(
        aura_types::SPELL_AURA_PREVENT_DURABILITY_LOSS_FROM_COMBAT,
        0,
    );
    assert!(s.untrackable);
    assert!(s.remove_barber_shop_cost);
    assert_eq!(s.max_health_flat_bonus, 400);
    assert!(s.can_turn_while_falling);
    assert!(s.ignore_movement_forces);
    assert_eq!(s.bonus_armor_flat_bonus, 120);
    assert!(s.prevent_durability_loss_from_combat);

    // Batch 15
    assert!((s.ranged_damage_taken_multiplier - 1.0_f32).abs() < 1e-6);
    assert!((s.shield_block_value_multiplier - 1.0_f32).abs() < 1e-6);
    assert!((s.fall_damage_multiplier - 1.0_f32).abs() < 1e-6);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_NO_ACTIONS, 0);
    s.observe_effect_like_cpp(
        aura_types::SPELL_AURA_ALLOW_USING_GAMEOBJECTS_WHILE_MOUNTED,
        0,
    );
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_DISABLE_INERTIA, 0);
    s.observe_effect_like_cpp(
        aura_types::SPELL_AURA_IGNORE_SPELL_CREATURE_TYPE_REQUIREMENTS,
        0,
    );
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_ALLOW_MOUNT_IN_COMBAT, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT, -20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SHIELD_BLOCKVALUE_PCT, 30);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MODIFY_FALL_DAMAGE_PCT, -150);
    assert!(s.unit_flags2.contains(UnitFlags2::NO_ACTIONS));
    assert!(s.allow_using_gameobjects_while_mounted);
    assert!(s.disable_inertia);
    assert!(s.ignore_spell_creature_type_requirements);
    assert!(s.allow_mount_in_combat);
    assert!((s.ranged_damage_taken_multiplier - 0.88_f32).abs() < 1e-5);
    assert!((s.shield_block_value_multiplier - 1.30_f32).abs() < 1e-5);
    assert_eq!(s.fall_damage_multiplier, 0.0_f32);

    // Batch 16
    assert!((s.water_breathing_multiplier - 1.0_f32).abs() < 1e-6);
    assert_eq!(s.honor_gain_max_positive_pct, 0);
    assert!(!s.remove_transmog_cost);
    assert!((s.base_health_multiplier - 1.0_f32).abs() < 1e-6);
    assert!((s.base_mana_multiplier - 1.0_f32).abs() < 1e-6);
    assert!((s.environmental_damage_taken_multiplier - 1.0_f32).abs() < 1e-6);
    assert!((s.bonus_armor_multiplier - 1.0_f32).abs() < 1e-6);
    assert!((s.movement_force_magnitude_multiplier - 1.0_f32).abs() < 1e-6);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_WATER_BREATHING, 200);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HONOR_GAIN_PCT, -40);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HONOR_GAIN_PCT, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HONOR_GAIN_PCT, 25);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_HONOR_GAIN_PCT, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_REMOVE_TRANSMOG_COST, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BASE_HEALTH_PCT, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BASE_MANA_PCT, -20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN, -50);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ENVIRONMENTAL_DAMAGE_TAKEN, 20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BONUS_ARMOR_PCT, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MOVEMENT_FORCE_MAGNITUDE, -200);
    assert!((s.water_breathing_multiplier - 3.0_f32).abs() < 1e-5);
    assert_eq!(s.honor_gain_max_positive_pct, 25);
    assert!(s.remove_transmog_cost);
    assert!((s.base_health_multiplier - 1.10_f32).abs() < 1e-5);
    assert!((s.base_mana_multiplier - 0.80_f32).abs() < 1e-5);
    assert!((s.environmental_damage_taken_multiplier - 0.60_f32).abs() < 1e-5);
    assert!((s.bonus_armor_multiplier - 1.15_f32).abs() < 1e-5);
    assert_eq!(s.movement_force_magnitude_multiplier, 0.0_f32);

    // Batch 17
    assert!((s.max_health_pct2_multiplier - 1.0_f32).abs() < 1e-6);
    assert!((s.battle_pet_xp_multiplier - 1.0_f32).abs() < 1e-6);
    assert!(!s.open_stable && !s.charge_recovery_affected_by_haste);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_REFLECT_SPELLS, 25);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT2, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INCREASE_HEALTH_PERCENT2, 20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_DEFLECT_SPELLS, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_OPEN_STABLE, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_FAKE_INEBRIATE, 50);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MASTERY, 8);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_BATTLE_PET_XP_PCT, 50);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_CHARGE_RECOVERY_AFFECTED_BY_HASTE, 0);
    assert_eq!(s.reflect_spells_pct, 25);
    assert!((s.max_health_pct2_multiplier - 1.32_f32).abs() < 1e-5);
    assert_eq!(s.deflect_spells_pct, 15);
    assert!(s.open_stable);
    assert_eq!(s.fake_inebriate_pct, 50);
    assert_eq!(s.mastery_pct, 8);
    assert!((s.battle_pet_xp_multiplier - 1.50_f32).abs() < 1e-5);
    assert!(s.charge_recovery_affected_by_haste);

    // Batch 18
    assert!(!s.track_stealthed && !s.allow_talent_swapping && !s.force_breath_bar);
    assert!(!s.spirit_of_redemption && !s.phase_always_visible);
    assert!(!s.unit_flags2.contains(UnitFlags2::FORCE_MOVEMENT));
    let mh_before = s.melee_haste_pct_bonus;
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_TRACK_STEALTHED, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_ALLOW_TALENT_SWAPPING, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_FORCE_BREATH_BAR, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_SPIRIT_OF_REDEMPTION, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_FORCE_MOVE_FORWARD, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_HASTE_2, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MELEE_HASTE_3, 5);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_PHASE_ALWAYS_VISIBLE, 0);
    assert!(s.track_stealthed && s.allow_talent_swapping && s.force_breath_bar);
    assert!(s.spirit_of_redemption && s.phase_always_visible);
    assert!(s.unit_flags2.contains(UnitFlags2::FORCE_MOVEMENT));
    assert_eq!(s.melee_haste_pct_bonus, mh_before + 15);

    // Batch 19
    assert_eq!(
        (
            s.healing_taken_pct_pos_max,
            s.healing_taken_pct_neg_max,
            s.ranged_attack_power_attacker_bonus,
            s.melee_attack_power_attacker_bonus,
            s.normal_movement_speed_max_positive,
            s.hot_taken_pct_pos_max,
            s.hot_taken_pct_neg_max,
            s.minimum_speed_pct_max_positive,
            s.minimum_speed_rate_max_positive,
        ),
        (0, 0, 0, 0, 0, 0, 0, 0, 0),
    );
    let mrh_before = s.melee_ranged_haste_pct_bonus;
    for (aura, bp) in [
        (aura_types::SPELL_AURA_MOD_HEALING_PCT, 10),
        (aura_types::SPELL_AURA_MOD_HEALING_PCT, 25),
        (aura_types::SPELL_AURA_MOD_HEALING_PCT, -15),
        (aura_types::SPELL_AURA_MOD_HEALING_PCT, -50),
        (
            aura_types::SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS,
            110,
        ),
        (
            aura_types::SPELL_AURA_RANGED_ATTACK_POWER_ATTACKER_BONUS,
            -30,
        ),
        (aura_types::SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS, 90),
        (aura_types::SPELL_AURA_MELEE_ATTACK_POWER_ATTACKER_BONUS, 40),
        (aura_types::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED, -10),
        (aura_types::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED, 7),
        (aura_types::SPELL_AURA_USE_NORMAL_MOVEMENT_SPEED, 5),
        (aura_types::SPELL_AURA_MOD_HOT_PCT, 20),
        (aura_types::SPELL_AURA_MOD_HOT_PCT, -35),
        (aura_types::SPELL_AURA_MOD_HOT_PCT, -10),
        (aura_types::SPELL_AURA_MOD_MINIMUM_SPEED, 60),
        (aura_types::SPELL_AURA_MOD_MINIMUM_SPEED, -20),
        (aura_types::SPELL_AURA_MOD_MINIMUM_SPEED, 85),
        (aura_types::SPELL_AURA_MOD_MELEE_RANGED_HASTE_2, 12),
        (aura_types::SPELL_AURA_MOD_MINIMUM_SPEED_RATE, -5),
        (aura_types::SPELL_AURA_MOD_MINIMUM_SPEED_RATE, 9),
    ] {
        s.observe_effect_like_cpp(aura, bp);
    }
    assert_eq!(
        (s.healing_taken_pct_pos_max, s.healing_taken_pct_neg_max),
        (25, -50)
    );
    assert_eq!(s.ranged_attack_power_attacker_bonus, 80);
    assert_eq!(s.melee_attack_power_attacker_bonus, 130);
    assert_eq!(s.normal_movement_speed_max_positive, 7);
    assert_eq!(
        (s.hot_taken_pct_pos_max, s.hot_taken_pct_neg_max),
        (20, -35)
    );
    assert_eq!(s.minimum_speed_pct_max_positive, 85);
    assert_eq!(s.melee_ranged_haste_pct_bonus, mrh_before + 12);
    assert_eq!(s.minimum_speed_rate_max_positive, 9);

    // Batch 20 (P2.97): versatility, rested XP consumption, flat cooldown, speed multipliers, flight speed.
    for (aura, bp) in [
        (aura_types::SPELL_AURA_MOD_VERSATILITY, 10),
        (aura_types::SPELL_AURA_MOD_VERSATILITY, 5),
        (aura_types::SPELL_AURA_MOD_RESTED_XP_CONSUMPTION, -50),
        (aura_types::SPELL_AURA_MOD_COOLDOWN, -1_500),
        (aura_types::SPELL_AURA_MOD_COOLDOWN, 500),
        (aura_types::SPELL_AURA_MOD_SPEED_ALWAYS, 10),
        (aura_types::SPELL_AURA_MOD_SPEED_ALWAYS, 20),
        (aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_ALWAYS, 20),
        (aura_types::SPELL_AURA_MOD_MOUNTED_FLIGHT_SPEED_ALWAYS, 10),
        (aura_types::SPELL_AURA_MOD_VEHICLE_SPEED_ALWAYS, 25),
        (aura_types::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED, 150),
        (aura_types::SPELL_AURA_MOD_INCREASE_FLIGHT_SPEED, 60),
    ] {
        s.observe_effect_like_cpp(aura, bp);
    }
    assert_eq!(s.versatility_pct_bonus, 15);
    assert_eq!(s.rested_xp_consumption_pct_mod, -50);
    assert_eq!(s.cooldown_flat_ms_mod, -1_000);
    assert!((s.speed_always_multiplier - 1.32).abs() < 1e-5);
    assert!((s.mounted_speed_always_multiplier - 1.2).abs() < 1e-5);
    assert!((s.mounted_flight_speed_always_multiplier - 1.1).abs() < 1e-5);
    assert!((s.vehicle_speed_always_multiplier - 1.25).abs() < 1e-5);
    assert_eq!(s.flight_speed_pct_bonus, 210);

    // Batch 21 (P2.100): remaining MiscValue-free speed auras (`Unit.cpp:8313-8432`).
    for (aura, bp) in [
        (aura_types::SPELL_AURA_MOD_INCREASE_SPEED, -10),
        (aura_types::SPELL_AURA_MOD_INCREASE_SPEED, 30),
        (aura_types::SPELL_AURA_MOD_INCREASE_SPEED, 15),
        (aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED, 60),
        (aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_SPEED, 100),
        (aura_types::SPELL_AURA_MOD_DECREASE_SPEED, 20),
        (aura_types::SPELL_AURA_MOD_DECREASE_SPEED, -30),
        (aura_types::SPELL_AURA_MOD_DECREASE_SPEED, -50),
        (aura_types::SPELL_AURA_MOD_DECREASE_SPEED, -20),
        (aura_types::SPELL_AURA_MOD_INCREASE_SWIM_SPEED, 50),
        (aura_types::SPELL_AURA_MOD_INCREASE_SWIM_SPEED, 35),
        (aura_types::SPELL_AURA_MOD_SPEED_NOT_STACK, 8),
        (aura_types::SPELL_AURA_MOD_SPEED_NOT_STACK, 15),
        (aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK, 10),
        (aura_types::SPELL_AURA_MOD_MOUNTED_SPEED_NOT_STACK, 20),
        (
            aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED,
            150,
        ),
        (
            aura_types::SPELL_AURA_MOD_INCREASE_MOUNTED_FLIGHT_SPEED,
            280,
        ),
        (aura_types::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK, 20),
        (aura_types::SPELL_AURA_MOD_FLIGHT_SPEED_NOT_STACK, 10),
    ] {
        s.observe_effect_like_cpp(aura, bp);
    }
    assert_eq!(s.increase_speed_max_positive_pct, 30);
    assert_eq!(s.increase_mounted_speed_max_positive_pct, 100);
    assert_eq!(s.decrease_speed_max_negative_pct, -50);
    assert_eq!(s.increase_swim_speed_max_positive_pct, 50);
    assert_eq!(s.speed_not_stack_max_positive_pct, 15);
    assert_eq!(s.mounted_speed_not_stack_max_positive_pct, 20);
    assert_eq!(s.increase_mounted_flight_speed_max_positive_pct, 280);
    assert_eq!(s.flight_speed_not_stack_max_positive_pct, 20);

    // Batch 22 (P2.103): vehicle flight speed, fly/ghost, and CC state booleans.
    for (aura, bp) in [
        (
            aura_types::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED,
            150,
        ),
        (
            aura_types::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED,
            310,
        ),
        (
            aura_types::SPELL_AURA_MOD_INCREASE_VEHICLE_FLIGHT_SPEED,
            -10,
        ),
        (aura_types::SPELL_AURA_FLY, 0),
        (aura_types::SPELL_AURA_GHOST, 0),
        (aura_types::SPELL_AURA_MOD_PACIFY_SILENCE, 0),
        (aura_types::SPELL_AURA_MOD_CONFUSE, 0),
        (aura_types::SPELL_AURA_MOD_FEAR, 0),
    ] {
        s.observe_effect_like_cpp(aura, bp);
    }
    assert_eq!(s.vehicle_flight_speed_max_positive_pct, 310);
    assert_eq!(s.vehicle_flight_speed_pct_bonus, 450);
    assert!(s.can_fly && s.is_ghost_aura && s.pacified && s.silenced && s.confused && s.feared);
    let mut single_pacify = WotlkAuraEffectSummaryLikeCpp::default();
    single_pacify.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_PACIFY, 0);
    assert!(single_pacify.pacified && !single_pacify.silenced);
    single_pacify.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SILENCE, 0);
    assert!(single_pacify.silenced);

    // Batch 23 (P2.106): CC and threat-control state booleans.
    for aura in [
        aura_types::SPELL_AURA_MOD_CHARM,
        aura_types::SPELL_AURA_MOD_TAUNT,
        aura_types::SPELL_AURA_MOD_FIXATE,
        aura_types::SPELL_AURA_MOD_STUN,
        aura_types::SPELL_AURA_MOD_ROOT,
    ] {
        s.observe_effect_like_cpp(aura, 0);
    }
    assert!(
        s.charmed && s.taunted && s.fixated && s.stunned && s.rooted && !s.disable_gravity_aura
    );
    let mut root2 = WotlkAuraEffectSummaryLikeCpp::default();
    root2.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ROOT_2, 0);
    assert!(root2.rooted && !root2.disable_gravity_aura);
    let mut root_grav = WotlkAuraEffectSummaryLikeCpp::default();
    root_grav.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY, 0);
    assert!(root_grav.rooted && root_grav.disable_gravity_aura && !root_grav.stunned);
    let mut stun_grav = WotlkAuraEffectSummaryLikeCpp::default();
    stun_grav.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STUN_DISABLE_GRAVITY, 0);
    assert!(stun_grav.stunned && stun_grav.disable_gravity_aura && !stun_grav.rooted);

    // Batch 24 (P2.109): possess, stalked, threat, combat-speed, and AP/SP override auras.
    assert!(!s.possessed && !s.possessed_pet && !s.aoe_charmed && !s.stalked);
    assert_eq!(
        (
            s.total_threat_mod,
            s.combat_speed_pct_mod,
            s.override_spell_power_by_ap_pct,
            s.override_attack_power_by_sp_pct,
        ),
        (0, 0, 0, 0)
    );
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POSSESS, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_POSSESS_PET, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STALKED, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_TOTAL_THREAT, 1_500);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_TOTAL_THREAT, -300);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SPEED_SLOW_ALL, -20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_OVERRIDE_SPELL_POWER_BY_AP_PCT, 30);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_OVERRIDE_ATTACK_POWER_BY_SP_PCT, 45);
    assert!(s.possessed && s.possessed_pet && s.stalked && !s.aoe_charmed);
    assert_eq!(
        (
            s.total_threat_mod,
            s.combat_speed_pct_mod,
            s.override_spell_power_by_ap_pct,
            s.override_attack_power_by_sp_pct,
        ),
        (1_200, -20, 30, 45)
    );
    let mut aoe_charm = WotlkAuraEffectSummaryLikeCpp::default();
    aoe_charm.observe_effect_like_cpp(aura_types::SPELL_AURA_AOE_CHARM, 0);
    assert!(aoe_charm.charmed && aoe_charm.aoe_charmed && !aoe_charm.possessed);

    // Batch 25 (P2.112): active MiscValue-free sight, teleport return, empathy,
    // language, reagent, pet-spec, and cosmetic mount auras.
    assert!(
        !s.bind_sight
            && !s.store_teleport_return_point
            && !s.empathy
            && !s.comprehend_language
            && !s.no_reagent_use
            && !s.override_pet_specs
            && !s.cosmetic_mounted
            && !s.alternative_default_language
    );
    assert!(!s.unit_flags2.contains(UnitFlags2::COMPREHEND_LANG));
    assert!(
        !s.unit_flags3
            .contains(UnitFlags3::ALTERNATIVE_DEFAULT_LANGUAGE)
    );
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_BIND_SIGHT, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_STORE_TELEPORT_RETURN_POINT, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_EMPATHY, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_COMPREHEND_LANGUAGE, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_NO_REAGENT_USE, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_OVERRIDE_PET_SPECS, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_COSMETIC_MOUNTED, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ALTERNATIVE_DEFAULT_LANGUAGE, 0);
    assert!(
        s.bind_sight
            && s.store_teleport_return_point
            && s.empathy
            && s.comprehend_language
            && s.no_reagent_use
            && s.override_pet_specs
            && s.cosmetic_mounted
            && s.alternative_default_language
    );
    assert!(s.unit_flags2.contains(UnitFlags2::COMPREHEND_LANG));
    assert!(
        s.unit_flags3
            .contains(UnitFlags3::ALTERNATIVE_DEFAULT_LANGUAGE)
    );

    // Batch 26 (P2.115): active C++ invisibility-detect, effect/state immunity,
    // creature tracking, stealth-level, combat-rating, and faction-override auras.
    assert_eq!(
        (
            s.invisibility_detect_bonus,
            s.has_effect_immunity,
            s.has_state_immunity,
            s.tracks_creatures,
            s.stealth_level_bonus,
            s.rating_flat_bonus,
            s.overrides_faction,
        ),
        (0, false, false, false, 0, 0, false)
    );
    assert!((s.rating_pct_multiplier - 1.0_f32).abs() < 1e-6);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_INVISIBILITY_DETECT, 30);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_EFFECT_IMMUNITY, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_STATE_IMMUNITY, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_TRACK_CREATURES, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STEALTH_LEVEL, 15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RATING, 120);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_FACTION, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RATING_PCT, 20);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_RATING_PCT, -50);
    assert_eq!(
        (
            s.invisibility_detect_bonus,
            s.has_effect_immunity,
            s.has_state_immunity,
            s.tracks_creatures,
            s.stealth_level_bonus,
            s.rating_flat_bonus,
            s.overrides_faction,
        ),
        (30, true, true, true, 15, 120, true)
    );
    assert!((s.rating_pct_multiplier - 0.60_f32).abs() < 1e-5);

    // Batch 27 (P2.118): skill, stat-bonus-pct, armor-pct-from-stat, mana-cost-pct, and mount restrictions/capabilities.
    assert_eq!(
        (
            s.skill_flat_bonus,
            s.skill_talent_flat_bonus,
            s.armor_pct_from_stat_bonus,
            s.has_mount_restrictions,
            s.mana_cost_pct_mod,
            s.stat_bonus_pct_mod,
            s.has_required_mount_capability_flags,
        ),
        (0, 0, 0, false, 0, 0, false)
    );
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SKILL, 5);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SKILL_2, 10);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_SKILL_TALENT, 7);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ARMOR_PCT_FROM_STAT, 25);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOUNT_RESTRICTIONS, 0);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_MANA_COST_PCT, -15);
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_STAT_BONUS_PCT, 5);
    s.observe_effect_like_cpp(
        aura_types::SPELL_AURA_MOD_REQUIRED_MOUNT_CAPABILITY_FLAGS,
        0,
    );
    assert_eq!(
        (
            s.skill_flat_bonus,
            s.skill_talent_flat_bonus,
            s.armor_pct_from_stat_bonus,
            s.has_mount_restrictions,
            s.mana_cost_pct_mod,
            s.stat_bonus_pct_mod,
            s.has_required_mount_capability_flags,
        ),
        (15, 7, 25, true, -15, 5, true)
    );

    // Batch 28 (P2.121): force-reaction, amore detect, power-display override, learn-spell,
    // force-weather, zone-PvP override, and trigger-spell-on-expire active C++ handlers.
    assert_eq!(
        (
            s.forces_reaction,
            s.detects_amore,
            s.overrides_power_display,
            s.learns_spell_on_apply,
            s.forces_weather,
            s.overrides_zone_pvp_type,
            s.triggers_spell_on_expire,
        ),
        (false, false, false, false, false, false, false)
    );
    for aura_type in [
        aura_types::SPELL_AURA_FORCE_REACTION,
        aura_types::SPELL_AURA_DETECT_AMORE,
        aura_types::SPELL_AURA_MOD_POWER_DISPLAY,
        aura_types::SPELL_AURA_LEARN_SPELL,
        aura_types::SPELL_AURA_FORCE_WEATHER,
        aura_types::SPELL_AURA_MOD_OVERRIDE_POWER_DISPLAY,
        aura_types::SPELL_AURA_MOD_OVERRIDE_ZONE_PVP_TYPE,
        aura_types::SPELL_AURA_TRIGGER_SPELL_ON_EXPIRE,
    ] {
        s.observe_effect_like_cpp(aura_type, 0);
    }
    assert_eq!(
        (
            s.forces_reaction,
            s.detects_amore,
            s.overrides_power_display,
            s.learns_spell_on_apply,
            s.forces_weather,
            s.overrides_zone_pvp_type,
            s.triggers_spell_on_expire,
        ),
        (true, true, true, true, true, true, true)
    );

    // Batch 29 (P2.124): channel-death-item, phase/phase-group, linked/linked-2,
    // override-spells, set-vehicle-id, and trigger-spell-on-power-pct active C++ handlers.
    assert_eq!(
        (
            s.grants_channel_death_item,
            s.modifies_phase,
            s.has_linked_aura,
            s.overrides_spells,
            s.sets_vehicle_id,
            s.triggers_spell_on_power_pct,
        ),
        (false, false, false, false, false, false)
    );
    for aura_type in [
        aura_types::SPELL_AURA_CHANNEL_DEATH_ITEM,
        aura_types::SPELL_AURA_PHASE,
        aura_types::SPELL_AURA_LINKED,
        aura_types::SPELL_AURA_LINKED_2,
        aura_types::SPELL_AURA_OVERRIDE_SPELLS,
        aura_types::SPELL_AURA_SET_VEHICLE_ID,
        aura_types::SPELL_AURA_PHASE_GROUP,
        aura_types::SPELL_AURA_TRIGGER_SPELL_ON_POWER_PCT,
    ] {
        s.observe_effect_like_cpp(aura_type, 0);
    }
    assert_eq!(
        (
            s.grants_channel_death_item,
            s.modifies_phase,
            s.has_linked_aura,
            s.overrides_spells,
            s.sets_vehicle_id,
            s.triggers_spell_on_power_pct,
        ),
        (true, true, true, true, true, true)
    );

    // Batch 30 (P2.127 — final 9 active C++ 3.4.3 `AuraEffect::Handle*` handlers -> 197/197 = 100%).
    assert_eq!(
        (
            s.enables_alt_power,
            s.shows_confirmation_prompt,
            s.creates_area_trigger,
            s.triggers_spell_on_power_amount,
            s.tracks_battleground_player_position,
            s.links_summon,
            s.triggers_spell_on_health_pct,
        ),
        (false, false, false, false, false, false, false)
    );
    for aura_type in [
        aura_types::SPELL_AURA_ENABLE_ALT_POWER,
        aura_types::SPELL_AURA_SHOW_CONFIRMATION_PROMPT,
        aura_types::SPELL_AURA_AREA_TRIGGER,
        aura_types::SPELL_AURA_TRIGGER_SPELL_ON_POWER_AMOUNT,
        aura_types::SPELL_AURA_BATTLEGROUND_PLAYER_POSITION_FACTIONAL,
        aura_types::SPELL_AURA_BATTLEGROUND_PLAYER_POSITION,
        aura_types::SPELL_AURA_LINKED_SUMMON,
        aura_types::SPELL_AURA_TRIGGER_SPELL_ON_HEALTH_PCT,
        aura_types::SPELL_AURA_SHOW_CONFIRMATION_PROMPT_WITH_DIFFICULTY,
    ] {
        s.observe_effect_like_cpp(aura_type, 0);
    }
    assert_eq!(
        (
            s.enables_alt_power,
            s.shows_confirmation_prompt,
            s.creates_area_trigger,
            s.triggers_spell_on_power_amount,
            s.tracks_battleground_player_position,
            s.links_summon,
            s.triggers_spell_on_health_pct,
        ),
        (true, true, true, true, true, true, true)
    );

    // Derived consumer calculations (XP, money, power cost, pushback, melee damage taken).
    assert_eq!(s.effective_xp_gain_like_cpp(1_000), 1_100);
    assert_eq!(s.effective_money_gain_like_cpp(2_000), 2_200);
    assert_eq!(s.effective_power_cost_like_cpp(225), 180);
    assert_eq!(s.effective_power_cost_like_cpp(10), 0);
    assert_eq!(s.effective_pushback_ms_like_cpp(500), 150);
    assert_eq!(s.effective_melee_damage_taken_like_cpp(140), 90);
    assert_eq!(s.effective_melee_damage_taken_like_cpp(20), 0);
}

#[test]
fn school_and_power_filtered_power_cost_auras_match_cpp_calc_power_cost() {
    use super::super::adjust_spell_power_costs_for_player_auras_like_cpp;
    use std::collections::HashMap;
    use std::time::Instant;
    use wow_constants::PowerType;
    use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    use wow_data::{SpellPowerCostLikeCpp, SpellStore};
    use wow_entities::{AuraApplicationLikeCpp, RepresentedAuraEffectAmountLikeCpp};

    const SCHOOL_FIRE: i32 = 0x04;
    const SCHOOL_FROST: i32 = 0x10;
    const MANA_BIT: i32 = 1 << (PowerType::Mana as u32);
    const RAGE_BIT: i32 = 1 << (PowerType::Rage as u32);

    let make_spell = |spell_id: i32, effects: Vec<wow_data::SpellEffectInfo>| wow_data::SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_APPLY_AURA,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects,
    };
    let make_eff =
        |idx: u32, aura: i32, school: i32, power_mask: i32, bp: i32| wow_data::SpellEffectInfo {
            effect_index: idx,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: aura,
            effect_misc_value_1: school,
            effect_misc_value_2: power_mask,
            effect_base_points: bp,
            ..Default::default()
        };
    let make_aura = |slot: u8, spell_id: i32, effect_mask: u32, amounts: Vec<(u8, i32)>| {
        AuraApplicationLikeCpp {
            spell_id,
            difficulty_id: 0,
            caster_guid: ObjectGuid::EMPTY,
            slot,
            duration_total: 60_000,
            duration_remaining: 60_000,
            stack_count: 1,
            aura_flags: 0,
            effect_mask,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: amounts
                .into_iter()
                .map(
                    |(effect_index, amount)| RepresentedAuraEffectAmountLikeCpp {
                        effect_index,
                        amount,
                    },
                )
                .collect(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        }
    };

    let mut store = SpellStore::new();
    // Spell 1: flat -20 Fire Mana (eff 0) + masked-out flat -500 Fire Mana (eff 1).
    store.insert(
        99_001,
        make_spell(
            99_001,
            vec![
                make_eff(
                    0,
                    aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL,
                    SCHOOL_FIRE,
                    MANA_BIT,
                    -10,
                ),
                make_eff(
                    1,
                    aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL,
                    SCHOOL_FIRE,
                    MANA_BIT,
                    -500,
                ),
            ],
        ),
    );
    // Spell 2 & 3: two sequential -10% Fire Mana reductions (200 -> 180 -> 162, not 160).
    store.insert(
        99_002,
        make_spell(
            99_002,
            vec![make_eff(
                0,
                aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
                SCHOOL_FIRE,
                MANA_BIT,
                -10,
            )],
        ),
    );
    store.insert(
        99_003,
        make_spell(
            99_003,
            vec![make_eff(
                0,
                aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
                SCHOOL_FIRE,
                MANA_BIT,
                -10,
            )],
        ),
    );
    // Spell 4: -50% Fire Rage (must NOT reduce Mana or Health).
    store.insert(
        99_004,
        make_spell(
            99_004,
            vec![make_eff(
                0,
                aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
                SCHOOL_FIRE,
                RAGE_BIT,
                -50,
            )],
        ),
    );

    let mut auras = HashMap::new();
    // represented_effect_amounts overrides base_points (-10 -> -20); effect_mask 0b01 ignores eff 1.
    auras.insert(0, make_aura(0, 99_001, 0b01, vec![(0, -20)]));
    auras.insert(1, make_aura(1, 99_002, 0b01, vec![]));
    auras.insert(2, make_aura(2, 99_003, 0b01, vec![]));
    auras.insert(3, make_aura(3, 99_004, 0b01, vec![]));

    // Fire spell: Mana 220 -> flat -20 = 200 -> -10% = 180 -> -10% = 162; Rage 40 -> 20; Health untouched.
    let mut fire_costs = vec![
        SpellPowerCostLikeCpp {
            power_type: PowerType::Mana as i8,
            amount: 220,
        },
        SpellPowerCostLikeCpp {
            power_type: PowerType::Rage as i8,
            amount: 40,
        },
        SpellPowerCostLikeCpp {
            power_type: PowerType::Health as i8,
            amount: 100,
        },
    ];
    adjust_spell_power_costs_for_player_auras_like_cpp(
        &auras,
        &store,
        None,
        SCHOOL_FIRE,
        &mut fire_costs,
    );
    assert_eq!(fire_costs[0].amount, 162);
    assert_eq!(fire_costs[1].amount, 20);
    assert_eq!(fire_costs[2].amount, 100);

    // Frost spell: none of the Fire auras apply.
    let mut frost_costs = vec![SpellPowerCostLikeCpp {
        power_type: PowerType::Mana as i8,
        amount: 220,
    }];
    adjust_spell_power_costs_for_player_auras_like_cpp(
        &auras,
        &store,
        None,
        SCHOOL_FROST,
        &mut frost_costs,
    );
    assert_eq!(frost_costs[0].amount, 220);

    // Positive cost cannot flip negative (`SpellInfo.cpp:4166-4168`).
    let mut tiny_fire = vec![SpellPowerCostLikeCpp {
        power_type: PowerType::Mana as i8,
        amount: 5,
    }];
    adjust_spell_power_costs_for_player_auras_like_cpp(
        &auras,
        &store,
        None,
        SCHOOL_FIRE,
        &mut tiny_fire,
    );
    assert_eq!(tiny_fire[0].amount, 0);

    // `player_flat_cooldown_mod_ms_like_cpp` honors `represented_effect_amounts` and `effect_mask`.
    store.insert(
        99_005,
        make_spell(
            99_005,
            vec![
                make_eff(0, aura_types::SPELL_AURA_MOD_COOLDOWN, 0, 0, -500),
                make_eff(1, aura_types::SPELL_AURA_MOD_COOLDOWN, 0, 0, -9_000),
            ],
        ),
    );
    store.insert(
        99_006,
        make_spell(
            99_006,
            vec![make_eff(0, aura_types::SPELL_AURA_MOD_COOLDOWN, 0, 0, 750)],
        ),
    );
    auras.insert(4, make_aura(4, 99_005, 0b01, vec![(0, -2_000)]));
    auras.insert(5, make_aura(5, 99_006, 0b01, vec![]));
    assert_eq!(
        super::super::player_flat_cooldown_mod_ms_like_cpp(&auras, &store, None),
        -1_250
    );

    // `player_spell_category_cooldown_mod_ms_like_cpp` filters by `category_id` (`MiscValue`).
    store.insert(
        99_007,
        make_spell(
            99_007,
            vec![
                make_eff(
                    0,
                    aura_types::SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN,
                    8,
                    0,
                    -1_000,
                ),
                make_eff(
                    1,
                    aura_types::SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN,
                    9,
                    0,
                    -5_000,
                ),
            ],
        ),
    );
    store.insert(
        99_008,
        make_spell(
            99_008,
            vec![make_eff(
                0,
                aura_types::SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN,
                8,
                0,
                250,
            )],
        ),
    );
    auras.insert(6, make_aura(6, 99_007, 0b11, vec![(0, -1_500)]));
    auras.insert(7, make_aura(7, 99_008, 0b01, vec![]));
    assert_eq!(
        super::super::player_spell_category_cooldown_mod_ms_like_cpp(&auras, &store, None, 0),
        0
    );
    assert_eq!(
        super::super::player_spell_category_cooldown_mod_ms_like_cpp(&auras, &store, None, 8),
        -1_250
    );
    assert_eq!(
        super::super::player_spell_category_cooldown_mod_ms_like_cpp(&auras, &store, None, 9),
        -5_000
    );
    assert_eq!(
        super::super::player_spell_category_cooldown_mod_ms_like_cpp(&auras, &store, None, 10),
        0
    );

    // `player_healing_taken_from_caster_multiplier_like_cpp` (`504`) filters by caster GUID
    // and respects `effect_mask` and `represented_effect_amounts`.
    let caster_a = wow_core::ObjectGuid::create_player(1, 701);
    let caster_b = wow_core::ObjectGuid::create_player(1, 702);
    store.insert(
        99_009,
        make_spell(
            99_009,
            vec![
                make_eff(
                    0,
                    aura_types::SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER,
                    0,
                    0,
                    20,
                ),
                make_eff(
                    1,
                    aura_types::SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER,
                    0,
                    0,
                    50,
                ),
            ],
        ),
    );
    let mut from_a = make_aura(8, 99_009, 0b01, vec![(0, 30)]);
    from_a.caster_guid = caster_a;
    let mut from_b = make_aura(9, 99_009, 0b11, vec![]);
    from_b.caster_guid = caster_b;
    auras.insert(8, from_a);
    auras.insert(9, from_b);
    let mult_a = super::super::player_healing_taken_from_caster_multiplier_like_cpp(
        &auras, &store, None, caster_a,
    );
    assert!((mult_a - 1.30_f32).abs() < 1e-5, "got {mult_a}");
    let mult_b = super::super::player_healing_taken_from_caster_multiplier_like_cpp(
        &auras, &store, None, caster_b,
    );
    assert!((mult_b - 1.80_f32).abs() < 1e-5, "got {mult_b}");
    let mult_none = super::super::player_healing_taken_from_caster_multiplier_like_cpp(
        &auras,
        &store,
        None,
        wow_core::ObjectGuid::EMPTY,
    );
    assert!((mult_none - 1.0_f32).abs() < 1e-5);
}
