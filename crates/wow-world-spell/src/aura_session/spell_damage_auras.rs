// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Runtime aura queries for C++ 3.4.3 `Unit::SpellDamageBonusTaken` (`Unit.cpp:6775-6858`),
//! `Unit::GetMechanicResistChance` (`Unit.cpp:2461-2481`), and `WorldObject::SpellHitResult`
//! (`Object.cpp:2656-2669` / `Unit.cpp:2500-2557`).

use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_data::{DifficultyStore, SpellClassOptionsStore, SpellStore};

use super::power_cost_auras::{
    total_aura_modifier_including_runtime_like_cpp,
    victim_caster_filtered_spell_damage_taken_multiplier_like_cpp,
};
use super::wotlk_aura_effects::resolve_spell_effects_for_wotlk_aura;
use crate::spell_crit_and_resist::{
    SPELL_DAMAGE_CLASS_MAGIC_LIKE_CPP, SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP,
    SPELL_DAMAGE_CLASS_NONE_LIKE_CPP, SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP, SpellHitOutcomeLikeCpp,
    apply_damage_reduction_bypass_like_cpp, calculate_magic_spell_miss_chance_pct_like_cpp,
    calculate_melee_spell_miss_chance_with_levels_like_cpp,
    roll_magic_spell_hit_result_with_mechanic_resist_like_cpp,
    roll_melee_spell_hit_result_with_avoidance_like_cpp,
};

/// Multiplicative `SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT` (`255`, `Unit.cpp:6783-6791`)
/// over both `applied_aura_types` and non-duplicated DB2 `runtime_applications_like_cpp`.
///
/// Matches every effect whose `MiscValue` is in `1..64` and satisfies
/// `(mechanic_mask & (1u64 << misc)) != 0`.
#[must_use]
pub fn victim_mechanic_damage_taken_multiplier_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    mechanic_mask: u64,
) -> f32 {
    if mechanic_mask == 0 {
        return 1.0;
    }
    let aura_type = aura_types::SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT;
    let mut mult = 1.0_f32;
    let applied_entries = victim_auras.applied_aura_types.get(&aura_type);
    if let Some(list) = applied_entries {
        for applied in list {
            let misc = victim_auras
                .applied_aura_misc_values
                .get(applied)
                .copied()
                .unwrap_or(0);
            if (1..64).contains(&misc) && (mechanic_mask & (1_u64 << misc)) != 0 {
                let amount = victim_auras
                    .applied_aura_amounts
                    .get(applied)
                    .copied()
                    .unwrap_or(0);
                mult *= (1.0 + amount as f32 / 100.0).max(0.0);
            }
        }
    }
    let Some(store) = store else {
        return mult.max(0.0);
    };
    for (&slot, aura) in victim_auras.runtime_applications_like_cpp() {
        let already_applied = applied_entries.is_some_and(|list| {
            list.iter()
                .any(|a| a.slot == slot && a.spell_id == aura.spell_id as u32)
        });
        if already_applied {
            continue;
        }
        let Some(effects) = resolve_spell_effects_for_wotlk_aura(
            store,
            aura.spell_id,
            aura.difficulty_id,
            difficulties,
        ) else {
            continue;
        };
        for eff in effects {
            if eff.effect_aura != aura_type {
                continue;
            }
            if 1u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            let misc = aura
                .represented_misc_value
                .unwrap_or(eff.effect_misc_value_1);
            if !(1..64).contains(&misc) || (mechanic_mask & (1_u64 << misc)) == 0 {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            mult *= (1.0 + amount as f32 / 100.0).max(0.0);
        }
    }
    mult.max(0.0)
}

/// Multiplicative `SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN` (`295`, `Unit.cpp:6831-6837`)
/// over both `applied_aura_types` and non-duplicated DB2 `runtime_applications_like_cpp`,
/// matching `(misc & school_mask) != 0`.
#[must_use]
pub fn victim_periodic_damage_taken_multiplier_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    school_mask: u32,
) -> f32 {
    victim_school_mask_multiplier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN,
        school_mask,
    )
}

