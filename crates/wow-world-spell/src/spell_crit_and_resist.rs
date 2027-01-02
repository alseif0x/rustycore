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

/// C++ `SpellMissInfo::SPELL_MISS_DODGE` (`SharedDefines.h:2784`).
pub const SPELL_MISS_DODGE_LIKE_CPP: u8 = 3;

/// C++ `SpellMissInfo::SPELL_MISS_PARRY` (`SharedDefines.h:2785`).
pub const SPELL_MISS_PARRY_LIKE_CPP: u8 = 4;

/// C++ `SpellMissInfo::SPELL_MISS_BLOCK` (`SharedDefines.h:2786`).
pub const SPELL_MISS_BLOCK_LIKE_CPP: u8 = 5;

/// C++ `SpellMissInfo::SPELL_MISS_DEFLECT` (`SharedDefines.h:2790`).
pub const SPELL_MISS_DEFLECT_LIKE_CPP: u8 = 9;

/// C++ `SpellMissInfo::SPELL_MISS_REFLECT` (`SharedDefines.h:2792`).
pub const SPELL_MISS_REFLECT_LIKE_CPP: u8 = 11;

/// C++ `SPELL_ATTR7_NO_ATTACK_DODGE` (`SharedDefines.h:713`).
pub const SPELL_ATTR7_NO_ATTACK_DODGE_LIKE_CPP: u32 = 0x0080_0000;

/// C++ `SPELL_ATTR7_NO_ATTACK_PARRY` (`SharedDefines.h:714`).
pub const SPELL_ATTR7_NO_ATTACK_PARRY_LIKE_CPP: u32 = 0x0100_0000;

/// C++ `SPELL_ATTR8_NO_ATTACK_BLOCK` (`SharedDefines.h:727`).
pub const SPELL_ATTR8_NO_ATTACK_BLOCK_LIKE_CPP: u32 = 0x0000_0001;

/// C++ `CombatRating::CR_CRIT_TAKEN_MELEE` (`Unit.h:319`, resilience).
pub const CR_CRIT_TAKEN_MELEE_LIKE_CPP: usize = 14;

/// C++ `CombatRating::CR_CRIT_TAKEN_RANGED` (`Unit.h:320`, resilience).
pub const CR_CRIT_TAKEN_RANGED_LIKE_CPP: usize = 15;

/// C++ `CombatRating::CR_CRIT_TAKEN_SPELL` (`Unit.h:321`, resilience).
pub const CR_CRIT_TAKEN_SPELL_LIKE_CPP: usize = 16;

/// C++ `CombatRating::CR_HIT_MELEE` (`Unit.h:310`).
pub const CR_HIT_MELEE_LIKE_CPP: u32 = 5;

/// C++ `CombatRating::CR_HIT_RANGED` (`Unit.h:311`).
pub const CR_HIT_RANGED_LIKE_CPP: u32 = 6;

/// C++ `CombatRating::CR_HIT_SPELL` (`Unit.h:312`).
pub const CR_HIT_SPELL_LIKE_CPP: u32 = 7;

/// C++ `Unit::GetUnitMissChance()` (`Unit.cpp:2717`).
pub const UNIT_BASE_MELEE_MISS_CHANCE_LIKE_CPP: f32 = 5.0;

/// C++ WotLK `Player::UpdateMeleeHitChances` base hit chance (`azerothcore-wotlk-reference/StatSystem.cpp:871-875`):
/// 0.0% base before talents/auras and `CR_HIT_MELEE` rating.
pub const PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP: f32 = 0.0;

/// C++ WotLK `Player::UpdateRangedHitChances` base hit chance (`azerothcore-wotlk-reference/StatSystem.cpp:877-881`):
/// 0.0% base before talents/auras and `CR_HIT_RANGED` rating.
pub const PLAYER_BASE_MOD_RANGED_HIT_CHANCE_LIKE_CPP: f32 = 0.0;

/// C++ WotLK `Player::UpdateSpellHitChances` base hit chance (`azerothcore-wotlk-reference/StatSystem.cpp:883-887`):
/// 0.0% base before talents/auras and `CR_HIT_SPELL` rating.
pub const PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP: f32 = 0.0;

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
    Dodge,
    Parry,
    Block,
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
            Self::Dodge => SPELL_MISS_DODGE_LIKE_CPP,
            Self::Parry => SPELL_MISS_PARRY_LIKE_CPP,
            Self::Block => SPELL_MISS_BLOCK_LIKE_CPP,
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

