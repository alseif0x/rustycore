// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 spell critical strike and non-physical school resistance formulas
//! (`Unit.cpp:1688-1787`, `Unit.cpp:7041-7087`, `SharedDefines.h:2795-2798`, D-H3 / #48).

/// C++ `SpellHitType::SPELL_HIT_TYPE_CRIT` (`SharedDefines.h:2798`).
pub const SPELL_HIT_TYPE_CRIT_LIKE_CPP: i32 = 0x02;

/// C++ `SpellMissInfo::SPELL_MISS_NONE` (`SharedDefines.h:2781`).
pub const SPELL_MISS_NONE_LIKE_CPP: u8 = 0;

/// C++ `SpellMissInfo::SPELL_MISS_MISS` (`SharedDefines.h:2782`).
pub const SPELL_MISS_MISS_LIKE_CPP: u8 = 1;

/// C++ `SpellMissInfo::SPELL_MISS_RESIST` (`SharedDefines.h:2783`).
pub const SPELL_MISS_RESIST_LIKE_CPP: u8 = 2;

/// C++ `SpellMissInfo::SPELL_MISS_DEFLECT` (`SharedDefines.h:2790`).
pub const SPELL_MISS_DEFLECT_LIKE_CPP: u8 = 9;

/// C++ `SpellMissInfo::SPELL_MISS_REFLECT` (`SharedDefines.h:2792`).
pub const SPELL_MISS_REFLECT_LIKE_CPP: u8 = 11;

/// C++ `CombatRating::CR_HIT_MELEE` (`Unit.h:310`).
pub const CR_HIT_MELEE_LIKE_CPP: u32 = 5;

/// C++ `CombatRating::CR_HIT_RANGED` (`Unit.h:311`).
pub const CR_HIT_RANGED_LIKE_CPP: u32 = 6;

/// C++ `CombatRating::CR_HIT_SPELL` (`Unit.h:312`).
pub const CR_HIT_SPELL_LIKE_CPP: u32 = 7;

/// C++ `Unit::GetUnitMissChance()` (`Unit.cpp:2717`).
pub const UNIT_BASE_MELEE_MISS_CHANCE_LIKE_CPP: f32 = 5.0;

/// C++ `Player::UpdateMeleeHitChances` base hit chance (`StatSystem.cpp:745`).
pub const PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP: f32 = 7.5;

/// C++ `Player::UpdateRangedHitChances` base hit chance (`StatSystem.cpp:750`).
pub const PLAYER_BASE_MOD_RANGED_HIT_CHANCE_LIKE_CPP: f32 = 7.5;

/// C++ `Player::Player` / `Player::UpdateSpellHitChances` base player spell hit chance
/// (`Player.cpp:160`, `StatSystem.cpp:755`).
pub const PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP: f32 = 15.0;

/// C++ `SpellDmgClass::SPELL_DAMAGE_CLASS_NONE` (`SharedDefines.h:2810`).
pub const SPELL_DAMAGE_CLASS_NONE_LIKE_CPP: i8 = 0;

/// C++ `SpellDmgClass::SPELL_DAMAGE_CLASS_MAGIC` (`SharedDefines.h:2811`).
pub const SPELL_DAMAGE_CLASS_MAGIC_LIKE_CPP: i8 = 1;

/// C++ `SpellDmgClass::SPELL_DAMAGE_CLASS_MELEE` (`SharedDefines.h:2812`).
pub const SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP: i8 = 2;

/// C++ `SpellDmgClass::SPELL_DAMAGE_CLASS_RANGED` (`SharedDefines.h:2813`).
pub const SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP: i8 = 3;

/// Outcome of C++ `WorldObject::MagicSpellHitResult` (`Object.cpp:2533-2607`)
/// and `Unit::MeleeSpellHitResult` (`Unit.cpp:2500-2625`).
/// C++ `SPELL_MISS_IMMUNE` (`SharedDefines.h:2784`).
pub const SPELL_MISS_IMMUNE_LIKE_CPP: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellHitOutcomeLikeCpp {
    Hit,
    Miss,
    Resist,
    Immune,
    Deflect,
    Reflect,
}

impl SpellHitOutcomeLikeCpp {
    /// Wire `SpellMissInfo` code (`SharedDefines.h:2779-2793`).
    #[must_use]
    pub const fn miss_info_code_like_cpp(self) -> u8 {
        match self {
            Self::Hit => SPELL_MISS_NONE_LIKE_CPP,
            Self::Miss => SPELL_MISS_MISS_LIKE_CPP,
            Self::Resist => SPELL_MISS_RESIST_LIKE_CPP,
            Self::Immune => SPELL_MISS_IMMUNE_LIKE_CPP,
            Self::Deflect => SPELL_MISS_DEFLECT_LIKE_CPP,
            Self::Reflect => SPELL_MISS_REFLECT_LIKE_CPP,
        }
    }
}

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