/// Multiplicative `SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN` (`87`, `Unit.cpp:6810`) over both
/// `applied_aura_types` and non-duplicated DB2 `runtime_applications_like_cpp`.
#[must_use]
pub fn victim_damage_percent_taken_multiplier_including_runtime_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    school_mask: u32,
) -> f32 {
    victim_school_mask_multiplier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN,
        school_mask,
    )
}

fn victim_school_mask_multiplier_including_runtime_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    aura_type: i32,
    school_mask: u32,
) -> f32 {
    if school_mask == 0 {
        return 1.0;
    }
    let mut mult = 1.0_f32;
    let applied_entries = victim_auras.applied_aura_types.get(&aura_type);
    if let Some(list) = applied_entries {
        for applied in list {
            let misc = victim_auras
                .applied_aura_misc_values
                .get(applied)
                .copied()
                .unwrap_or(0) as u32;
            if (misc & school_mask) != 0 {
                let amount = victim_auras
                    .applied_aura_amounts
                    .get(applied)
                    .copied()
                    .unwrap_or(0);
                mult *= (1.0 + amount as f32 / 100.0).max(0.0);
            }
        }
    }
    let Some(store) = store else {
        return mult.max(0.0);
    };
    for (&slot, aura) in victim_auras.runtime_applications_like_cpp() {
        let already_applied = applied_entries.is_some_and(|list| {
            list.iter()
                .any(|a| a.slot == slot && a.spell_id == aura.spell_id as u32)
        });
        if already_applied {
            continue;
        }
        let Some(effects) = resolve_spell_effects_for_wotlk_aura(
            store,
            aura.spell_id,
            aura.difficulty_id,
            difficulties,
        ) else {
            continue;
        };
        for eff in effects {
            if eff.effect_aura != aura_type {
                continue;
            }
            if 1u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            let misc = aura
                .represented_misc_value
                .unwrap_or(eff.effect_misc_value_1) as u32;
            if (misc & school_mask) == 0 {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            mult *= (1.0 + amount as f32 / 100.0).max(0.0);
        }
    }
    mult.max(0.0)
}

/// C++ `Unit::GetMechanicResistChance` (`Unit.cpp:2461-2481`): returns the highest
/// `GetTotalAuraModifierByMiscValue(SPELL_AURA_MOD_MECHANIC_RESISTANCE, mech)` across all
/// mechanics present in `mechanic_mask`, clamped `>= 0`.
#[must_use]
pub fn victim_mechanic_resist_chance_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    mechanic_mask: u64,
) -> i32 {
    if mechanic_mask == 0 {
        return 0;
    }
    let aura_type = aura_types::SPELL_AURA_MOD_MECHANIC_RESISTANCE;
    let applied_entries = victim_auras.applied_aura_types.get(&aura_type);
    let mut max_resist = 0_i32;
    for mech in 1..64_i32 {
        if (mechanic_mask & (1_u64 << mech)) == 0 {
            continue;
        }
        let mut sum = 0_i32;
        if let Some(list) = applied_entries {
            for applied in list {
                let misc = victim_auras
                    .applied_aura_misc_values
                    .get(applied)
                    .copied()
                    .unwrap_or(0);
                if misc == mech {
                    sum = sum.saturating_add(
                        victim_auras
                            .applied_aura_amounts
                            .get(applied)
                            .copied()
                            .unwrap_or(0),
                    );
                }
            }
        }
        if let Some(store) = store {
            for (&slot, aura) in victim_auras.runtime_applications_like_cpp() {
                let already_applied = applied_entries.is_some_and(|list| {
                    list.iter()
                        .any(|a| a.slot == slot && a.spell_id == aura.spell_id as u32)
                });
                if already_applied {
                    continue;
                }
                let Some(effects) = resolve_spell_effects_for_wotlk_aura(
                    store,
                    aura.spell_id,
                    aura.difficulty_id,
                    difficulties,
                ) else {
                    continue;
                };
                for eff in effects {
                    if eff.effect_aura != aura_type {
                        continue;
                    }
                    if 1u32
                        .checked_shl(eff.effect_index)
                        .is_none_or(|bit| aura.effect_mask & bit == 0)
                    {
                        continue;
                    }
                    let misc = aura
                        .represented_misc_value
                        .unwrap_or(eff.effect_misc_value_1);
                    if misc == mech {
                        let amount = aura
                            .represented_effect_amounts
                            .iter()
                            .find(|r| u32::from(r.effect_index) == eff.effect_index)
                            .map_or(eff.effect_base_points, |r| r.amount);
                        sum = sum.saturating_add(amount);
                    }
                }
            }
        }
        if sum > max_resist {
            max_resist = sum;
        }
    }
    max_resist
}