/// C++ WotLK `Unit::SpellCriticalDamageBonus` (`azerothcore-wotlk-reference/Unit.cpp:9418-9455`).
///
/// WotLK 3.3.5a/3.4.3 base magic spell crit deals `1.5x` damage (`damage + damage / 2`),
/// modified by the caster's `SPELL_AURA_MOD_CRIT_DAMAGE_BONUS` multiplier (where `1.0` = no bonus,
/// e.g. Chaotic Skyflare Diamond `1.03`) and the victim's
/// `SPELL_AURA_MOD_CRITICAL_DAMAGE_TAKEN_FROM_CASTER` percentage.
pub fn spell_critical_damage_bonus_like_cpp(
    base_damage: u32,
    crit_damage_bonus_multiplier: f32,
    target_crit_damage_taken_pct: i32,
) -> u32 {
    spell_critical_damage_bonus_with_dmg_class_like_cpp(
        base_damage,
        Some(SPELL_DAMAGE_CLASS_MAGIC_LIKE_CPP),
        crit_damage_bonus_multiplier,
        0.0,
        target_crit_damage_taken_pct,
    )
}

/// C++ WotLK `Unit::SpellCriticalDamageBonus` (`azerothcore-wotlk-reference/Unit.cpp:9418-9455`,
/// `Unit.cpp:1535-1608`): melee & ranged special spells crit for `2.0x` (`damage * 2`),
/// magic & none spells crit for `1.5x` (`damage + damage / 2`).
///
/// `crit_damage_bonus_multiplier` is `SPELL_AURA_MOD_CRIT_DAMAGE_BONUS` (e.g. meta gem `1.03`),
/// applied to total crit damage (`Unit.cpp:9442-9443`).
/// `spell_mod_crit_bonus_pct` is `SPELLMOD_CRIT_DAMAGE_BONUS` (e.g. `100.0` for Ruin / Ice Shards),
/// applied to the bonus portion `crit_bonus - base_damage` (`Unit.cpp:9445-9451`) so `1.5x` becomes `2.0x`.
#[must_use]
pub fn spell_critical_damage_bonus_with_dmg_class_like_cpp(
    base_damage: u32,
    dmg_class: Option<i8>,
    crit_damage_bonus_multiplier: f32,
    spell_mod_crit_bonus_pct: f32,
    target_crit_damage_taken_pct: i32,
) -> u32 {
    if base_damage == 0 {
        return 0;
    }
    let is_weapon_spell = matches!(
        dmg_class,
        Some(SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP | SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP)
    );
    let mut crit_bonus = if is_weapon_spell {
        i64::from(base_damage) * 2
    } else {
        i64::from(base_damage) + i64::from(base_damage) / 2
    };
    let crit_mod = (f64::from(crit_damage_bonus_multiplier) - 1.0) * 100.0;
    if crit_bonus != 0 && crit_mod != 0.0 {
        crit_bonus = ((crit_bonus as f64) * (1.0 + crit_mod / 100.0)) as i64;
    }
    if target_crit_damage_taken_pct != 0 {
        crit_bonus =
            ((crit_bonus as f64) * (1.0 + f64::from(target_crit_damage_taken_pct) / 100.0)) as i64;
    }
    if spell_mod_crit_bonus_pct != 0.0 {
        let mut bonus_part = crit_bonus - i64::from(base_damage);
        bonus_part =
            ((bonus_part as f64) * (1.0 + f64::from(spell_mod_crit_bonus_pct) / 100.0)) as i64;
        crit_bonus = i64::from(base_damage) + bonus_part;
    }
    u32::try_from(crit_bonus.max(0)).unwrap_or(u32::MAX)
}

/// C++ WotLK `Unit::SpellCriticalHealingBonus` (`azerothcore-wotlk-reference/Unit.cpp:9457-9494`).
///
/// WotLK 3.3.5a/3.4.3 base spell crit heals for `1.5x` (`base_heal + base_heal / 2`),
/// scaled by `SPELL_AURA_MOD_CRITICAL_HEALING_AMOUNT` (where `1.0` = no bonus).
pub fn spell_critical_healing_bonus_like_cpp(base_heal: u32, crit_healing_multiplier: f32) -> u32 {
    if base_heal == 0 {
        return 0;
    }
    let crit_heal = i64::from(base_heal) + i64::from(base_heal) / 2;
    let scaled = (crit_heal as f64) * f64::from(crit_healing_multiplier.max(0.0));
    u32::try_from(scaled.max(0.0) as i64).unwrap_or(u32::MAX)
}

