// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! School- and power-type-filtered spell power-cost aura adjustment
//! (`SpellInfo::CalcPowerCost`, `SpellInfo.cpp:4094-4122, 4166-4168`).

use std::collections::HashMap;

#[cfg(test)]
use wow_constants::PowerType;
use wow_core::ObjectGuid;
#[cfg(test)]
use wow_data::SpellPowerCostLikeCpp;
use wow_data::spell::aura_types;
use wow_data::{DifficultyStore, SpellStore};
use wow_entities::AuraApplicationLikeCpp;
use wow_world_core::session::HubRef;

use super::wotlk_aura_effects::resolve_spell_effects_for_wotlk_aura;

/// Adjust computed [`SpellPowerCostLikeCpp`] entries by active `SPELL_AURA_MOD_POWER_COST_SCHOOL`
/// (`73`, flat) and `SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT` (`72`, sequential `CalculatePct`)
/// effects matching C++ 3.4.3 `SpellInfo::CalcPowerCost` (`SpellInfo.cpp:4094-4122, 4166-4168`).
///
/// Skips `PowerType::Health`, requires both `(misc1 & school_mask) != 0` and
/// `(misc2 & (1 << power_type)) != 0`, sorts matching effects by `(slot, effect_index)` for
/// deterministic sequential rounding, and clamps to `0` if the sign flips from the initial cost.
#[cfg(test)]
pub(crate) fn adjust_spell_power_costs_for_player_auras_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    school_mask: i32,
    costs: &mut [SpellPowerCostLikeCpp],
) {
    if auras.is_empty() || costs.is_empty() || school_mask == 0 {
        return;
    }
    let mut flat_mods: Vec<(u8, u32, i32, i32)> = Vec::new();
    let mut pct_mods: Vec<(u8, u32, i32, i32)> = Vec::new();
    for (&slot, aura) in auras {
        let Some(effects) = resolve_spell_effects_for_wotlk_aura(
            store,
            aura.spell_id,
            aura.difficulty_id,
            difficulties,
        ) else {
            continue;
        };
        for eff in effects {
            if eff.effect_aura != aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL
                && eff.effect_aura != aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT
            {
                continue;
            }
            if 1u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            if eff.effect_misc_value_1 & school_mask == 0 {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            let entry = (slot, eff.effect_index, eff.effect_misc_value_2, amount);
            if eff.effect_aura == aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL {
                flat_mods.push(entry);
            } else {
                pct_mods.push(entry);
            }
        }
    }
    if flat_mods.is_empty() && pct_mods.is_empty() {
        return;
    }
    flat_mods.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));
    pct_mods.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));

    for cost in costs.iter_mut() {
        if cost.power_type == PowerType::Health as i8 {
            continue;
        }
        let Ok(pt_u32) = u32::try_from(cost.power_type) else {
            continue;
        };
        let Some(power_bit) = 1_i32.checked_shl(pt_u32) else {
            continue;
        };
        let initially_negative = cost.amount < 0;
        let mut amount = i64::from(cost.amount);
        for &(_, _, power_mask, delta) in &flat_mods {
            if power_mask & power_bit != 0 {
                amount = amount.saturating_add(i64::from(delta));
            }
        }
        for &(_, _, power_mask, pct) in &pct_mods {
            if power_mask & power_bit != 0 {
                amount = amount.saturating_add((amount.saturating_mul(i64::from(pct))) / 100);
            }
        }
        if initially_negative != (amount < 0) {
            amount = 0;
        }
        cost.amount = amount.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    }
}

fn sum_cooldown_aura_effects_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    aura_type: i32,
    required_misc_value: Option<u32>,
) -> i32 {
    if auras.is_empty() {
        return 0;
    }
    let mut total: i32 = 0;
    for aura in auras.values() {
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
            if let Some(expected_misc) = required_misc_value {
                let misc = aura
                    .represented_misc_value
                    .unwrap_or(eff.effect_misc_value_1) as u32;
                if misc != expected_misc {
                    continue;
                }
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            total = total.saturating_add(amount);
        }
    }
    total
}

/// Sum active `SPELL_AURA_MOD_COOLDOWN` (`196`, ms) effects matching C++ 3.4.3
/// `Unit::GetTotalAuraModifier(SPELL_AURA_MOD_COOLDOWN)` (`SpellHistory.cpp:463`).
///
/// Uses each effect's `represented_effect_amounts` override when present,
/// falling back to `SpellEffectInfo::effect_base_points`, and skips effects
/// cleared in `aura.effect_mask`.
#[must_use]
pub fn player_flat_cooldown_mod_ms_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
) -> i32 {
    sum_cooldown_aura_effects_like_cpp(
        auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_MOD_COOLDOWN,
        None,
    )
}

