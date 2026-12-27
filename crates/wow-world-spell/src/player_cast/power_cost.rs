// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Complete C++ 3.4.3 `SpellInfo::CalcPowerCost` (`SpellInfo.cpp:4001-4214`) and
//! `Spell::CheckPower` (`Spell.cpp:7170-7212`) evaluation for Players.

use std::collections::HashSet;

use num_traits::FromPrimitive as _;
use wow_constants::{PowerType, SpellCastResult, SpellModOp, WeaponAttackType};
use wow_data::character_progression::PowerTypeStore;
use wow_data::spell::{SpellPowerCostInfoLikeCpp, attributes, aura_types};
use wow_data::{
    DifficultyStore, SpellClassOptionsStore, SpellInfo, SpellPowerCostLikeCpp,
    SpellShapeshiftFormStore, SpellStore,
};
use wow_entities::Player;

use crate::aura_session::resolve_spell_effects_for_wotlk_aura;

const SPELL_ATTR1_USE_ALL_MANA_LIKE_CPP: u32 = 0x0000_0002;
const SPELL_ATTR3_REQUIRES_MAIN_HAND_WEAPON_LIKE_CPP: u32 = 0x0000_0400;
const SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON_LIKE_CPP: u32 = 0x0100_0000;
const SPELL_ATTR4_WEAPON_SPEED_COST_SCALING_LIKE_CPP: u32 = 0x0000_0400;

/// Bundled immutable catalog references needed by [`calc_player_spell_power_costs_like_cpp`].
#[derive(Clone, Copy, Default)]
pub(crate) struct PlayerPowerCostCatalogsLikeCpp<'a> {
    pub spell_store: Option<&'a SpellStore>,
    pub difficulty_store: Option<&'a DifficultyStore>,
    pub class_options: Option<&'a SpellClassOptionsStore>,
    pub shapeshift_forms: Option<&'a SpellShapeshiftFormStore>,
    pub power_types: Option<&'a PowerTypeStore>,
}

fn calculate_pct_i32_like_cpp(base: i32, pct: f32) -> i32 {
    let raw = (f64::from(base) * f64::from(pct)) / 100.0;
    if !raw.is_finite() {
        return 0;
    }
    raw.trunc().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

fn player_has_aura_spell_like_cpp(player: &Player, spell_id: i32) -> bool {
    let auras = &player.unit().subsystems().auras;
    u32::try_from(spell_id)
        .ok()
        .is_some_and(|id| auras.has_aura_spell_like_cpp(id))
        || auras
            .runtime_applications_like_cpp()
            .values()
            .any(|aura| aura.spell_id == spell_id)
}

fn aura_effect_affects_spell_like_cpp(
    class_options: Option<&SpellClassOptionsStore>,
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
    effect_class_mask == [0; 4]
        || (0..4).any(|word| (effect_class_mask[word] & target_flags[word]) != 0)
}

fn collect_player_school_power_cost_auras_like_cpp(
    player: &Player,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    school_mask: i32,
) -> (Vec<(i32, i32)>, Vec<(i32, i32)>) {
    if school_mask == 0 {
        return (Vec::new(), Vec::new());
    }
    let auras = &player.unit().subsystems().auras;
    let mut flat: Vec<(u8, u32, i32, i32)> = Vec::new();
    let mut pct: Vec<(u8, u32, i32, i32)> = Vec::new();
    let mut seen_flat = HashSet::<(u8, u32)>::new();
    let mut seen_pct = HashSet::<(u8, u32)>::new();

    for (&slot, aura) in auras.runtime_applications_like_cpp() {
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
            if 1_u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            let eff_school_mask = aura
                .represented_misc_value
                .unwrap_or(eff.effect_misc_value_1);
            if eff_school_mask & school_mask == 0 {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points, |r| r.amount);
            if eff.effect_aura == aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL {
                if seen_flat.insert((slot, eff.effect_index)) {
                    flat.push((slot, eff.effect_index, eff.effect_misc_value_2, amount));
                }
            } else if seen_pct.insert((slot, eff.effect_index)) {
                pct.push((slot, eff.effect_index, eff.effect_misc_value_2, amount));
            }
        }
    }

    for (aura_type, seen, target_vec) in [
        (
            aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL,
            &mut seen_flat,
            &mut flat,
        ),
        (
            aura_types::SPELL_AURA_MOD_POWER_COST_SCHOOL_PCT,
            &mut seen_pct,
            &mut pct,
        ),
    ] {
        for (slot, spell_id, effect_mask, misc_override, amount) in
            auras.applied_aura_effects_of_type_like_cpp(aura_type)
        {
            let Ok(spell_id_i32) = i32::try_from(spell_id) else {
                continue;
            };
            let Some(effects) =
                resolve_spell_effects_for_wotlk_aura(store, spell_id_i32, 0, difficulties)
            else {
                continue;
            };
            for eff in effects {
                if eff.effect_aura != aura_type {
                    continue;
                }
                if effect_mask != 0
                    && 1_u32
                        .checked_shl(eff.effect_index)
                        .is_none_or(|bit| effect_mask & bit == 0)
                {
                    continue;
                }
                if !seen.insert((slot, eff.effect_index)) {
                    continue;
                }
                let eff_school_mask = misc_override.unwrap_or(eff.effect_misc_value_1);
                if eff_school_mask & school_mask == 0 {
                    continue;
                }
                target_vec.push((slot, eff.effect_index, eff.effect_misc_value_2, amount));
            }
        }
    }

    flat.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));
    pct.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));
    (
        flat.into_iter()
            .map(|(_, _, mask, amt)| (mask, amt))
            .collect(),
        pct.into_iter()
            .map(|(_, _, mask, amt)| (mask, amt))
            .collect(),
    )
}