/// Full C++ 3.4.3 `Unit::SpellDamageBonusTaken` (`Unit.cpp:6775-6858`) multiplier:
/// 1. `SPELL_AURA_MOD_MECHANIC_DAMAGE_TAKEN_PERCENT` (`255`) — always applied even when
///    `SPELL_ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS` is set (`Unit.cpp:6783-6798`).
/// 2. Unless `ignore_damage_taken_modifiers`:
///    - `SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN` (`87`)
///    - caster-filtered `270` & `271`
///    - when `is_dot`: `SPELL_AURA_MOD_PERIODIC_DAMAGE_TAKEN` (`295`)
/// 3. Sanctified Wrath `SPELL_AURA_MOD_IGNORE_TARGET_RESIST` (`123`) damage-reduction bypass.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn victim_spell_damage_taken_multiplier_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    caster_guid: ObjectGuid,
    school_mask: u32,
    target_spell_id: i32,
    target_difficulty_id: u8,
    mechanic_mask: u64,
    ignore_damage_taken_modifiers: bool,
    is_dot: bool,
    caster_ignore_target_resist_effects: &[i32],
) -> f32 {
    let mut mult = victim_mechanic_damage_taken_multiplier_like_cpp(
        victim_auras,
        store,
        difficulties,
        mechanic_mask,
    );
    if !ignore_damage_taken_modifiers {
        mult *= victim_damage_percent_taken_multiplier_including_runtime_like_cpp(
            victim_auras,
            store,
            difficulties,
            school_mask,
        );
        mult *= victim_caster_filtered_spell_damage_taken_multiplier_like_cpp(
            victim_auras,
            store,
            difficulties,
            class_options,
            caster_guid,
            school_mask,
            target_spell_id,
            target_difficulty_id,
        );
        if is_dot {
            mult *= victim_periodic_damage_taken_multiplier_like_cpp(
                victim_auras,
                store,
                difficulties,
                school_mask,
            );
        }
    }
    if !caster_ignore_target_resist_effects.is_empty() {
        mult = apply_damage_reduction_bypass_like_cpp(mult, caster_ignore_target_resist_effects);
    }
    mult.max(0.0)
}

/// C++ `SPELLFAMILY_DRUID = 7` (`SharedDefines.h`) and Shred/Maul family flag `0x00008800`
/// (`Unit.cpp:7712-7713`: "Effects which increase Bleed damage also increase Shred damage").
const SPELLFAMILY_DRUID_LIKE_CPP: u8 = 7;
const DRUID_SHRED_MAUL_FAMILY_FLAG0_LIKE_CPP: u32 = 0x0000_8800;
const MECHANIC_BLEED_LIKE_CPP: u32 = 15;
/// C++ Rogue Cheat Death proc aura (`Unit.cpp:7741`: `GetAuraEffect(45182, EFFECT_0)`).
const SPELL_ROGUE_CHEAT_DEATH_AURA_LIKE_CPP: i32 = 45182;