/// Sum active `SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN` (`341`, ms) effects whose misc value
/// equals `category_id`, matching `Unit::GetTotalAuraModifierByMiscValue` (`SpellHistory.cpp:478`).
/// Returns `0` when `category_id == 0`.
#[must_use]
pub fn player_spell_category_cooldown_mod_ms_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    category_id: u32,
) -> i32 {
    if category_id == 0 {
        return 0;
    }
    sum_cooldown_aura_effects_like_cpp(
        auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN,
        Some(category_id),
    )
}

/// Multiplicative `SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER` (`504`) modifier matching
/// C++ 3.4.3 `Unit::SpellHealingBonusTaken` (`Unit.cpp:7272-7275`), restricted to active
/// aura applications cast by `caster_guid`.
#[must_use]
pub fn player_healing_taken_from_caster_multiplier_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    caster_guid: ObjectGuid,
) -> f32 {
    if auras.is_empty() || caster_guid.is_empty() {
        return 1.0;
    }
    let mut mult = 1.0_f32;
    for aura in auras.values() {
        if aura.caster_guid != caster_guid {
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
            if eff.effect_aura != aura_types::SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER {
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

/// Compute the canonical player's incoming healing multiplier matching C++ 3.4.3
/// `Unit::SpellHealingBonusTaken` (`Unit.cpp:7229-7280`):
/// - `SPELL_AURA_MOD_HEALING_PCT` (`118`, most-negative + most-positive `AddPct`)
/// - `SPELL_AURA_MOD_HOT_PCT` (`259`, most-negative + most-positive `AddPct`, only when `is_dot`)
/// - `SPELL_AURA_MOD_HEALING_RECEIVED` (`283`, multiplicative)
/// - `SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER` (`504`, multiplicative for `caster_guid`)
#[must_use]
pub(crate) fn compute_player_healing_taken_multiplier_like_cpp(
    hub: HubRef<'_>,
    is_dot: bool,
    caster_guid: Option<ObjectGuid>,
) -> f32 {
    let apply_min_max = |mult: &mut f32, aura_type: i32| {
        let mut min_negative = 0i32;
        let mut max_positive = 0i32;
        for (_, amount) in hub
            .resolved_aura_effects_by_spell_aura_type_like_cpp(aura_type)
            .unwrap_or_default()
        {
            min_negative = min_negative.min(amount);
            max_positive = max_positive.max(amount);
        }
        if min_negative != 0 {
            *mult *= 1.0 + min_negative as f32 / 100.0;
        }
        if max_positive != 0 {
            *mult *= 1.0 + max_positive as f32 / 100.0;
        }
    };

    let mut taken_total_mod = 1.0_f32;
    apply_min_max(&mut taken_total_mod, aura_types::SPELL_AURA_MOD_HEALING_PCT);
    if is_dot {
        apply_min_max(&mut taken_total_mod, aura_types::SPELL_AURA_MOD_HOT_PCT);
    }
    for (_, amount) in hub
        .resolved_aura_effects_by_spell_aura_type_like_cpp(
            aura_types::SPELL_AURA_MOD_HEALING_RECEIVED,
        )
        .unwrap_or_default()
    {
        taken_total_mod *= (1.0 + amount as f32 / 100.0).max(0.0);
    }
    if let Some(caster) = caster_guid.filter(|g| !g.is_empty())
        && let Some(store) = hub.catalogs.spell_store()
        && let Some(auras) = hub.resolved_player_visible_auras_like_cpp()
    {
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        taken_total_mod *= player_healing_taken_from_caster_multiplier_like_cpp(
            &auras,
            store,
            difficulties,
            caster,
        );
    }
    taken_total_mod.max(0.0)
}

/// C++ `SpellInfo::IsAffected` (`SpellInfo.cpp:1770-1782`) check for an aura effect's
/// `SpellFamilyName` + `EffectSpellClassMask` against a target spell's `SpellClassOptions`.
fn aura_effect_affects_spell_like_cpp(
    class_options: Option<&wow_data::SpellClassOptionsStore>,
    difficulties: Option<&DifficultyStore>,
    aura_spell_id: i32,
    aura_difficulty_id: u8,
    effect_class_mask: [u32; 4],
    target_spell_id: i32,
    target_difficulty_id: u8,
) -> bool {
    let aura_family = class_options
        .and_then(|co| {
            wow_data::spell::resolve_spell_family(
                co,
                aura_spell_id,
                aura_difficulty_id,
                difficulties,
            )
            .ok()
        })
        .map_or(0, |(fam, _)| fam);
    if aura_family == 0 {
        return true;
    }
    let Some((target_family, target_flags)) = class_options.and_then(|co| {
        wow_data::spell::resolve_spell_family(
            co,
            target_spell_id,
            target_difficulty_id,
            difficulties,
        )
        .ok()
    }) else {
        return false;
    };
    if aura_family != target_family {
        return false;
    }
    if effect_class_mask != [0; 4]
        && !(0..4).any(|word| (effect_class_mask[word] & target_flags[word]) != 0)
    {
        return false;
    }
    true
}

/// C++ `Unit::HasAuraTypeWithAffectMask` (`SpellHistory.cpp:451, 457`): returns `true` when any
/// active runtime aura has an enabled `aura_type` effect affecting `(target_spell_id, target_difficulty_id)`.
#[must_use]
pub fn player_has_aura_affecting_spell_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&wow_data::SpellClassOptionsStore>,
    aura_type: i32,
    target_spell_id: i32,
    target_difficulty_id: u8,
) -> bool {
    if auras.is_empty() {
        return false;
    }
    for aura in auras.values() {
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
            if aura_effect_affects_spell_like_cpp(
                class_options,
                difficulties,
                aura.spell_id,
                aura.difficulty_id,
                eff.effect_spell_class_mask,
                target_spell_id,
                target_difficulty_id,
            ) {
                return true;
            }
        }
    }
    false
}

/// Collect active `(misc_value_b_pct, amount)` entries for
/// `SPELL_AURA_MOD_CRIT_CHANCE_VERSUS_TARGET_HEALTH` (`183`, `Unit.cpp:7019-7022`) on a caster.
#[must_use]
pub fn collect_crit_chance_versus_target_health_auras_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
) -> Vec<(i32, i32)> {
    let mut out = Vec::new();
    for aura in auras.values() {
        let Some(effects) = resolve_spell_effects_for_wotlk_aura(
            store,
            aura.spell_id,
            aura.difficulty_id,
            difficulties,
        ) else {
            continue;
        };
        for eff in effects {
            if eff.effect_aura != aura_types::SPELL_AURA_MOD_CRIT_CHANCE_VERSUS_TARGET_HEALTH {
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
            out.push((eff.effect_misc_value_2, amount));
        }
    }
    out
}

/// Evaluate collected `SPELL_AURA_MOD_CRIT_CHANCE_VERSUS_TARGET_HEALTH` (`183`) entries against
/// victim health matching C++ `!target->HealthBelowPct(aurEff->GetMiscValueB())` (`Unit.h:761`).
#[must_use]
pub fn eval_crit_chance_versus_target_health_like_cpp(
    entries: &[(i32, i32)],
    victim_health: u64,
    victim_max_health: u64,
) -> f32 {
    let mut total = 0_i32;
    for &(threshold_pct, amount) in entries {
        let below = if threshold_pct <= 0 {
            false
        } else {
            let threshold = ((victim_max_health as f64) * f64::from(threshold_pct) / 100.0) as u64;
            victim_health < threshold
        };
        if !below {
            total = total.saturating_add(amount);
        }
    }
    total as f32
}

/// Sum victim `SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER_WITH_ABILITIES` (`308`, `Unit.cpp:7011-7014`)
/// matching `aurEff->GetCasterGUID() == caster_guid && aurEff->IsAffectingSpell(spellInfo)`.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn crit_chance_for_caster_with_abilities_like_cpp(
    victim_auras: &HashMap<u8, AuraApplicationLikeCpp>,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&wow_data::SpellClassOptionsStore>,
    caster_guid: ObjectGuid,
    target_spell_id: i32,
    target_difficulty_id: u8,
) -> f32 {
    if victim_auras.is_empty() || caster_guid.is_empty() {
        return 0.0;
    }
    let mut total = 0_i32;
    for aura in victim_auras.values() {
        if aura.caster_guid != caster_guid {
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
            if eff.effect_aura != aura_types::SPELL_AURA_MOD_CRIT_CHANCE_FOR_CASTER_WITH_ABILITIES {
                continue;
            }
            if 1u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            if !aura_effect_affects_spell_like_cpp(
                class_options,
                difficulties,
                aura.spell_id,
                aura.difficulty_id,
                eff.effect_spell_class_mask,
                target_spell_id,
                target_difficulty_id,
            ) {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            total = total.saturating_add(amount);
        }
    }
    total as f32
}

/// Sum an aura modifier across both `applied_aura_types` and DB2-backed
/// `runtime_applications_like_cpp()` without double-counting `(slot, spell_id)` pairs
/// already indexed in `applied_aura_types`.
///
/// Used by C++ `WorldObject::MagicSpellHitResult` (`Object.cpp:2578, 2601`) and
/// `Player::UpdateSpellHitChances` (`StatSystem.cpp:755`) for `55`, `186`, and `287`.
#[must_use]
pub fn total_aura_modifier_including_runtime_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    aura_type: i32,
    required_school_mask: Option<u32>,
) -> i32 {
    let mut total = match required_school_mask {
        Some(mask) => auras.total_aura_modifier_by_misc_mask_like_cpp(aura_type, mask),
        None => auras.total_aura_modifier_like_cpp(aura_type),
    };
    let Some(store) = store else {
        return total;
    };
    let runtime = auras.runtime_applications_like_cpp();
    if runtime.is_empty() {
        return total;
    }
    let applied_entries = auras.applied_aura_types.get(&aura_type);
    for (&slot, aura) in runtime {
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
            if let Some(mask) = required_school_mask {
                let misc = aura
                    .represented_misc_value
                    .unwrap_or(eff.effect_misc_value_1) as u32;
                if misc & mask == 0 {
                    continue;
                }
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            total = total.saturating_add(amount);
        }
    }
    total
}

/// Collect per-effect `SPELL_AURA_MOD_IGNORE_TARGET_RESIST` (`123`) amounts matching
/// `school_mask` from both `applied_aura_types` and non-duplicated DB2 runtime auras
/// for C++ `Unit::SpellDamageBonusTaken` (`Unit.cpp:6848-6854`) and `CalcSpellResistedDamage`.
#[must_use]
pub fn collect_ignore_target_resist_amounts_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    school_mask: u32,
) -> Vec<i32> {
    let aura_type = aura_types::SPELL_AURA_MOD_IGNORE_TARGET_RESIST;
    let mut out = Vec::new();
    let applied_entries = auras.applied_aura_types.get(&aura_type);
    if let Some(list) = applied_entries {
        for applied in list {
            let misc = auras
                .applied_aura_misc_values
                .get(applied)
                .copied()
                .unwrap_or(0) as u32;
            if (misc & school_mask) != 0 {
                out.push(
                    auras
                        .applied_aura_amounts
                        .get(applied)
                        .copied()
                        .unwrap_or(0),
                );
            }
        }
    }
    let Some(store) = store else {
        return out;
    };
    for (&slot, aura) in auras.runtime_applications_like_cpp() {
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
            out.push(amount);
        }
    }
    out
}

