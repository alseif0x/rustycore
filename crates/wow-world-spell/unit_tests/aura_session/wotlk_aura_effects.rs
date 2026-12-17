// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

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
    assert!(s.unit_flags.contains(UnitFlags::PREVENT_EMOTES_FROM_CHAT_TEXT));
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
    s.observe_effect_like_cpp(aura_types::SPELL_AURA_MOD_ATTACKER_SPELL_AND_WEAPON_CRIT_CHANCE, -2);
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

    // Derived consumer calculations (XP, money, power cost, pushback, melee damage taken).
    assert_eq!(s.effective_xp_gain_like_cpp(1_000), 1_100);
    assert_eq!(s.effective_money_gain_like_cpp(2_000), 2_200);
    assert_eq!(s.effective_power_cost_like_cpp(225), 180);
    assert_eq!(s.effective_power_cost_like_cpp(10), 0);
    assert_eq!(s.effective_pushback_ms_like_cpp(500), 150);
    assert_eq!(s.effective_melee_damage_taken_like_cpp(140), 90);
    assert_eq!(s.effective_melee_damage_taken_like_cpp(20), 0);
}
