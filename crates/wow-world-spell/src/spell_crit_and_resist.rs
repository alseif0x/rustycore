// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 spell critical strike and non-physical school resistance formulas
//! (`Unit.cpp:1688-1787`, `Unit.cpp:7041-7087`, `SharedDefines.h:2795-2798`, D-H3 / #48).

/// C++ `SpellHitType::SPELL_HIT_TYPE_CRIT` (`SharedDefines.h:2798`).
pub const SPELL_HIT_TYPE_CRIT_LIKE_CPP: i32 = 0x02;

/// C++ `SPELL_SCHOOL_MASK_HOLY` (`SharedDefines.h`).
pub const SPELL_SCHOOL_MASK_HOLY_LIKE_CPP: u32 = 0x02;

/// C++ `SPELL_SCHOOL_MASK_MAGIC` (`Holy | Fire | Nature | Frost | Shadow | Arcane`).
pub const SPELL_SCHOOL_MASK_MAGIC_LIKE_CPP: u32 = 0x7E;

/// C++ `GetFirstSchoolInMask`: returns the lowest school index (`0..=6`) set in
/// `school_mask`, defaulting to `0` (`SPELL_SCHOOL_NORMAL`).
pub fn first_school_index_in_mask_like_cpp(school_mask: u32) -> usize {
    for idx in 0..7usize {
        if (school_mask & (1u32 << idx)) != 0 {
            return idx;
        }
    }
    0
}

/// Evaluates whether a spell roll in `[0.0, 100.0)` triggers a critical strike.
/// Returns `false` immediately when `crit_chance_pct <= 0.0`.
pub fn roll_spell_crit_like_cpp(crit_chance_pct: f32, roll_0_to_100: f32) -> bool {
    crit_chance_pct > 0.0 && roll_0_to_100 < crit_chance_pct
}

/// C++ `roll_chance_i(reflectchance)` (`Object.cpp:2652`):
/// returns `true` when `reflect_chance > 0` and `roll_0_to_100 < reflect_chance`.
pub fn roll_spell_reflect_like_cpp(reflect_chance: i32, roll_0_to_100: f32) -> bool {
    reflect_chance > 0 && roll_0_to_100 < (reflect_chance as f32)
}

/// C++ `Unit::SpellCriticalDamageBonus` (`Unit.cpp:7041-7069`).
///
/// WotLK 3.4.3 base spell crit deals `2.0x` damage, modified by the caster's
/// `SPELL_AURA_MOD_CRIT_DAMAGE_BONUS` multiplier (where `1.0` = no bonus) and
/// the victim's `SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER` percentage.
pub fn spell_critical_damage_bonus_like_cpp(
    base_damage: u32,
    crit_damage_bonus_multiplier: f32,
    target_crit_damage_taken_pct: i32,
) -> u32 {
    if base_damage == 0 {
        return 0;
    }
    let mut crit_bonus = (f64::from(base_damage) * 2.0) as i64;
    let crit_mod = (f64::from(crit_damage_bonus_multiplier) - 1.0) * 100.0;
    if crit_bonus != 0 && crit_mod != 0.0 {
        crit_bonus = ((crit_bonus as f64) * (1.0 + crit_mod / 100.0)) as i64;
    }
    if target_crit_damage_taken_pct != 0 {
        crit_bonus =
            ((crit_bonus as f64) * (1.0 + f64::from(target_crit_damage_taken_pct) / 100.0)) as i64;
    }
    u32::try_from(crit_bonus.max(0)).unwrap_or(u32::MAX)
}