/// Multiplicative victim `SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER` (`270`) and
/// `SPELL_AURA_MOD_SPELL_DAMAGE_FROM_CASTER` (`271`) matching C++ 3.4.3
/// `Unit::SpellDamageBonusTaken` (`Unit.cpp:6817-6828`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn victim_caster_filtered_spell_damage_taken_multiplier_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&wow_data::SpellClassOptionsStore>,
    caster_guid: ObjectGuid,
    school_mask: u32,
    target_spell_id: i32,
    target_difficulty_id: u8,
) -> f32 {
    if caster_guid.is_empty() {
        return 1.0;
    }
    let mut mult = 1.0_f32;
    let applied_270 = victim_auras
        .applied_aura_types
        .get(&aura_types::SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER);
    if let Some(list) = applied_270 {
        for applied in list {
            if applied.caster_guid != caster_guid {
                continue;
            }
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
        if aura.caster_guid != caster_guid {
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
        let applied_270_here = applied_270.is_some_and(|list| {
            list.iter()
                .any(|a| a.slot == slot && a.spell_id == aura.spell_id as u32)
        });
        for eff in effects {
            if 1u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            let matches = match eff.effect_aura {
                aura_types::SPELL_AURA_MOD_SCHOOL_MASK_DAMAGE_FROM_CASTER if !applied_270_here => {
                    let misc = aura
                        .represented_misc_value
                        .unwrap_or(eff.effect_misc_value_1) as u32;
                    (misc & school_mask) != 0
                }
                aura_types::SPELL_AURA_MOD_SPELL_DAMAGE_FROM_CASTER => {
                    aura_effect_affects_spell_like_cpp(
                        class_options,
                        difficulties,
                        aura.spell_id,
                        aura.difficulty_id,
                        eff.effect_spell_class_mask,
                        target_spell_id,
                        target_difficulty_id,
                    )
                }
                _ => false,
            };
            if !matches {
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