fn victim_unmasked_multiplier_including_runtime_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    aura_type: i32,
) -> f32 {
    let mut mult = 1.0_f32;
    let applied_entries = victim_auras.applied_aura_types.get(&aura_type);
    if let Some(list) = applied_entries {
        for applied in list {
            let amount = victim_auras
                .applied_aura_amounts
                .get(applied)
                .copied()
                .unwrap_or(0);
            mult *= (1.0 + amount as f32 / 100.0).max(0.0);
        }
    }
    let Some(store) = store else {
        return mult.max(0.0);
    };
    for (&slot, aura) in victim_auras.runtime_applications_like_cpp() {
        let already_applied = applied_entries.is_some_and(|list| {
            list.iter()
                .any(|a| a.slot == slot && a.spell_id == aura.spell_id as u32)
        });
        if already_applied {
            continue;
        }
        let Some(effects) = resolve_spell_effects_for_wotlk_aura(
            store,
            aura.spell_id,
            aura.difficulty_id,
            difficulties,
        ) else {
            continue;
        };
        for eff in effects {
            if eff.effect_aura != aura_type {
                continue;
            }
            if 1u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            mult *= (1.0 + amount as f32 / 100.0).max(0.0);
        }
    }
    mult.max(0.0)
}

fn victim_cheat_death_45182_amount_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
) -> Option<i32> {
    for aura in victim_auras.runtime_applications_like_cpp().values() {
        if aura.spell_id != SPELL_ROGUE_CHEAT_DEATH_AURA_LIKE_CPP || (aura.effect_mask & 1) == 0 {
            continue;
        }
        if let Some(rep) = aura
            .represented_effect_amounts
            .iter()
            .find(|r| r.effect_index == 0)
        {
            return Some(rep.amount);
        }
        if let Some(store) = store
            && let Some(effects) = resolve_spell_effects_for_wotlk_aura(
                store,
                aura.spell_id,
                aura.difficulty_id,
                difficulties,
            )
            && let Some(eff0) = effects.into_iter().find(|e| e.effect_index == 0)
        {
            return Some(eff0.effect_base_points);
        }
    }
    for list in victim_auras.applied_aura_types.values() {
        if let Some(applied) = list
            .iter()
            .find(|a| a.spell_id == SPELL_ROGUE_CHEAT_DEATH_AURA_LIKE_CPP as u32)
        {
            return victim_auras.applied_aura_amounts.get(applied).copied();
        }
    }
    None
}