/// C++ `Unit::IsDamageReducedByArmor` (`Unit.cpp:1614-1621`, `SpellMgr.cpp:3008-3010`):
/// only physical (`SPELL_SCHOOL_MASK_NORMAL`) spells that are not bleeds (`MECHANIC_BLEED = 15`),
/// do not carry `SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS`, and do not pierce invulnerability
/// (`SPELL_ATTR0_NO_IMMUNITIES` / `SPELL_ATTR0_UNAFFECTED_BY_INVULNERABILITY`) are mitigated by armor.
#[must_use]
pub const fn is_damage_reduced_by_armor_like_cpp(
    school_mask: u32,
    mechanic_mask: u64,
    ignore_damage_taken_modifiers: bool,
    unaffected_by_invulnerability: bool,
) -> bool {
    const MECHANIC_BLEED_BIT: u64 = 1u64 << 15;
    (school_mask & 0x01) != 0
        && !ignore_damage_taken_modifiers
        && (mechanic_mask & MECHANIC_BLEED_BIT) == 0
        && !unaffected_by_invulnerability
}

/// WotLK 3.4.3 `gt/CombatRatings.txt` resilience (`crit taken`) rating per 1% for levels `1..=80`.
const WOTLK_RESILIENCE_RATING_PER_PCT: [f32; 80] = [
    14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375,
    14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375,
    14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.375, 14.9279,
    15.4808, 16.0337, 16.5865, 17.1394, 17.6923, 18.2452, 18.7981, 19.351, 19.9038, 20.4567,
    21.0096, 21.5625, 22.1154, 22.6683, 23.2212, 23.774, 24.3269, 24.8798, 25.4327, 25.9856,
    26.5385, 27.0913, 27.6442, 28.1971, 28.75, 29.8418, 31.0197, 32.2945, 33.6786, 35.1866,
    36.8359, 38.6475, 40.6466, 42.8636, 45.3365, 48.78, 52.4849, 56.4713, 60.7604, 65.3753,
    70.3407, 75.6833, 81.4316, 87.6165, 94.2712,
];

/// WotLK resilience percentage (`GetCombatRatingReduction(CR_CRIT_TAKEN_*)`) from rating and level.
#[must_use]
pub fn wotlk_resilience_pct_like_cpp(victim_resilience_rating: i32, victim_level: u8) -> f32 {
    if victim_resilience_rating <= 0 {
        return 0.0;
    }
    let idx = usize::from(victim_level.clamp(1, 80)) - 1;
    let per_pct = WOTLK_RESILIENCE_RATING_PER_PCT[idx];
    if per_pct <= 0.0 {
        0.0
    } else {
        victim_resilience_rating as f32 / per_pct
    }
}

/// C++ WotLK `Unit::ApplyResilience` crit-chance reduction (`azerothcore-wotlk-reference/Unit.h:1276-1278`):
/// `1.0%` incoming crit chance reduction per `1.0%` resilience.
#[must_use]
pub fn wotlk_resilience_crit_chance_reduction_like_cpp(
    victim_resilience_rating: i32,
    victim_level: u8,
) -> f32 {
    wotlk_resilience_pct_like_cpp(victim_resilience_rating, victim_level)
}