fn collect_player_additional_power_cost_auras_like_cpp(
    player: &Player,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    target_spell_id: i32,
    target_difficulty_id: u8,
) -> Vec<(i32, i32)> {
    let aura_type = aura_types::SPELL_AURA_MOD_ADDITIONAL_POWER_COST;
    let auras = &player.unit().subsystems().auras;
    let mut mods: Vec<(u8, u32, i32, i32)> = Vec::new();
    let mut seen = HashSet::<(u8, u32)>::new();

    for (&slot, aura) in auras.runtime_applications_like_cpp() {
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
            if 1_u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            if !seen.insert((slot, eff.effect_index)) {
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
            let power_type_misc = aura
                .represented_misc_value
                .unwrap_or(eff.effect_misc_value_1);
            mods.push((slot, eff.effect_index, power_type_misc, amount));
        }
    }

    for (slot, spell_id, effect_mask, misc_override, amount) in
        auras.applied_aura_effects_of_type_like_cpp(aura_type)
    {
        let Ok(spell_id_i32) = i32::try_from(spell_id) else {
            continue;
        };
        let Some(effects) =
            resolve_spell_effects_for_wotlk_aura(store, spell_id_i32, 0, difficulties)
        else {
            continue;
        };
        for eff in effects {
            if eff.effect_aura != aura_type {
                continue;
            }
            if effect_mask != 0
                && 1_u32
                    .checked_shl(eff.effect_index)
                    .is_none_or(|bit| effect_mask & bit == 0)
            {
                continue;
            }
            if !seen.insert((slot, eff.effect_index)) {
                continue;
            }
            if !aura_effect_affects_spell_like_cpp(
                class_options,
                difficulties,
                spell_id_i32,
                0,
                eff.effect_spell_class_mask,
                target_spell_id,
                target_difficulty_id,
            ) {
                continue;
            }
            let power_type_misc = misc_override.unwrap_or(eff.effect_misc_value_1);
            mods.push((slot, eff.effect_index, power_type_misc, amount));
        }
    }

    mods.sort_unstable_by_key(|&(slot, idx, _, _)| (slot, idx));
    mods.into_iter().map(|(_, _, pt, amt)| (pt, amt)).collect()
}

