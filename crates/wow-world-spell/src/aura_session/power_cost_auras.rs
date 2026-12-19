// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! School- and power-type-filtered spell power-cost aura adjustment
//! (`SpellInfo::CalcPowerCost`, `SpellInfo.cpp:4094-4122, 4166-4168`).

use std::collections::HashMap;

use wow_constants::PowerType;
use wow_data::spell::aura_types;
use wow_data::{DifficultyStore, SpellPowerCostLikeCpp, SpellStore};
use wow_entities::AuraApplicationLikeCpp;

use super::wotlk_aura_effects::resolve_spell_effects_for_wotlk_aura;

/// Adjust computed [`SpellPowerCostLikeCpp`] entries by active `SPELL_AURA_MOD_POWER_COST_SCHOOL`
/// (`73`, flat) and `SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT` (`72`, sequential `CalculatePct`)
/// effects matching C++ 3.4.3 `SpellInfo::CalcPowerCost` (`SpellInfo.cpp:4094-4122, 4166-4168`).
///
/// Skips `PowerType::Health`, requires both `(misc1 & school_mask) != 0` and
/// `(misc2 & (1 << power_type)) != 0`, sorts matching effects by `(slot, effect_index)` for
/// deterministic sequential rounding, and clamps to `0` if the sign flips from the initial cost.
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
                let misc = aura.represented_misc_value.unwrap_or(eff.effect_misc_value_1) as u32;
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