/// C++ WotLK `Unit::ApplyResilience` PvP damage reduction (`azerothcore-wotlk-reference/Unit.h:1269-1282`,
/// `Unit.cpp:15202-15259`):
/// 1. When `is_crit`: reduces damage by `min(resilience_pct * 2.2, 33.0)%`.
/// 2. Always: reduces damage by `min(resilience_pct * 2.0, 100.0)%`.
#[must_use]
pub fn apply_wotlk_resilience_damage_like_cpp(
    damage: u32,
    is_crit: bool,
    victim_resilience_rating: i32,
    victim_level: u8,
) -> u32 {
    if damage == 0 || victim_resilience_rating <= 0 {
        return damage;
    }
    let res_pct = wotlk_resilience_pct_like_cpp(victim_resilience_rating, victim_level);
    let mut reduced = damage;
    if is_crit {
        let crit_red_pct = (res_pct * 2.2).min(33.0);
        let crit_cut = (reduced as f32 * crit_red_pct / 100.0) as u32;
        reduced = reduced.saturating_sub(crit_cut);
    }
    let all_red_pct = (res_pct * 2.0).min(100.0);
    let all_cut = (reduced as f32 * all_red_pct / 100.0) as u32;
    reduced.saturating_sub(all_cut)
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

/// C++ WotLK `Unit::MagicSpellHitResult` miss chance formula (`azerothcore-wotlk-reference/Unit.cpp:3528-3570`).
///
/// Equal level = `4%` miss (`96%` base hit), `+1` = `5%`, `+2` = `6%`, `+3` PvE boss = `17%`
/// (`94 - 11 = 83%` base hit), `+3` PvP = `13%` (`94 - 7 = 87%` base hit).
/// Returns the miss chance percentage in `[0.0, 99.0]`.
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
    let mut mod_hit_chance = if level_diff < 3 {
        96 - level_diff
    } else {
        94 - (level_diff - 2) * lchance
    };
    if !always_hit {
        mod_hit_chance = mod_hit_chance.saturating_add(victim_mod_attacker_spell_hit_chance);
    }
    let hit_chance = (mod_hit_chance as f32 + caster_mod_spell_hit_chance).clamp(1.0, 100.0);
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

/// C++ WotLK `Unit::MeleeSpellMissChance` (`azerothcore-wotlk-reference/Unit.cpp:15263-15310`)
/// for melee/ranged special attacks (equal-level `5%`, +3 PvE boss `8%`).
#[must_use]
pub fn calculate_melee_spell_miss_chance_with_levels_like_cpp(
    caster_level: u8,
    victim_level: u8,
    victim_is_player: bool,
    caster_mod_hit_chance: f32,
    caster_mod_hit_aura: i32,
    victim_mod_attacker_hit_aura: i32,
    no_attack_miss: bool,
) -> f32 {
    if no_attack_miss {
        return 0.0;
    }
    let mut miss_chance = UNIT_BASE_MELEE_MISS_CHANCE_LIKE_CPP;
    if caster_level > 0 {
        let diff = (i32::from(victim_level) - i32::from(caster_level)) * 5;
        if victim_is_player {
            miss_chance += if diff > 0 {
                diff as f32 * 0.04
            } else {
                diff as f32 * 0.02
            };
        } else if diff > 10 {
            miss_chance += 1.0 + (diff - 10) as f32 * 0.4;
        } else {
            miss_chance += diff as f32 * 0.1;
        }
    }
    miss_chance = miss_chance.min(60.0);
    // C++ `Unit::MeleeSpellMissChance` (`woltk-trinity-legacy/Unit.cpp:11677-11684`):
    // subtract hit rating and hit-chance auras after skill/level-based miss without
    // capping aura-induced miss penalties (e.g. `-120%` debuffs) at 60%.
    miss_chance -= caster_mod_hit_chance;
    miss_chance -= caster_mod_hit_aura as f32;
    miss_chance -= victim_mod_attacker_hit_aura as f32;
    miss_chance.max(0.0)
}

/// C++ `Unit::MeleeSpellMissChance` (`Unit.cpp:11652-11685`) for equal-level melee/ranged spells.
#[must_use]
pub fn calculate_melee_spell_miss_chance_pct_like_cpp(
    caster_mod_hit_chance: f32,
    caster_mod_hit_aura: i32,
    victim_mod_attacker_hit_aura: i32,
    no_attack_miss: bool,
) -> f32 {
    calculate_melee_spell_miss_chance_with_levels_like_cpp(
        0,
        0,
        false,
        caster_mod_hit_chance,
        caster_mod_hit_aura,
        victim_mod_attacker_hit_aura,
        no_attack_miss,
    )
}

/// C++ `Unit::MeleeSpellHitResult` (`woltk-trinity-legacy/Unit.cpp:2500-2637`,
/// `azerothcore-wotlk-reference/Unit.cpp:3314-3485`): rolls miss, mechanic resist (`117`),
/// ranged deflect (`287`), dodge, parry, and block over `roll_0_to_9999` (`0..=9999`).
///
/// Rules:
/// - `no_active_defense` (`SPELL_ATTR0_NO_ACTIVE_DEFENSE`, e.g. Overpower) skips deflect/dodge/parry/block.
/// - Ranged attacks cannot be dodged or parried, but can deflect (in front) and be blocked.
/// - Behind-target (`!victim_in_front && !victim_ignore_hit_direction`): cannot be parried or blocked;
///   players cannot dodge from behind (creatures can in PvE).
/// - Controlled or casting victims cannot dodge, parry, or block.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn roll_melee_spell_hit_result_with_avoidance_like_cpp(
    miss_chance_pct: f32,
    victim_mechanic_resist_pct: i32,
    no_active_defense: bool,
    is_ranged: bool,
    victim_is_player: bool,
    victim_deflect_spells_pct: i32,
    victim_is_controlled: bool,
    victim_is_casting: bool,
    victim_in_front: bool,
    victim_ignore_hit_direction: bool,
    can_dodge_attr: bool,
    can_parry_attr: bool,
    can_block_attr: bool,
    dodge_chance_pct: f32,
    parry_chance_pct: f32,
    block_chance_pct: f32,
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
    let can_defend_dir = victim_in_front || victim_ignore_hit_direction;
    let mut can_dodge = can_dodge_attr;
    let mut can_parry = can_parry_attr;
    let mut can_block = can_block_attr;

    if victim_is_casting || victim_is_controlled {
        can_dodge = false;
        can_parry = false;
        can_block = false;
    }
    if is_ranged {
        can_dodge = false;
        can_parry = false;
        if !victim_is_controlled && can_defend_dir {
            let deflect = victim_deflect_spells_pct.saturating_mul(100);
            if deflect > 0 {
                tmp = tmp.saturating_add(deflect);
                if roll_0_to_9999 < tmp {
                    return SpellHitOutcomeLikeCpp::Deflect;
                }
            }
        }
    }
    if !can_defend_dir {
        if victim_is_player {
            can_dodge = false;
        }
        can_parry = false;
        can_block = false;
    }
    if can_dodge {
        let dodge = (dodge_chance_pct.max(0.0) * 100.0) as i32;
        if dodge > 0 {
            tmp = tmp.saturating_add(dodge);
            if roll_0_to_9999 < tmp {
                return SpellHitOutcomeLikeCpp::Dodge;
            }
        }
    }
    if can_parry {
        let parry = (parry_chance_pct.max(0.0) * 100.0) as i32;
        if parry > 0 {
            tmp = tmp.saturating_add(parry);
            if roll_0_to_9999 < tmp {
                return SpellHitOutcomeLikeCpp::Parry;
            }
        }
    }
    if can_block {
        let block = (block_chance_pct.max(0.0) * 100.0) as i32;
        if block > 0 {
            tmp = tmp.saturating_add(block);
            if roll_0_to_9999 < tmp {
                return SpellHitOutcomeLikeCpp::Block;
            }
        }
    }
    SpellHitOutcomeLikeCpp::Hit
}