/// Resolve C++ `Player::GetSpellModValues` (`Player.cpp:21409-21577`) for
/// `SpellModOp::PowerCost0/1/2` (`SpellInfo.cpp:4125-4156`).
fn player_power_cost_spell_mod_values_like_cpp(
    player: &Player,
    store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    target_spell_id: i32,
    target_difficulty_id: u8,
    op: SpellModOp,
    base_cost: i32,
) -> (i32, f32) {
    let Some(co) = class_options else {
        return (0, 1.0);
    };
    let Ok((target_family, target_flags)) = wow_data::spell::resolve_spell_family(
        co,
        target_spell_id,
        target_difficulty_id,
        difficulties,
    ) else {
        return (0, 1.0);
    };
    if target_flags == [0; 4] {
        return (0, 1.0);
    }

    let op_misc = op as i32;
    let auras = &player.unit().subsystems().auras;
    let mut flat_mods: Vec<(u8, u32, i32)> = Vec::new();
    let mut pct_mods: Vec<(u8, u32, i32)> = Vec::new();
    let mut seen_flat = HashSet::<(u8, u32)>::new();
    let mut seen_pct = HashSet::<(u8, u32)>::new();

    for (&slot, aura) in auras.runtime_applications_like_cpp() {
        let Ok((aura_family, _)) = wow_data::spell::resolve_spell_family(
            co,
            aura.spell_id,
            aura.difficulty_id,
            difficulties,
        ) else {
            continue;
        };
        if aura_family != target_family {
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
            if eff.effect_aura != aura_types::SPELL_AURA_ADD_FLAT_MODIFIER
                && eff.effect_aura != aura_types::SPELL_AURA_ADD_PCT_MODIFIER
            {
                continue;
            }
            if 1_u32
                .checked_shl(eff.effect_index)
                .is_none_or(|bit| aura.effect_mask & bit == 0)
            {
                continue;
            }
            let misc = aura
                .represented_misc_value
                .unwrap_or(eff.effect_misc_value_1);
            if misc != op_misc {
                continue;
            }
            if !(0..4).any(|w| (eff.effect_spell_class_mask[w] & target_flags[w]) != 0) {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or_else(|| eff.calc_value_no_caster_like_cpp(), |r| r.amount);
            if amount == 0 {
                continue;
            }
            if eff.effect_aura == aura_types::SPELL_AURA_ADD_FLAT_MODIFIER {
                if seen_flat.insert((slot, eff.effect_index)) {
                    flat_mods.push((slot, eff.effect_index, amount));
                }
            } else if seen_pct.insert((slot, eff.effect_index)) {
                pct_mods.push((slot, eff.effect_index, amount));
            }
        }
    }

    for (aura_type, seen, target_vec) in [
        (
            aura_types::SPELL_AURA_ADD_FLAT_MODIFIER,
            &mut seen_flat,
            &mut flat_mods,
        ),
        (
            aura_types::SPELL_AURA_ADD_PCT_MODIFIER,
            &mut seen_pct,
            &mut pct_mods,
        ),
    ] {
        for (slot, spell_id, effect_mask, misc_override, amount) in
            auras.applied_aura_effects_of_type_like_cpp(aura_type)
        {
            if amount == 0 {
                continue;
            }
            let Ok(spell_id_i32) = i32::try_from(spell_id) else {
                continue;
            };
            let Ok((aura_family, _)) =
                wow_data::spell::resolve_spell_family(co, spell_id_i32, 0, difficulties)
            else {
                continue;
            };
            if aura_family != target_family {
                continue;
            }
            let Some(effects) =
                resolve_spell_effects_for_wotlk_aura(store, spell_id_i32, 0, difficulties)
            else {
                continue;
            };
            for eff in effects {
                if eff.effect_aura != aura_type {
                    continue;
                }
                if effect_mask != 0
                    && 1_u32
                        .checked_shl(eff.effect_index)
                        .is_none_or(|bit| effect_mask & bit == 0)
                {
                    continue;
                }
                if !seen.insert((slot, eff.effect_index)) {
                    continue;
                }
                let misc = misc_override.unwrap_or(eff.effect_misc_value_1);
                if misc != op_misc {
                    continue;
                }
                if !(0..4).any(|w| (eff.effect_spell_class_mask[w] & target_flags[w]) != 0) {
                    continue;
                }
                target_vec.push((slot, eff.effect_index, amount));
            }
        }
    }

    flat_mods.sort_unstable_by_key(|&(slot, idx, _)| (slot, idx));
    pct_mods.sort_unstable_by_key(|&(slot, idx, _)| (slot, idx));

    let total_flat: i32 = flat_mods
        .iter()
        .fold(0_i32, |acc, &(_, _, v)| acc.saturating_add(v));
    let mut total_pct = 1.0_f32;
    if base_cost.saturating_add(total_flat) != 0 {
        for &(_, _, pct) in &pct_mods {
            total_pct *= 1.0 + (pct as f32 / 100.0);
        }
    }
    (total_flat, total_pct)
}

fn player_weapon_speed_cost_scaling_speed_like_cpp(
    player: &Player,
    attributes: &[u32; 15],
    shapeshift_forms: Option<&SpellShapeshiftFormStore>,
) -> u32 {
    let unit_form = u32::from(player.unit().shapeshift_form_id_like_cpp());
    let form_id = if unit_form != 0 {
        unit_form
    } else {
        player.shapeshift_form_id_like_cpp()
    };
    if form_id != 0
        && let Some(form) = shapeshift_forms.and_then(|store| store.get(form_id))
    {
        return u32::try_from(form.combat_round_time).unwrap_or(0);
    }

    let slot = if attributes[3] & SPELL_ATTR3_REQUIRES_MAIN_HAND_WEAPON_LIKE_CPP == 0
        && attributes[3] & SPELL_ATTR3_REQUIRES_OFF_HAND_WEAPON_LIKE_CPP != 0
    {
        WeaponAttackType::OffAttack
    } else {
        WeaponAttackType::BaseAttack
    };
    let raw_speed = player.unit().base_attack_speed()[slot as usize];
    if raw_speed == 0 {
        wow_entities::BASE_ATTACK_TIME_LIKE_CPP
    } else {
        raw_speed
    }
}

#[allow(clippy::too_many_arguments)]
fn calc_single_player_power_cost_like_cpp(
    player: &Player,
    spell_info: &SpellInfo,
    difficulty_id: u8,
    power: &SpellPowerCostInfoLikeCpp,
    optional_cost: bool,
    attributes: &[u32; 15],
    flat_mods: &[(i32, i32)],
    pct_mods: &[(i32, i32)],
    additional_mods: &[(i32, i32)],
    catalogs: PlayerPowerCostCatalogsLikeCpp<'_>,
) -> Option<SpellPowerCostLikeCpp> {
    if power.required_aura_spell_id != 0
        && !player_has_aura_spell_like_cpp(player, power.required_aura_spell_id)
    {
        return None;
    }

    if attributes[1] & SPELL_ATTR1_USE_ALL_MANA_LIKE_CPP != 0 {
        if optional_cost {
            return None;
        }
        if power.power_type == PowerType::Health as i8 {
            return Some(SpellPowerCostLikeCpp {
                power_type: power.power_type,
                amount: player.unit().data().health.min(i32::MAX as u64) as i32,
            });
        }
        let pt = PowerType::from_i8(power.power_type)
            .filter(|&p| !matches!(p, PowerType::None | PowerType::Max))?;
        return Some(SpellPowerCostLikeCpp {
            power_type: power.power_type,
            amount: player.get_power(pt),
        });
    }

    let mut power_cost = if !optional_cost {
        let mut base = power.mana_cost;
        if power.power_cost_pct != 0.0 {
            if power.power_type == PowerType::Health as i8 {
                let max_hp = player.unit().data().max_health.min(i32::MAX as u64) as i32;
                base =
                    base.saturating_add(calculate_pct_i32_like_cpp(max_hp, power.power_cost_pct));
            } else if power.power_type == PowerType::Mana as i8 {
                let create_mana = player.unit().get_create_mana_like_cpp().max(0);
                base = base.saturating_add(calculate_pct_i32_like_cpp(
                    create_mana,
                    power.power_cost_pct,
                ));
            } else {
                let entry = catalogs
                    .power_types?
                    .get_by_power_type_like_cpp(power.power_type)?;
                base = base.saturating_add(calculate_pct_i32_like_cpp(
                    entry.max_base_power,
                    power.power_cost_pct,
                ));
            }
        }
        base
    } else {
        let mut opt = power.optional_cost.min(i32::MAX as u32) as i32;
        for &(misc_power_type, delta) in additional_mods {
            if misc_power_type == i32::from(power.power_type) {
                opt = opt.saturating_add(delta);
            }
        }
        opt
    };

    let initially_negative = power_cost < 0;

    if attributes[4] & SPELL_ATTR4_WEAPON_SPEED_COST_SCALING_LIKE_CPP != 0 {
        let speed = player_weapon_speed_cost_scaling_speed_like_cpp(
            player,
            attributes,
            catalogs.shapeshift_forms,
        );
        power_cost = power_cost.saturating_add((speed / 100).min(i32::MAX as u32) as i32);
    }

    let mut amount = i64::from(power_cost);
    if power.power_type != PowerType::Health as i8
        && let Ok(pt_u32) = u32::try_from(power.power_type)
        && let Some(power_bit) = 1_i32.checked_shl(pt_u32)
    {
        if !optional_cost {
            for &(power_mask, delta) in flat_mods {
                if power_mask & power_bit != 0 {
                    amount = amount.saturating_add(i64::from(delta));
                }
            }
        }
        for &(power_mask, pct) in pct_mods {
            if power_mask & power_bit != 0 {
                amount = amount.saturating_add((amount.saturating_mul(i64::from(pct))) / 100);
            }
        }
    }

    // C++ `SpellInfo.cpp:4125-4156`: apply Player `SpellModOp::PowerCost0/1/2`
    // unless `SPELL_ATTR3_IGNORE_CASTER_MODIFIERS` is set (`SpellInfo.cpp:1786`).
    if attributes[3] & attributes::SPELL_ATTR3_IGNORE_CASTER_MODIFIERS == 0
        && let Some(store) = catalogs.spell_store
        && let Some(mod_op) = match power.order_index {
            0 => Some(SpellModOp::PowerCost0),
            1 => Some(SpellModOp::PowerCost1),
            2 => Some(SpellModOp::PowerCost2),
            _ => None,
        }
    {
        let current_i32 = amount.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        let (flat, pct_mul) = player_power_cost_spell_mod_values_like_cpp(
            player,
            store,
            catalogs.difficulty_store,
            catalogs.class_options,
            spell_info.spell_id,
            difficulty_id,
            mod_op,
            current_i32,
        );
        if !optional_cost {
            if flat != 0 || pct_mul != 1.0 {
                let adjusted =
                    (f64::from(current_i32.saturating_add(flat)) * f64::from(pct_mul)).trunc();
                if adjusted.is_finite() {
                    amount = adjusted.clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i64;
                }
            }
        } else if pct_mul != 1.0 {
            let adjusted = ((current_i32 as f32) * pct_mul).trunc();
            if adjusted.is_finite() {
                amount = adjusted.clamp(f32::from(i16::MIN) * 65536.0, i32::MAX as f32) as i64;
            }
        }
    }

    if initially_negative != (amount < 0) {
        amount = 0;
    }

    Some(SpellPowerCostLikeCpp {
        power_type: power.power_type,
        amount: amount.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
    })
}

/// Complete C++ 3.4.3 `SpellInfo::CalcPowerCost` for a Player (`SpellInfo.cpp:4001-4214`).
pub(crate) fn calc_player_spell_power_costs_like_cpp(
    player: &Player,
    spell_info: &SpellInfo,
    difficulty_id: u8,
    school_mask: i32,
    catalogs: PlayerPowerCostCatalogsLikeCpp<'_>,
) -> Vec<SpellPowerCostLikeCpp> {
    if spell_info.power_costs.is_empty() {
        return Vec::new();
    }

    let attributes = catalogs
        .spell_store
        .and_then(|store| {
            store.misc_attributes_for_difficulty_like_cpp(
                spell_info.spell_id,
                difficulty_id,
                catalogs.difficulty_store,
            )
        })
        .unwrap_or([0_u32; 15]);

    let (flat_mods, pct_mods) = match catalogs.spell_store {
        Some(store) => collect_player_school_power_cost_auras_like_cpp(
            player,
            store,
            catalogs.difficulty_store,
            school_mask,
        ),
        None => (Vec::new(), Vec::new()),
    };
    let additional_mods = match catalogs.spell_store {
        Some(store) => collect_player_additional_power_cost_auras_like_cpp(
            player,
            store,
            catalogs.difficulty_store,
            catalogs.class_options,
            spell_info.spell_id,
            difficulty_id,
        ),
        None => Vec::new(),
    };

    let mut costs: Vec<SpellPowerCostLikeCpp> = Vec::with_capacity(spell_info.power_costs.len());
    let get_or_create_cost = |costs: &mut Vec<SpellPowerCostLikeCpp>, power_type: i8| -> usize {
        if let Some(idx) = costs.iter().position(|c| c.power_type == power_type) {
            idx
        } else {
            costs.push(SpellPowerCostLikeCpp {
                power_type,
                amount: 0,
            });
            costs.len() - 1
        }
    };

    for power in &spell_info.power_costs {
        if let Some(cost) = calc_single_player_power_cost_like_cpp(
            player,
            spell_info,
            difficulty_id,
            power,
            false,
            &attributes,
            &flat_mods,
            &pct_mods,
            &additional_mods,
            catalogs,
        ) {
            let idx = get_or_create_cost(&mut costs, cost.power_type);
            costs[idx].amount = costs[idx].amount.saturating_add(cost.amount);
        }

        if let Some(opt_cost) = calc_single_player_power_cost_like_cpp(
            player,
            spell_info,
            difficulty_id,
            power,
            true,
            &attributes,
            &flat_mods,
            &pct_mods,
            &additional_mods,
            catalogs,
        ) {
            let idx = get_or_create_cost(&mut costs, opt_cost.power_type);
            let current_power = PowerType::from_i8(opt_cost.power_type)
                .filter(|&pt| !matches!(pt, PowerType::Health | PowerType::None | PowerType::Max))
                .map_or(0, |pt| player.get_power(pt));
            let remaining_power = current_power.saturating_sub(costs[idx].amount);
            if remaining_power > 0 {
                costs[idx].amount = costs[idx]
                    .amount
                    .saturating_add(opt_cost.amount.min(remaining_power));
            }
        }
    }

    costs
}

/// Complete C++ 3.4.3 `Spell::CheckPower` for a Player (`Spell.cpp:7170-7212`).
///
/// - `PowerType::Health`: rejects with `SpellCastResult::CasterAurastate` when
///   `int64(GetHealth()) <= cost.Amount`.
/// - Unknown / `None` / `Max` power type: rejects with `SpellCastResult::Unknown`.
/// - Valid power type: rejects with `SpellCastResult::NoPower` when `GetPower(pt) < cost.Amount`.
pub(crate) fn check_player_spell_power_costs_like_cpp(
    player: &Player,
    costs: &[SpellPowerCostLikeCpp],
) -> Result<(), SpellCastResult> {
    for cost in costs {
        if cost.power_type == PowerType::Health as i8 {
            if (player.unit().data().health as i64) <= i64::from(cost.amount) {
                return Err(SpellCastResult::CasterAurastate);
            }
            continue;
        }
        let Some(power_type) = PowerType::from_i8(cost.power_type)
            .filter(|&pt| !matches!(pt, PowerType::None | PowerType::Max))
        else {
            return Err(SpellCastResult::Unknown);
        };
        if player.get_power(power_type) < cost.amount {
            return Err(SpellCastResult::NoPower);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../unit_tests/player_power_cost_tests_p2_178.rs"]
mod tests;