/// Full C++ 3.4.3 `Unit::MeleeDamageBonusTaken` (`Unit.cpp:7670-7777`) for melee & ranged
/// special attacks and periodic bleeds (`spellProto != nullptr`):
/// - Flat (`TakenFlatBenefit`): `SPELL_AURA_MOD_DAMAGE_TAKEN` (`14`, school-masked) +
///   `SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN` (`113`, ranged) or
///   `SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN` (`125`, melee).
/// - Pct (`TakenTotalMod`): `87` (`MOD_DAMAGE_PERCENT_TAKEN`, NOT gated by
///   `ATTR4_IGNORE_DAMAGE_TAKEN_MODIFIERS`), caster-filtered `270` & `271`, `255`
///   (`MOD_MECHANIC_DAMAGE_TAKEN_PERCENT`, adding `MECHANIC_BLEED` for Druid Shred/Maul
///   `SpellFamilyFlags[0] & 0x00008800`), `295` (`MOD_PERIODIC_DAMAGE_TAKEN` when `is_dot`),
///   Cheat Death (`45182` `EFFECT_0`), `114` (ranged) or `126` (melee), and Sanctified Wrath
///   (`123`) damage-reduction bypass.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn victim_melee_spell_damage_taken_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    caster_guid: ObjectGuid,
    school_mask: u32,
    target_spell_id: i32,
    target_difficulty_id: u8,
    mechanic_mask: u64,
    is_ranged: bool,
    is_dot: bool,
    caster_ignore_target_resist_effects: &[i32],
) -> (i32, f32) {
    let flat_school = total_aura_modifier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_MOD_DAMAGE_TAKEN,
        Some(school_mask),
    );
    let flat_attack = total_aura_modifier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        if is_ranged {
            aura_types::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN
        } else {
            aura_types::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN
        },
        None,
    );
    let flat = flat_school.saturating_add(flat_attack);

    let mut effective_mechanic_mask = mechanic_mask;
    if target_spell_id > 0
        && let Some(opts) =
            class_options.and_then(|s| s.entry_for_spell_like_cpp(target_spell_id as u32))
        && opts.spell_class_set == SPELLFAMILY_DRUID_LIKE_CPP
        && (opts.spell_class_mask[0] & DRUID_SHRED_MAUL_FAMILY_FLAG0_LIKE_CPP) != 0
    {
        effective_mechanic_mask |= 1_u64 << MECHANIC_BLEED_LIKE_CPP;
    }

    let mut mult = victim_damage_percent_taken_multiplier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        school_mask,
    );
    mult *= victim_caster_filtered_spell_damage_taken_multiplier_like_cpp(
        victim_auras,
        store,
        difficulties,
        class_options,
        caster_guid,
        school_mask,
        target_spell_id,
        target_difficulty_id,
    );
    mult *= victim_mechanic_damage_taken_multiplier_like_cpp(
        victim_auras,
        store,
        difficulties,
        effective_mechanic_mask,
    );
    if is_dot {
        mult *= victim_periodic_damage_taken_multiplier_like_cpp(
            victim_auras,
            store,
            difficulties,
            school_mask,
        );
    }
    if let Some(cheat_death_amt) =
        victim_cheat_death_45182_amount_like_cpp(victim_auras, store, difficulties)
    {
        mult *= (1.0 + cheat_death_amt as f32 / 100.0).max(0.0);
    }
    mult *= victim_unmasked_multiplier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        if is_ranged {
            aura_types::SPELL_AURA_MOD_RANGED_DAMAGE_TAKEN_PCT
        } else {
            aura_types::SPELL_AURA_MOD_MELEE_DAMAGE_TAKEN_PCT
        },
    );
    if !caster_ignore_target_resist_effects.is_empty() {
        mult = apply_damage_reduction_bypass_like_cpp(mult, caster_ignore_target_resist_effects);
    }
    (flat, mult.max(0.0))
}

/// Apply `(TakenFlatBenefit, TakenTotalMod)` using exact C++ `Unit::MeleeDamageBonusTaken`
/// (`Unit.cpp:7672, 7685-7686, 7775-7776`) `f32` truncation and negative-flat early zero.
#[must_use]
pub fn apply_melee_damage_bonus_taken_like_cpp(raw_damage: u32, flat: i32, pct: f32) -> u32 {
    if raw_damage == 0 {
        return 0;
    }
    if flat < 0 && i64::from(raw_damage) < -i64::from(flat) {
        return 0;
    }
    let with_flat = i64::from(raw_damage) + i64::from(flat);
    ((with_flat as f32) * pct).clamp(0.0, u32::MAX as f32) as u32
}