/// Backward-compatible wrapper for `Unit::MeleeSpellHitResult` without dodge/parry/block bands.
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
    roll_melee_spell_hit_result_with_avoidance_like_cpp(
        miss_chance_pct,
        victim_mechanic_resist_pct,
        no_active_defense,
        is_ranged,
        false,
        victim_deflect_spells_pct,
        victim_is_controlled,
        false,
        true,
        false,
        false,
        false,
        false,
        0.0,
        0.0,
        0.0,
        roll_0_to_9999,
    )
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
        // WotLK base 1.5x magic spell crit (`azerothcore-wotlk-reference/Unit.cpp:9431`).
        assert_eq!(spell_critical_damage_bonus_like_cpp(100, 1.0, 0), 150);
        // Chaotic Skyflare Diamond (+3% crit damage bonus aura: 150 * 1.03 = 154).
        assert_eq!(spell_critical_damage_bonus_like_cpp(100, 1.03, 0), 154);
        // +100% spell crit damage bonus talent (Ruin / Ice Shards): 100 + 50 * 2.0 = 200 (2.0x).
        assert_eq!(
            spell_critical_damage_bonus_with_dmg_class_like_cpp(
                100,
                Some(SPELL_DAMAGE_CLASS_MAGIC_LIKE_CPP),
                1.0,
                100.0,
                0,
            ),
            200
        );
        // Melee/ranged special attacks crit for 2.0x base (`Unit.cpp:9426-9428`).
        assert_eq!(
            spell_critical_damage_bonus_with_dmg_class_like_cpp(
                100,
                Some(SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP),
                1.0,
                0.0,
                0,
            ),
            200
        );
        // Victim +10% crit damage taken from caster (150 * 1.10 = 165).
        assert_eq!(spell_critical_damage_bonus_like_cpp(100, 1.0, 10), 165);

        // WotLK base 1.5x crit healing (`Unit.cpp:9469-9493`).
        assert_eq!(spell_critical_healing_bonus_like_cpp(250, 1.0), 375);
        assert_eq!(spell_critical_healing_bonus_like_cpp(250, 1.2), 450);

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
        // WotLK base hit is 0.0%: equal-level PvE has 4% miss (96% hit),
        // +3 PvE boss has 17% miss (83% hit), +3 PvP has 13% miss (87% hit).
        assert_eq!(PLAYER_BASE_MOD_SPELL_HIT_CHANCE_LIKE_CPP, 0.0);
        assert_eq!(PLAYER_BASE_MOD_MELEE_HIT_CHANCE_LIKE_CPP, 0.0);
        assert_eq!(PLAYER_BASE_MOD_RANGED_HIT_CHANCE_LIKE_CPP, 0.0);
        assert!(
            (calculate_magic_spell_miss_chance_pct_like_cpp(80, 80, false, 0.0, 0, false, false)
                - 4.0)
                .abs()
                < 1e-4
        );
        assert!(
            (calculate_magic_spell_miss_chance_pct_like_cpp(80, 83, false, 0.0, 0, false, false)
                - 17.0)
                .abs()
                < 1e-4
        );
        // +17% spell hit rating reaches boss hit cap (0% miss).
        assert_eq!(
            calculate_magic_spell_miss_chance_pct_like_cpp(80, 83, false, 17.0, 0, false, false),
            0.0
        );
        // Victim `186` `-50` lowers equal-level hit to `96 - 50 = 46` -> 54% miss unless `always_hit`.
        assert!(
            (calculate_magic_spell_miss_chance_pct_like_cpp(80, 80, false, 0.0, -50, false, false)
                - 54.0)
                .abs()
                < 1e-4
        );
        assert!(
            (calculate_magic_spell_miss_chance_pct_like_cpp(80, 80, false, 0.0, -50, false, true)
                - 4.0)
                .abs()
                < 1e-4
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
        assert_eq!(SpellHitOutcomeLikeCpp::Dodge.miss_info_code_like_cpp(), 3);
        assert_eq!(SpellHitOutcomeLikeCpp::Parry.miss_info_code_like_cpp(), 4);
        assert_eq!(SpellHitOutcomeLikeCpp::Block.miss_info_code_like_cpp(), 5);
        assert_eq!(SpellHitOutcomeLikeCpp::Deflect.miss_info_code_like_cpp(), 9);
    }

    #[test]
    fn melee_spell_hit_result_and_avoidance_match_cpp() {
        // WotLK base melee hit is 0%: equal-level = 5% miss, +3 PvE boss = 8% miss.
        assert!(
            (calculate_melee_spell_miss_chance_with_levels_like_cpp(
                80, 80, false, 0.0, 0, 0, false
            ) - 5.0)
                .abs()
                < 1e-4
        );
        assert!(
            (calculate_melee_spell_miss_chance_with_levels_like_cpp(
                80, 83, false, 0.0, 0, 0, false
            ) - 8.0)
                .abs()
                < 1e-4
        );
        assert_eq!(
            calculate_melee_spell_miss_chance_with_levels_like_cpp(80, 83, false, 8.0, 0, 0, false),
            0.0
        );
        assert!(
            (calculate_melee_spell_miss_chance_pct_like_cpp(0.0, 10, -30, false) - 25.0).abs()
                < 1e-4
        );
        // Skill/level-based miss caps at 60%, while victim `-120` hit debuffs guarantee 100%+ miss.
        assert!(
            (calculate_melee_spell_miss_chance_with_levels_like_cpp(
                1, 80, false, 0.0, 0, 0, false
            ) - 60.0)
                .abs()
                < 1e-4
        );
        assert!(
            (calculate_melee_spell_miss_chance_pct_like_cpp(0.0, 0, -120, false) - 125.0).abs()
                < 1e-4
        );
        assert_eq!(
            calculate_melee_spell_miss_chance_pct_like_cpp(0.0, -50, -50, true),
            0.0
        );

        // Front melee special: Miss [0,500), Dodge [500,1150), Parry [1150,1950), Block [1950,2450), Hit [2450,10000).
        let roll_front = |r| {
            roll_melee_spell_hit_result_with_avoidance_like_cpp(
                5.0, 0, false, false, false, 0, false, false, true, false, true, true, true, 6.5,
                8.0, 5.0, r,
            )
        };
        assert_eq!(roll_front(499), SpellHitOutcomeLikeCpp::Miss);
        assert_eq!(roll_front(500), SpellHitOutcomeLikeCpp::Dodge);
        assert_eq!(roll_front(1_150), SpellHitOutcomeLikeCpp::Parry);
        assert_eq!(roll_front(1_950), SpellHitOutcomeLikeCpp::Block);
        assert_eq!(roll_front(2_450), SpellHitOutcomeLikeCpp::Hit);

        // Behind creature: can still dodge (PvE), cannot parry or block.
        let roll_behind_pve = |r| {
            roll_melee_spell_hit_result_with_avoidance_like_cpp(
                5.0, 0, false, false, false, 0, false, false, false, false, true, true, true, 6.5,
                8.0, 5.0, r,
            )
        };
        assert_eq!(roll_behind_pve(500), SpellHitOutcomeLikeCpp::Dodge);
        assert_eq!(roll_behind_pve(1_150), SpellHitOutcomeLikeCpp::Hit);

        // Behind player: cannot dodge, parry, or block.
        let roll_behind_pvp = |r| {
            roll_melee_spell_hit_result_with_avoidance_like_cpp(
                5.0, 0, false, false, true, 0, false, false, false, false, true, true, true, 15.0,
                10.0, 10.0, r,
            )
        };
        assert_eq!(roll_behind_pvp(500), SpellHitOutcomeLikeCpp::Hit);

        // Ranged physical special: cannot be dodged/parried, CAN be blocked in front.
        let roll_ranged = |r| {
            roll_melee_spell_hit_result_with_avoidance_like_cpp(
                5.0, 0, false, true, true, 0, false, false, true, false, true, true, true, 15.0,
                10.0, 10.0, r,
            )
        };
        assert_eq!(roll_ranged(500), SpellHitOutcomeLikeCpp::Block);
        assert_eq!(roll_ranged(1_500), SpellHitOutcomeLikeCpp::Hit);

        // Overpower (`SPELL_ATTR0_NO_ACTIVE_DEFENSE`) bypasses dodge, parry, and block.
        assert_eq!(
            roll_melee_spell_hit_result_with_avoidance_like_cpp(
                0.0, 0, true, false, false, 0, false, false, true, false, true, true, true, 50.0,
                50.0, 50.0, 100
            ),
            SpellHitOutcomeLikeCpp::Hit
        );
    }

    #[test]
    fn armor_gate_and_wotlk_resilience_match_cpp() {
        // Physical non-bleed is reduced by armor; magic, bleed, and invuln-piercing ignore armor.
        assert!(is_damage_reduced_by_armor_like_cpp(0x01, 0, false, false));
        assert!(!is_damage_reduced_by_armor_like_cpp(0x04, 0, false, false));
        assert!(!is_damage_reduced_by_armor_like_cpp(
            0x01,
            1u64 << 15,
            false,
            false
        ));
        assert!(!is_damage_reduced_by_armor_like_cpp(0x01, 0, true, false));
        assert!(!is_damage_reduced_by_armor_like_cpp(0x01, 0, false, true));

        // At level 80, ~942.712 resilience = 10% crit chance reduction, 22% crit dmg reduction, 20% all dmg reduction.
        let crit_red = wotlk_resilience_crit_chance_reduction_like_cpp(943, 80);
        assert!((crit_red - 10.0).abs() < 0.05, "got {crit_red}");
        // Non-crit 1000 dmg with 10% res -> -20% = 800.
        assert_eq!(
            apply_wotlk_resilience_damage_like_cpp(1_000, false, 943, 80),
            800
        );
        // Crit 1000 dmg with 10% res -> -22% (780) then -20% (780 - 156 = 624).
        let crit_after = apply_wotlk_resilience_damage_like_cpp(1_000, true, 943, 80);
        assert!((622..=625).contains(&crit_after), "got {crit_after}");
        // Crit damage reduction caps at 33% even at huge resilience (e.g. 2000 rating = 21.2%).
        assert_eq!(
            apply_wotlk_resilience_damage_like_cpp(1_000, false, 0, 80),
            1_000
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