/// C++ `Unit::SpellCriticalHealingBonus` (`Unit.cpp:7071-7087`).
///
/// WotLK 3.4.3 base spell crit heals for `2.0x`, scaled by
/// `SPELL_AURA_MOD_CRITICAL_HEALING_AMOUNT` (where `1.0` = no bonus).
pub fn spell_critical_healing_bonus_like_cpp(
    base_heal: u32,
    crit_healing_multiplier: f32,
) -> u32 {
    if base_heal == 0 {
        return 0;
    }
    let doubled = f64::from(base_heal) * 2.0;
    let scaled = doubled * f64::from(crit_healing_multiplier.max(0.0));
    u32::try_from(scaled.max(0.0) as i64).unwrap_or(u32::MAX)
}

/// C++ `Unit::CalculateAverageResistReduction` (`Unit.cpp:1746-1787`).
///
/// Computes the average partial resistance fraction in `[0.0, 1.0)` from the
/// victim's school resistance, attacker `SPELL_AURA_MOD_TARGET_RESISTANCE` and
/// `spell_penetration`, plus WotLK level-difference resistance (`5 * delta` for
/// non-binary spells, boss constant `510.0` at level 83, otherwise `level * 5`).
pub fn calculate_average_resist_reduction_like_cpp(
    victim_resistance: f32,
    attacker_mod_target_resistance: i32,
    attacker_spell_penetration: i32,
    school_mask: u32,
    caster_level: u8,
    victim_level: u8,
    is_binary_spell: bool,
) -> f32 {
    let mut resistance = victim_resistance + attacker_mod_target_resistance as f32
        - attacker_spell_penetration as f32;

    // Holy resistance exists in PvE from level difference only (`Unit.cpp:1762`).
    if (school_mask & SPELL_SCHOOL_MASK_HOLY_LIKE_CPP) != 0 {
        resistance = 0.0;
    }
    resistance = resistance.max(0.0);

    // Level-based resistance applies to non-binary spells and cannot be overcome
    // by spell penetration (`Unit.cpp:1773-1774`). Unseeded fixtures with
    // `caster_level == 0` carry no initialized level to compare.
    if !is_binary_spell && caster_level > 0 && victim_level > caster_level {
        resistance += f32::from(victim_level - caster_level) * 5.0;
    }

    if resistance <= 0.0 {
        return 0.0;
    }

    const BOSS_LEVEL_LIKE_CPP: u8 = 83;
    const BOSS_RESISTANCE_CONSTANT_LIKE_CPP: f32 = 510.0;
    let resistance_constant = if victim_level == BOSS_LEVEL_LIKE_CPP {
        BOSS_RESISTANCE_CONSTANT_LIKE_CPP
    } else {
        (f32::from(victim_level) * 5.0).max(1.0)
    };
    resistance / (resistance + resistance_constant)
}