/// Inputs for C++ `WorldObject::SpellHitResult` (`Object.cpp:2656-2669`) routing between
/// `SPELL_DAMAGE_CLASS_NONE`, `Unit::MeleeSpellHitResult`, and `WorldObject::MagicSpellHitResult`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SpellHitCheckInputsLikeCpp {
    pub dmg_class: Option<i8>,
    pub caster_level: u8,
    pub victim_level: u8,
    pub victim_is_player: bool,
    pub school_mask: u32,
    pub mechanic_mask: u64,
    pub caster_mod_spell_hit_chance: f32,
    pub caster_mod_melee_hit_chance: f32,
    pub caster_mod_ranged_hit_chance: f32,
    pub caster_mod_hit_aura: i32,
    pub always_hit: bool,
    pub no_avoidance: bool,
    pub no_attack_miss: bool,
    pub no_active_defense: bool,
    pub no_attack_dodge: bool,
    pub no_attack_parry: bool,
    pub no_attack_block: bool,
    pub victim_is_controlled: bool,
    pub victim_is_casting: bool,
    pub victim_is_totem: bool,
    /// Victim base dodge/parry/block percentage (published player stats or creature base avoidance).
    pub victim_dodge_pct: f32,
    pub victim_parry_pct: f32,
    pub victim_block_pct: f32,
    /// Attacker expertise dodge/parry reduction (`expertise / 4.0`).
    pub attacker_expertise_reduction_pct: f32,
    /// Attacker dodge reduction (`SPELL_AURA_MOD_ENEMY_DODGE` / combat result chance).
    pub attacker_dodge_reduction_pct: f32,
    /// True when caster lies within victim's front `M_PI` arc (`Object::HasInArc(M_PI, caster)`).
    pub victim_has_caster_in_front_arc: bool,
    pub roll_0_to_9999: i32,
}

/// C++ `Object::HasInArc(M_PI, target)` (`Object.cpp`): returns true when `caster_pos`
/// lies within `±π/2` of `victim_pos.orientation` (or coincides with `victim_pos`).
#[must_use]
pub fn victim_has_caster_in_front_arc_pi_like_cpp(
    victim_pos: wow_core::Position,
    caster_pos: wow_core::Position,
) -> bool {
    let dx = caster_pos.x - victim_pos.x;
    let dy = caster_pos.y - victim_pos.y;
    if dx * dx + dy * dy < 1e-6 {
        return true;
    }
    let angle_to_caster = dy.atan2(dx);
    let diff = (angle_to_caster - victim_pos.orientation).rem_euclid(std::f32::consts::TAU);
    diff <= std::f32::consts::FRAC_PI_2 || diff >= 3.0 * std::f32::consts::FRAC_PI_2
}

/// C++ `Spell::Spell` (`Spell.cpp:603-606`) + `SPELL_ATTR7_REFLECTION_ONLY_DEFENDS` (`Object.cpp:2651`):
/// returns `(can_reflect, reflection_only_defends)`.
#[must_use]
pub fn spell_reflect_flags_like_cpp(
    store: Option<&SpellStore>,
    spell_id: i32,
    difficulty: u8,
    difficulties: Option<&DifficultyStore>,
    dmg_class: Option<i8>,
) -> (bool, bool) {
    let Some(store) = store else {
        return (true, false);
    };
    let has = |idx: usize, bit: u32| {
        store.has_attribute_for_difficulty_like_cpp(spell_id, difficulty, difficulties, idx, bit)
    };
    let is_magic_non_ability = dmg_class.unwrap_or(SPELL_DAMAGE_CLASS_MAGIC_LIKE_CPP)
        == SPELL_DAMAGE_CLASS_MAGIC_LIKE_CPP
        && !has(0, wow_data::spell::attributes::SPELL_ATTR0_IS_ABILITY);
    let allow_reflect = has(
        7,
        wow_data::spell::attributes::SPELL_ATTR7_ALLOW_SPELL_REFLECTION,
    );
    let blocked = has(1, wow_data::spell::attributes::SPELL_ATTR1_NO_REFLECTION)
        || has(0, wow_data::spell::attributes::SPELL_ATTR0_NO_IMMUNITIES)
        || has(0, wow_data::spell::attributes::SPELL_ATTR0_PASSIVE);
    let can_reflect = (is_magic_non_ability || allow_reflect) && !blocked;
    let only_defends = has(
        7,
        wow_data::spell::attributes::SPELL_ATTR7_REFLECTION_ONLY_DEFENDS,
    );
    (can_reflect, only_defends)
}