/// Apply an additive `SpellScript::CalcCritChance` / `AuraScript::DoEffectCalcCritChance`
/// delta to `base_crit_pct`, clamping non-negative.
#[must_use]
pub fn apply_crit_chance_mod_like_cpp(base_crit_pct: f32, crit_chance_mod: f32) -> f32 {
    (base_crit_pct + crit_chance_mod).max(0.0)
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
pub fn spell_critical_healing_bonus_like_cpp(base_heal: u32, crit_healing_multiplier: f32) -> u32 {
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

/// C++ `WorldObject::MagicSpellHitResult` miss chance formula (`Object.cpp:2539-2589`).
///
/// Returns the miss chance percentage in `[0.0, 100.0]`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn calculate_magic_spell_miss_chance_pct_like_cpp(
    caster_level: u8,
    victim_level: u8,
    victim_is_player: bool,
    caster_mod_spell_hit_chance: f32,
    victim_mod_attacker_spell_hit_chance: i32,
    no_attack_miss: bool,
    always_hit: bool,
) -> f32 {
    if no_attack_miss {
        return 0.0;
    }
    let lchance = if victim_is_player { 7 } else { 11 };
    let level_diff = if caster_level == 0 {
        0
    } else {
        i32::from(victim_level) - i32::from(caster_level)
    };
    let mut level_based_hit_diff = level_diff;
    let mut mod_hit_chance = if level_based_hit_diff >= 0 {
        let mut base = if !victim_is_player {
            let v = 94 - 3 * level_based_hit_diff.min(3);
            level_based_hit_diff -= 3;
            v
        } else {
            let v = 96 - level_based_hit_diff.min(2);
            level_based_hit_diff -= 2;
            v
        };
        if level_based_hit_diff > 0 {
            base -= lchance * level_based_hit_diff.min(7);
        }
        base
    } else {
        97 - level_based_hit_diff
    };
    if !always_hit {
        mod_hit_chance = mod_hit_chance.saturating_add(victim_mod_attacker_spell_hit_chance);
    }
    let hit_chance = (mod_hit_chance as f32 + caster_mod_spell_hit_chance).clamp(0.0, 100.0);
    100.0 - hit_chance
}

/// C++ `WorldObject::MagicSpellHitResult` roll (`Object.cpp:2591-2612`).
///
/// Rolls `roll_0_to_9999` (`0..=9999`) against spell miss chance, mechanic resist (`117`),
/// and (when not `UNIT_STATE_CONTROLLED` and facing or `IGNORE_HIT_DIRECTION 288`)
/// victim `SPELL_AURA_DEFLECT_SPELLS` (`287`).
#[must_use]
pub fn roll_magic_spell_hit_result_with_mechanic_resist_like_cpp(
    miss_chance_pct: f32,
    mechanic_resist_pct: i32,
    victim_deflect_spells_pct: i32,
    victim_is_controlled: bool,
    victim_can_deflect_direction: bool,
    roll_0_to_9999: i32,
) -> SpellHitOutcomeLikeCpp {
    let mut tmp = (miss_chance_pct.max(0.0) * 100.0) as i32;
    if tmp > 0 && roll_0_to_9999 < tmp {
        return SpellHitOutcomeLikeCpp::Miss;
    }
    let resist = mechanic_resist_pct.max(0).saturating_mul(100);
    if resist > 0 {
        tmp = tmp.saturating_add(resist);
        if roll_0_to_9999 < tmp {
            return SpellHitOutcomeLikeCpp::Resist;
        }
    }
    if !victim_is_controlled && victim_can_deflect_direction {
        let deflect = victim_deflect_spells_pct.saturating_mul(100);
        if deflect > 0 && roll_0_to_9999 < tmp.saturating_add(deflect) {
            return SpellHitOutcomeLikeCpp::Deflect;
        }
    }
    SpellHitOutcomeLikeCpp::Hit
}

/// Backward-compatible wrapper for `MagicSpellHitResult` without mechanic resist or rear arc.
#[must_use]
pub fn roll_magic_spell_hit_result_like_cpp(
    miss_chance_pct: f32,
    victim_deflect_spells_pct: i32,
    victim_is_controlled: bool,
    roll_0_to_9999: i32,
) -> SpellHitOutcomeLikeCpp {
    roll_magic_spell_hit_result_with_mechanic_resist_like_cpp(
        miss_chance_pct,
        0,
        victim_deflect_spells_pct,
        victim_is_controlled,
        true,
        roll_0_to_9999,
    )
}

/// C++ `Unit::MeleeSpellMissChance` (`Unit.cpp:11652-11685`) for melee/ranged spells.
///
/// `caster_mod_hit_chance` is `m_modMeleeHitChance` (`7.5 + CR_HIT_MELEE`) for melee or
/// `m_modRangedHitChance` (`7.5 + CR_HIT_RANGED`) for ranged (`StatSystem.cpp:745, 750`).
/// `caster_mod_hit_aura` is `SPELL_AURA_MOD_HIT_CHANCE` (`54`), and
/// `victim_mod_attacker_hit_aura` is `SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE` (`184`)
/// or `SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE` (`185`).
#[must_use]
pub fn calculate_melee_spell_miss_chance_pct_like_cpp(
    caster_mod_hit_chance: f32,
    caster_mod_hit_aura: i32,
    victim_mod_attacker_hit_aura: i32,
    no_attack_miss: bool,
) -> f32 {
    if no_attack_miss {
        return 0.0;
    }
    let miss_chance = UNIT_BASE_MELEE_MISS_CHANCE_LIKE_CPP
        - caster_mod_hit_chance
        - caster_mod_hit_aura as f32
        - victim_mod_attacker_hit_aura as f32;
    miss_chance.max(0.0)
}

/// C++ `Unit::MeleeSpellHitResult` (`Unit.cpp:2500-2557`) miss, mechanic-resist (`117`),
/// and ranged deflect (`287`) roll over `roll_0_to_9999` (`0..=9999`).
#[must_use]
pub fn roll_melee_spell_hit_result_like_cpp(
    miss_chance_pct: f32,
    victim_mechanic_resist_pct: i32,
    no_active_defense: bool,
    is_ranged: bool,
    victim_deflect_spells_pct: i32,
    victim_is_controlled: bool,
    roll_0_to_9999: i32,
) -> SpellHitOutcomeLikeCpp {
    let mut tmp = (miss_chance_pct.max(0.0) * 100.0) as i32;
    if tmp > 0 && roll_0_to_9999 < tmp {
        return SpellHitOutcomeLikeCpp::Miss;
    }
    let resist = victim_mechanic_resist_pct.saturating_mul(100);
    if resist > 0 {
        tmp = tmp.saturating_add(resist);
        if roll_0_to_9999 < tmp {
            return SpellHitOutcomeLikeCpp::Resist;
        }
    }
    if no_active_defense {
        return SpellHitOutcomeLikeCpp::Hit;
    }
    if is_ranged && !victim_is_controlled {
        let deflect = victim_deflect_spells_pct.saturating_mul(100);
        if deflect > 0 {
            tmp = tmp.saturating_add(deflect);
            if roll_0_to_9999 < tmp {
                return SpellHitOutcomeLikeCpp::Deflect;
            }
        }
    }
    SpellHitOutcomeLikeCpp::Hit
}

/// C++ `Unit::SpellDamageBonusTaken` Sanctified Wrath damage-reduction bypass
/// (`Unit.cpp:6845-6855`): when `taken_total_mod < 1.0`, each matching caster
/// `SPELL_AURA_MOD_IGNORE_TARGET_RESIST` effect sequentially reduces
/// `damage_reduction = 1.0 - taken_total_mod` via `AddPct(damageReduction, -amount)`.
#[must_use]
pub fn apply_damage_reduction_bypass_like_cpp(
    taken_total_mod: f32,
    caster_ignore_target_resist_effects: &[i32],
) -> f32 {
    let clamped = taken_total_mod.max(0.0);
    if clamped >= 1.0 || caster_ignore_target_resist_effects.is_empty() {
        return clamped;
    }
    let mut damage_reduction = 1.0 - clamped;
    for &amount in caster_ignore_target_resist_effects {
        damage_reduction *= 1.0 - (amount as f32 / 100.0);
    }
    (1.0 - damage_reduction).max(0.0)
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
        let pen_avg =
            calculate_average_resist_reduction_like_cpp(100.0, 0, 100, 0x04, 80, 80, false);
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

    #[test]
    fn magic_spell_hit_result_and_deflect_match_cpp() {
        // Equal-level PvE player (15.0 base spell hit) has 0% miss (`94 + 15 -> 100`).
        assert_eq!(
            calculate_magic_spell_miss_chance_pct_like_cpp(
                80,
                80,
                false,
                PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP,
                0,
                false,
                false,
            ),
            0.0
        );
        // Boss +3 PvE (`94 - 9 + 15 = 100`) -> 0% miss; +4 (`94 - 9 - 11 + 15 = 89`) -> 11% miss.
        assert_eq!(
            calculate_magic_spell_miss_chance_pct_like_cpp(
                80,
                83,
                false,
                PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP,
                0,
                false,
                false,
            ),
            0.0
        );
        assert!(
            (calculate_magic_spell_miss_chance_pct_like_cpp(
                80,
                84,
                false,
                PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP,
                0,
                false,
                false,
            ) - 11.0)
                .abs()
                < 1e-4
        );
        // Victim `186` `-50` lowers hit to `94 - 50 + 15 = 59` -> 41% miss unless `always_hit`.
        assert!(
            (calculate_magic_spell_miss_chance_pct_like_cpp(
                80,
                80,
                false,
                PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP,
                -50,
                false,
                false,
            ) - 41.0)
                .abs()
                < 1e-4
        );
        assert_eq!(
            calculate_magic_spell_miss_chance_pct_like_cpp(
                80,
                80,
                false,
                PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP,
                -50,
                false,
                true,
            ),
            0.0
        );
        // Deflect (`287`) triggers only when not controlled (`UNIT_STATE_CONTROLLED`).
        assert_eq!(
            roll_magic_spell_hit_result_like_cpp(10.0, 20, false, 999),
            SpellHitOutcomeLikeCpp::Miss
        );
        assert_eq!(
            roll_magic_spell_hit_result_like_cpp(10.0, 20, false, 1500),
            SpellHitOutcomeLikeCpp::Deflect
        );
        assert_eq!(
            roll_magic_spell_hit_result_like_cpp(10.0, 20, true, 1500),
            SpellHitOutcomeLikeCpp::Hit
        );
        assert_eq!(SpellHitOutcomeLikeCpp::Miss.miss_info_code_like_cpp(), 1);
        assert_eq!(SpellHitOutcomeLikeCpp::Resist.miss_info_code_like_cpp(), 2);
        assert_eq!(SpellHitOutcomeLikeCpp::Deflect.miss_info_code_like_cpp(), 9);
    }

    #[test]
    fn melee_spell_hit_result_and_mechanic_resist_match_cpp() {
        assert_eq!(
            calculate_melee_spell_miss_chance_pct_like_cpp(
                PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP,
                0,
                0,
                false,
            ),
            0.0
        );
        assert!(
            (calculate_melee_spell_miss_chance_pct_like_cpp(
                PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP,
                10,
                -30,
                false,
            ) - 17.5)
                .abs()
                < 1e-4
        );
        assert_eq!(
            calculate_melee_spell_miss_chance_pct_like_cpp(
                PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP,
                -50,
                -50,
                true,
            ),
            0.0
        );
        assert_eq!(
            roll_melee_spell_hit_result_like_cpp(10.0, 15, false, true, 20, false, 999),
            SpellHitOutcomeLikeCpp::Miss
        );
        assert_eq!(
            roll_melee_spell_hit_result_like_cpp(10.0, 15, false, true, 20, false, 2000),
            SpellHitOutcomeLikeCpp::Resist
        );
        assert_eq!(
            roll_melee_spell_hit_result_like_cpp(10.0, 15, false, true, 20, false, 3000),
            SpellHitOutcomeLikeCpp::Deflect
        );
        assert_eq!(
            roll_melee_spell_hit_result_like_cpp(10.0, 15, true, true, 20, false, 2000),
            SpellHitOutcomeLikeCpp::Resist
        );
        assert_eq!(
            roll_melee_spell_hit_result_like_cpp(10.0, 15, true, true, 20, false, 3000),
            SpellHitOutcomeLikeCpp::Hit
        );
        assert_eq!(
            roll_melee_spell_hit_result_like_cpp(10.0, 15, false, false, 20, false, 3000),
            SpellHitOutcomeLikeCpp::Hit
        );
    }

    #[test]
    fn sanctified_wrath_damage_reduction_bypass_matches_cpp() {
        // 50% damage reduction bypassed by 50% -> 25% remaining reduction (0.75 mult).
        assert!((apply_damage_reduction_bypass_like_cpp(0.5, &[50]) - 0.75).abs() < 1e-5);
        // 100% bypass restores full 1.0 multiplier; damage amplification (> 1.0) untouched.
        assert!((apply_damage_reduction_bypass_like_cpp(0.25, &[100]) - 1.0).abs() < 1e-5);
        assert!((apply_damage_reduction_bypass_like_cpp(1.25, &[50]) - 1.25).abs() < 1e-5);
    }
}