/// C++ `Unit::CalcSpellResistedDamage` (`Unit.cpp:1688-1744`).
///
/// Uses the exact WotLK 11-bucket discrete resistance probability distribution
/// (`0%, 10%, ..., 100%`) and reduces resisted damage by the attacker's
/// `SPELL_AURA_MOD_IGNORE_TARGET_RESIST` percentage (capped at 100%).
pub fn calc_spell_resisted_damage_with_roll_like_cpp(
    damage: u32,
    school_mask: u32,
    victim_is_unit: bool,
    average_resist: f32,
    attacker_ignore_target_resist_pct: i32,
    roll_0_to_1: f32,
) -> u32 {
    if damage == 0 || (school_mask & SPELL_SCHOOL_MASK_MAGIC_LIKE_CPP) == 0 {
        return 0;
    }
    if (school_mask & SPELL_SCHOOL_MASK_HOLY_LIKE_CPP) != 0 && !victim_is_unit {
        return 0;
    }
    if average_resist <= 0.0 {
        return 0;
    }

    let mut discrete_prob = [0.0f32; 11];
    if average_resist <= 0.1 {
        discrete_prob[0] = 1.0 - 7.5 * average_resist;
        discrete_prob[1] = 5.0 * average_resist;
        discrete_prob[2] = 2.5 * average_resist;
    } else {
        for (i, slot) in discrete_prob.iter_mut().enumerate() {
            *slot = (0.5 - 2.5 * (0.1 * i as f32 - average_resist).abs()).max(0.0);
        }
    }

    let mut prob_sum = 0.0f32;
    let mut bucket = 0u32;
    for (i, &p) in discrete_prob.iter().enumerate() {
        prob_sum += p;
        bucket = i as u32;
        if roll_0_to_1 < prob_sum {
            break;
        }
    }

    let mut damage_resisted = (damage as f32) * (bucket as f32) / 10.0;
    if damage_resisted > 0.0 {
        let ignored = attacker_ignore_target_resist_pct.clamp(0, 100);
        damage_resisted *= (100 - ignored) as f32 / 100.0;
    }
    damage_resisted.max(0.0).min(damage as f32) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spell_critical_damage_and_healing_match_cpp_wotlk() {
        // Base 2.0x spell crit (`Unit.cpp:7044`)
        assert_eq!(spell_critical_damage_bonus_like_cpp(100, 1.0, 0), 200);
        // +50% crit damage bonus aura (e.g. Ruin/Ice Shards style multiplier 1.5 -> 300)
        assert_eq!(spell_critical_damage_bonus_like_cpp(100, 1.5, 0), 300);
        // Victim +10% crit damage taken from caster
        assert_eq!(spell_critical_damage_bonus_like_cpp(100, 1.0, 10), 220);

        // Base 2.0x crit healing (`Unit.cpp:7074-7086`)
        assert_eq!(spell_critical_healing_bonus_like_cpp(250, 1.0), 500);
        assert_eq!(spell_critical_healing_bonus_like_cpp(250, 1.2), 600);

        // Zero crit chance never crits
        assert!(!roll_spell_crit_like_cpp(0.0, 0.0));
        assert!(roll_spell_crit_like_cpp(25.0, 24.9));
        assert!(!roll_spell_crit_like_cpp(25.0, 25.0));
    }

    #[test]
    fn spell_school_resist_matches_cpp_average_and_discrete_buckets() {
        // Level 80 caster vs level 83 boss with 0 base resistance -> 15 / (15 + 510) = 15/525
        let boss_avg = calculate_average_resist_reduction_like_cpp(0.0, 0, 0, 0x04, 80, 83, false);
        assert!((boss_avg - (15.0 / 525.0)).abs() < 1e-5);

        // Spell penetration reduces target school resistance (not level diff)
        let pen_avg = calculate_average_resist_reduction_like_cpp(100.0, 0, 100, 0x04, 80, 80, false);
        assert_eq!(pen_avg, 0.0);

        // Physical spells never use magic resist (`Unit.cpp:1691`)
        assert_eq!(
            calc_spell_resisted_damage_with_roll_like_cpp(1000, 0x01, true, 0.5, 0, 0.5),
            0
        );

        // Players never resist Holy (`Unit.cpp:1695`), NPCs can
        assert_eq!(
            calc_spell_resisted_damage_with_roll_like_cpp(1000, 0x02, false, 0.5, 0, 0.5),
            0
        );
        assert_eq!(
            calc_spell_resisted_damage_with_roll_like_cpp(1000, 0x02, true, 0.5, 0, 0.5),
            500
        );

        // Ignore target resist 50% halves resisted portion
        assert_eq!(
            calc_spell_resisted_damage_with_roll_like_cpp(1000, 0x04, true, 0.5, 50, 0.5),
            250
        );
    }

    #[test]
    fn spell_reflect_roll_matches_cpp() {
        assert!(!roll_spell_reflect_like_cpp(0, 0.0));
        assert!(!roll_spell_reflect_like_cpp(-10, 0.0));
        assert!(roll_spell_reflect_like_cpp(100, 99.9));
        assert!(roll_spell_reflect_like_cpp(25, 24.9));
        assert!(!roll_spell_reflect_like_cpp(25, 25.0));
    }
}