/// C++ `WorldObject::SpellHitResult` (`Object.cpp:2648-2650`): total spell reflect chance
/// across BOTH `applied_aura_types` and DB2 `runtime_applications_like_cpp` for
/// `SPELL_AURA_REFLECT_SPELLS` (`28`) and `SPELL_AURA_REFLECT_SPELLS_SCHOOL` (`74`).
#[must_use]
pub fn victim_spell_reflect_chance_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    school_mask: u32,
) -> i32 {
    let base = total_aura_modifier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_REFLECT_SPELLS,
        None,
    );
    let by_school = total_aura_modifier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_REFLECT_SPELLS_SCHOOL,
        Some(school_mask),
    );
    base.saturating_add(by_school)
}

fn victim_has_aura_type_including_runtime_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    aura_type: i32,
) -> bool {
    if victim_auras
        .applied_aura_types
        .get(&aura_type)
        .is_some_and(|v| !v.is_empty())
    {
        return true;
    }
    let Some(store) = store else {
        return false;
    };
    victim_auras
        .runtime_applications_like_cpp()
        .values()
        .any(|app| {
            wow_data::spell::resolve_spell_effect_rows(
                store,
                app.spell_id,
                app.difficulty_id,
                difficulties,
            )
            .unwrap_or_default()
            .into_iter()
            .any(|eff| {
                1_u32
                    .checked_shl(eff.effect_index)
                    .is_some_and(|bit| app.effect_mask & bit != 0)
                    && eff.effect_aura == aura_type
            })
        })
}

/// Evaluate C++ `WorldObject::SpellHitResult` (`Object.cpp:2656-2669`) against `victim_auras`.
#[must_use]
pub fn evaluate_spell_hit_result_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    inputs: &SpellHitCheckInputsLikeCpp,
) -> SpellHitOutcomeLikeCpp {
    if inputs.always_hit || inputs.no_avoidance {
        return SpellHitOutcomeLikeCpp::Hit;
    }
    match inputs.dmg_class {
        Some(SPELL_DAMAGE_CLASS_NONE_LIKE_CPP) => SpellHitOutcomeLikeCpp::Hit,
        Some(SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP | SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP) => {
            let is_ranged = inputs.dmg_class == Some(SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP);
            let victim_attacker_hit_aura = total_aura_modifier_including_runtime_like_cpp(
                victim_auras,
                store,
                difficulties,
                if is_ranged {
                    aura_types::SPELL_AURA_MOD_ATTACKER_RANGED_HIT_CHANCE
                } else {
                    aura_types::SPELL_AURA_MOD_ATTACKER_MELEE_HIT_CHANCE
                },
                None,
            );
            let miss_chance_pct = calculate_melee_spell_miss_chance_with_levels_like_cpp(
                inputs.caster_level,
                inputs.victim_level,
                inputs.victim_is_player,
                if is_ranged {
                    inputs.caster_mod_ranged_hit_chance
                } else {
                    inputs.caster_mod_melee_hit_chance
                },
                inputs.caster_mod_hit_aura,
                victim_attacker_hit_aura,
                inputs.no_attack_miss,
            );
            let mechanic_resist_pct = victim_mechanic_resist_chance_like_cpp(
                victim_auras,
                store,
                difficulties,
                inputs.mechanic_mask,
            );
            let deflect_pct = if is_ranged {
                total_aura_modifier_including_runtime_like_cpp(
                    victim_auras,
                    store,
                    difficulties,
                    aura_types::SPELL_AURA_DEFLECT_SPELLS,
                    None,
                )
            } else {
                0
            };
            let victim_ignore_hit_dir = victim_has_aura_type_including_runtime_like_cpp(
                victim_auras,
                store,
                difficulties,
                aura_types::SPELL_AURA_IGNORE_HIT_DIRECTION,
            );
            let (dodge_pct, parry_pct, block_pct) = if inputs.victim_is_totem {
                (0.0, 0.0, 0.0)
            } else if inputs.victim_is_player {
                let d = (inputs.victim_dodge_pct + inputs.attacker_dodge_reduction_pct
                    - inputs.attacker_expertise_reduction_pct)
                    .max(0.0);
                let p =
                    (inputs.victim_parry_pct - inputs.attacker_expertise_reduction_pct).max(0.0);
                let b = inputs.victim_block_pct.max(0.0);
                (d, p, b)
            } else {
                let level_diff = if inputs.caster_level == 0 {
                    0
                } else {
                    i32::from(inputs.victim_level) - i32::from(inputs.caster_level)
                };
                let level_bonus = if level_diff > 0 {
                    1.5 * level_diff as f32
                } else {
                    0.0
                };
                let dodge_aura = total_aura_modifier_including_runtime_like_cpp(
                    victim_auras,
                    store,
                    difficulties,
                    aura_types::SPELL_AURA_MOD_DODGE_PERCENT,
                    None,
                ) as f32;
                let parry_aura = total_aura_modifier_including_runtime_like_cpp(
                    victim_auras,
                    store,
                    difficulties,
                    aura_types::SPELL_AURA_MOD_PARRY_PERCENT,
                    None,
                ) as f32;
                let block_aura = total_aura_modifier_including_runtime_like_cpp(
                    victim_auras,
                    store,
                    difficulties,
                    aura_types::SPELL_AURA_MOD_BLOCK_PERCENT,
                    None,
                ) as f32;
                let d = (inputs.victim_dodge_pct
                    + dodge_aura
                    + level_bonus
                    + inputs.attacker_dodge_reduction_pct
                    - inputs.attacker_expertise_reduction_pct)
                    .max(0.0);
                let p = (inputs.victim_parry_pct + parry_aura + level_bonus
                    - inputs.attacker_expertise_reduction_pct)
                    .max(0.0);
                let b = (inputs.victim_block_pct + block_aura + level_bonus).max(0.0);
                (d, p, b)
            };
            roll_melee_spell_hit_result_with_avoidance_like_cpp(
                miss_chance_pct,
                mechanic_resist_pct,
                inputs.no_active_defense,
                is_ranged,
                inputs.victim_is_player,
                deflect_pct,
                inputs.victim_is_controlled,
                inputs.victim_is_casting,
                inputs.victim_has_caster_in_front_arc,
                victim_ignore_hit_dir,
                !inputs.no_attack_dodge,
                !inputs.no_attack_parry,
                !inputs.no_attack_block,
                dodge_pct,
                parry_pct,
                block_pct,
                inputs.roll_0_to_9999,
            )
        }
        _ => {
            let victim_mod_attacker_hit = total_aura_modifier_including_runtime_like_cpp(
                victim_auras,
                store,
                difficulties,
                aura_types::SPELL_AURA_MOD_ATTACKER_SPELL_HIT_CHANCE,
                Some(inputs.school_mask),
            );
            let mechanic_resist_pct = victim_mechanic_resist_chance_like_cpp(
                victim_auras,
                store,
                difficulties,
                inputs.mechanic_mask,
            );
            let victim_deflect_pct = total_aura_modifier_including_runtime_like_cpp(
                victim_auras,
                store,
                difficulties,
                aura_types::SPELL_AURA_DEFLECT_SPELLS,
                None,
            );
            let can_deflect_dir = inputs.victim_has_caster_in_front_arc
                || victim_has_aura_type_including_runtime_like_cpp(
                    victim_auras,
                    store,
                    difficulties,
                    aura_types::SPELL_AURA_IGNORE_HIT_DIRECTION,
                );
            let miss_chance_pct = calculate_magic_spell_miss_chance_pct_like_cpp(
                inputs.caster_level,
                inputs.victim_level,
                inputs.victim_is_player,
                inputs.caster_mod_spell_hit_chance,
                victim_mod_attacker_hit,
                inputs.no_attack_miss,
                inputs.always_hit,
            );
            roll_magic_spell_hit_result_with_mechanic_resist_like_cpp(
                miss_chance_pct,
                mechanic_resist_pct,
                victim_deflect_pct,
                inputs.victim_is_controlled,
                can_deflect_dir,
                inputs.roll_0_to_9999,
            )
        }
    }
}
