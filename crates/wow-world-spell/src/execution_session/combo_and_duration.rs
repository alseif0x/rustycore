// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.196: Live Rogue/Druid Combo Point finisher scaling,
//! `WorldObject::CalcSpellDuration`, `WorldObject::ModSpellDuration`,
//! `SPELL_ATTR1_DISCOUNT_POWER_ON_MISS` (`SpellModOp::PowerCostOnMiss`),
//! and `SPELL_EFFECT_ADD_COMBO_POINTS` (`SMSG_POWER_UPDATE`).
//!
//! C++ 3.4.3 anchors (`/home/server/woltk-trinity-legacy`):
//! - `SpellInfo.cpp:495-561` (`SpellEffectInfo::CalcValue` — `PointsPerResource` /
//!   `Scaling.ResourceCoefficient`)
//! - `Object.cpp:2364-2466` (`WorldObject::CalcSpellDuration` & `WorldObject::ModSpellDuration`)
//! - `SpellAuras.cpp:874-895, 915-916` (`Aura::CalcMaxDuration`, `SpellModOp::Duration`,
//!   `SPELL_ATTR8_HASTE_AFFECTS_DURATION`)
//! - `Spell.cpp:3819, 5401-5416` (`Spell::TakePower`, `SPELL_ATTR1_DISCOUNT_POWER_ON_MISS`)
//! - `SpellEffects.cpp:3164-3181` (`Spell::EffectAddComboPoints`)
//!
//! Explicit behavior contract (`AGENTS.md` Rule 4):
//! In `woltk-trinity-legacy`, `Spell::TakePower()` (`Spell.cpp:3819`) zeroes
//! `POWER_COMBO_POINTS` before `handle_immediate()` runs `SpellEffectInfo::CalcValue()`,
//! while `SpellInfo.cpp:553` still reads live `casterUnit->GetPower(POWER_COMBO_POINTS)`.
//! RustyCore reads the consumed `PowerType::ComboPoints` captured in
//! `SpellCastMetadata::consumed_power_costs_like_cpp` first, falling back to live
//! `GetPower(ComboPoints)` only when no combo-point cost was debited (e.g. triggered spells).

use num_traits::FromPrimitive;
use tracing::debug;
use wow_constants::{PowerType, SpellModOp};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes, aura_types, spell_effect_types};
use wow_entities::{
    AppliedAuraRef, AuraSubsystem, RepresentedAuraEffectAmountLikeCpp, SpellCastMetadata,
    VisibleAuraEffectAmountLikeCpp,
};
use wow_packet::packets::combat::PowerUpdate;

use super::SpellExecutionHostLikeCpp;
use crate::effect_session::apply_player_spell_mod_like_cpp;

/// Fallback duration (30 s) when `SpellDuration.db2` or `DurationIndex` is absent
/// in lightweight unit tests.
pub(super) const FALLBACK_AURA_DURATION_MS_LIKE_CPP: u32 = 30_000;

/// C++ `SPELLFAMILY_POTION` (`SharedDefines.h`).
const SPELLFAMILY_POTION_LIKE_CPP: u8 = 13;
/// C++ `SPELL_GROUP_ELIXIR_BATTLE` (`SpellMgr.h:350`).
const SPELL_GROUP_ELIXIR_BATTLE_LIKE_CPP: u32 = 1;
/// C++ `SPELL_GROUP_ELIXIR_GUARDIAN` (`SpellMgr.h:351`).
const SPELL_GROUP_ELIXIR_GUARDIAN_LIKE_CPP: u32 = 2;
/// C++ Mixology passive aura (`Object.cpp:2459`).
const SPELL_MIXOLOGY_AURA_LIKE_CPP: i32 = 53_042;
/// Default WotLK maximum combo points when `PowerType.db2` is absent in unit tests.
const DEFAULT_MAX_COMBO_POINTS_LIKE_CPP: i32 = 5;

/// Resolve combo points available for `SpellEffectInfo::CalcValue` (`SpellInfo.cpp:551-555`).
///
/// Honors the explicit P2.196 contract: reads `consumed_power_costs_like_cpp` first
/// (preserved across `TakePower`), falling back to live `PowerType::ComboPoints` only
/// when no combo-point cost entry was debited by `TakePower`.
pub(super) fn resolve_combo_points_for_cast_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    caster_guid: ObjectGuid,
    metadata: SpellCastMetadata,
) -> i32 {
    if let Some(consumed) = metadata
        .consumed_power_costs_like_cpp
        .amount_for_power_type(PowerType::ComboPoints as i8)
    {
        return consumed.max(0);
    }
    if Some(caster_guid) != host.player_guid() {
        return 0;
    }
    host.core()
        .canonical_player_snapshot_like_cpp(|player| {
            if player
                .unit()
                .get_power_index(PowerType::ComboPoints)
                .is_some()
            {
                player.get_power(PowerType::ComboPoints).max(0)
            } else {
                0
            }
        })
        .unwrap_or(0)
}

/// Pure C++ `SpellEffectInfo::CalcValue` combo-point bonus step (`SpellInfo.cpp:501, 527-555`).
pub fn apply_combo_points_to_effect_value_like_cpp(
    base_points: i32,
    scaling_coefficient: f32,
    points_per_resource: f32,
    resource_coefficient: f32,
    combo_points: i32,
) -> i32 {
    if combo_points <= 0 {
        return base_points;
    }
    let combo_damage = if scaling_coefficient != 0.0 && resource_coefficient != 0.0 {
        f64::from(resource_coefficient) * f64::from(base_points)
    } else {
        f64::from(points_per_resource)
    };
    if combo_damage == 0.0 {
        return base_points;
    }
    let scaled = f64::from(base_points) + combo_damage * f64::from(combo_points);
    scaled
        .round()
        .clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

/// Resolve combo-point-scaled base points for one spell effect (`SpellInfo.cpp:495-561`).
#[allow(clippy::too_many_arguments)]
pub(super) fn calc_combo_scaled_effect_base_points_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    spell_difficulty_id: u8,
    effect_index: u32,
    raw_base_points: i32,
    caster_guid: ObjectGuid,
    metadata: SpellCastMetadata,
) -> i32 {
    let (points_per_resource, resource_coeff) = {
        let hub = host.hub_ref();
        let Some(store) = hub.catalogs.spell_store() else {
            return raw_base_points;
        };
        (
            store.effect_points_per_resource_like_cpp(spell_id, spell_difficulty_id, effect_index),
            store.effect_resource_coefficient_like_cpp(spell_id, spell_difficulty_id, effect_index),
        )
    };
    let scaling_coeff = spell_info
        .effects()
        .iter()
        .find(|e| e.effect_index == effect_index)
        .and_then(|e| e.polarity_metadata)
        .map_or(0.0, |m| m.scaling_coefficient);
    if points_per_resource == 0.0 && (scaling_coeff == 0.0 || resource_coeff == 0.0) {
        return raw_base_points;
    }
    let cp = resolve_combo_points_for_cast_like_cpp(host, caster_guid, metadata);
    apply_combo_points_to_effect_value_like_cpp(
        raw_base_points,
        scaling_coeff,
        points_per_resource,
        resource_coeff,
        cp,
    )
}

/// Pure C++ `WorldObject::CalcSpellDuration` combo-point interpolation (`Object.cpp:2364-2401`).
pub fn interpolate_combo_spell_duration_ms_like_cpp(
    minduration: i32,
    maxduration: i32,
    base_combo_cost: i32,
    consumed_combo_points: i32,
) -> i32 {
    if minduration <= 0
        || minduration == maxduration
        || base_combo_cost <= 0
        || consumed_combo_points <= 0
    {
        return minduration;
    }
    let duration_per_cp = (maxduration - minduration) as f32 / base_combo_cost as f32;
    minduration.saturating_add((duration_per_cp * consumed_combo_points as f32) as i32)
}

/// Pure C++ `AddPct(int32&, int32)` helper (`Util.h`) used by `WorldObject::ModSpellDuration`.
#[inline]
pub fn add_pct_duration_ms_like_cpp(base: i32, pct: i32) -> i32 {
    if pct == 0 {
        return base;
    }
    let delta = (f64::from(base) * f64::from(pct) / 100.0) as i32;
    base.saturating_add(delta)
}

/// Pure C++ `WorldObject::ModSpellDuration` reduction step (`Object.cpp:2428-2445`).
///
/// Combines stacking (`232` / `245`) and non-stacking (`234` / `246`) negative modifiers
/// via `min(sum_always, max_neg_not_stack)` rather than adding them together.
pub fn apply_negative_duration_mods_like_cpp(
    mut duration: i32,
    mech_always: i32,
    mech_not_stack: i32,
    dispel_always: i32,
    dispel_not_stack: i32,
) -> i32 {
    let mech_mod = mech_always.min(mech_not_stack);
    if mech_mod != 0 {
        duration = add_pct_duration_ms_like_cpp(duration, mech_mod);
    }
    let dispel_mod = dispel_always.min(dispel_not_stack);
    if dispel_mod != 0 {
        duration = add_pct_duration_ms_like_cpp(duration, dispel_mod);
    }
    duration.max(0)
}

/// Collect `(mech_always, mech_not_stack, dispel_always, dispel_not_stack)` duration
/// modifiers from a target unit's `AuraSubsystem` (checking both `applied_aura_types`
/// and non-duplicated DB2 `runtime_applications_like_cpp`).
fn collect_target_duration_mods_like_cpp(
    auras: &AuraSubsystem,
    spell_store: Option<&wow_data::SpellStore>,
    difficulties: Option<&wow_data::DifficultyStore>,
    mechanic_mask: u64,
    dispel_type: u32,
) -> (i32, i32, i32, i32) {
    let mut mech_always: i32 = 0;
    let mut mech_not_stack: i32 = 0;
    let mut dispel_always: i32 = 0;
    let mut dispel_not_stack: i32 = 0;
    let mut seen_slots: Vec<(u8, u32)> = Vec::new();

    let mut visit = |aura_type: i32, misc: i32, amount: i32| match aura_type {
        aura_types::SPELL_AURA_MECHANIC_DURATION_MOD => {
            if let Ok(bit) = u32::try_from(misc)
                && bit < 64
                && (mechanic_mask & (1u64 << bit)) != 0
            {
                mech_always = mech_always.saturating_add(amount);
            }
        }
        aura_types::SPELL_AURA_MECHANIC_DURATION_MOD_NOT_STACK => {
            if let Ok(bit) = u32::try_from(misc)
                && bit < 64
                && (mechanic_mask & (1u64 << bit)) != 0
                && amount < mech_not_stack
            {
                mech_not_stack = amount;
            }
        }
        aura_types::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL => {
            if dispel_type > 0 && misc == dispel_type as i32 {
                dispel_always = dispel_always.saturating_add(amount);
            }
        }
        aura_types::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL_NOT_STACK => {
            if dispel_type > 0 && misc == dispel_type as i32 && amount < dispel_not_stack {
                dispel_not_stack = amount;
            }
        }
        _ => {}
    };

    for &aura_type in &[
        aura_types::SPELL_AURA_MECHANIC_DURATION_MOD,
        aura_types::SPELL_AURA_MECHANIC_DURATION_MOD_NOT_STACK,
        aura_types::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL,
        aura_types::SPELL_AURA_MOD_AURA_DURATION_BY_DISPEL_NOT_STACK,
    ] {
        if let Some(refs) = auras.applied_aura_types.get(&aura_type) {
            for r in refs {
                let amount = auras.applied_aura_amounts.get(r).copied().unwrap_or(0);
                let misc = auras.applied_aura_misc_values.get(r).copied().unwrap_or(0);
                seen_slots.push((r.slot, r.effect_mask));
                visit(aura_type, misc, amount);
            }
        }
    }

    if let Some(store) = spell_store {
        for app in auras.runtime_applications_like_cpp().values() {
            let Some(effects) = store
                .effects_for_difficulty_like_cpp(app.spell_id, app.difficulty_id, difficulties)
                .filter(|s| !s.is_empty())
                .or_else(|| store.get(app.spell_id).map(wow_data::SpellInfo::effects))
            else {
                continue;
            };
            for eff in effects {
                let bit = 1u32.checked_shl(eff.effect_index).unwrap_or(0);
                if bit == 0 || (app.effect_mask & bit) == 0 {
                    continue;
                }
                if seen_slots
                    .iter()
                    .any(|&(slot, mask)| slot == app.slot && (mask & bit) != 0)
                {
                    continue;
                }
                let amount = app
                    .represented_effect_amounts
                    .iter()
                    .find(|a| u32::from(a.effect_index) == eff.effect_index)
                    .map_or(eff.effect_base_points, |a| a.amount);
                visit(eff.effect_aura, eff.effect_misc_value_1, amount);
            }
        }
    }

    (mech_always, mech_not_stack, dispel_always, dispel_not_stack)
}

/// Compute `SpellInfo::GetSpellMechanicMaskByEffectMask` (`SpellInfo.cpp`) for
/// `WorldObject::ModSpellDuration`.
fn mechanic_mask_for_effect_mask_like_cpp(
    spell_store: Option<&wow_data::SpellStore>,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    difficulty_id: u8,
    difficulties: Option<&wow_data::DifficultyStore>,
    effect_mask: u32,
) -> u64 {
    let mut mask = 0u64;
    if let Some(store) = spell_store
        && let Some(meta) =
            store.hit_metadata_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
        && let Ok(mech) = u32::try_from(meta.spell_mechanic)
        && mech > 0
        && mech < 64
    {
        mask |= 1u64 << mech;
    }
    for eff in spell_info.effects() {
        let bit = 1u32.checked_shl(eff.effect_index).unwrap_or(0);
        if (effect_mask == 0 || (effect_mask & bit) != 0)
            && let Ok(mech) = u32::try_from(eff.effect_mechanic)
            && mech > 0
            && mech < 64
        {
            mask |= 1u64 << mech;
        }
    }
    mask
}

/// Resolve full C++ `Aura::CalcMaxDuration` -> `WorldObject::CalcSpellDuration` ->
/// `SpellModOp::Duration` -> `SPELL_ATTR8_HASTE_AFFECTS_DURATION` ->
/// `WorldObject::ModSpellDuration` duration in ms for a player or creature aura.
///
/// Preserves the 30 s fallback (`FALLBACK_AURA_DURATION_MS_LIKE_CPP`) when
/// `SpellDuration.db2` or `DurationIndex` is absent in lightweight unit tests.
#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_effective_aura_duration_ms_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    spell_difficulty_id: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_mask: u32,
    metadata: SpellCastMetadata,
) -> u32 {
    let (minduration, maxduration, attrs, dispel_type, spell_family_name, max_base_combo) = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let store = hub.catalogs.spell_store().map(AsRef::as_ref);
        let duration_index = store
            .and_then(|s| {
                s.duration_index_for_difficulty_like_cpp(
                    spell_id,
                    spell_difficulty_id,
                    difficulties,
                )
            })
            .unwrap_or(0);
        let dur_store = hub.catalogs.spell_catalogs.spell_duration_store.as_deref();
        let min_ms = wow_data::spell_duration_ms_like_cpp(u32::from(duration_index), dur_store);
        let max_ms = wow_data::spell_max_duration_ms_like_cpp(u32::from(duration_index), dur_store);
        let attrs = store
            .and_then(|s| {
                s.misc_attributes_for_difficulty_like_cpp(
                    spell_id,
                    spell_difficulty_id,
                    difficulties,
                )
            })
            .unwrap_or([0; 15]);
        let dispel_type = store.map_or(0, |s| {
            s.dispel_type_for_difficulty_like_cpp(spell_id, spell_difficulty_id, difficulties)
        });
        let family = u32::try_from(spell_id)
            .ok()
            .and_then(|id| {
                hub.catalogs
                    .spell_class_options_store()
                    .and_then(|co| co.entry_for_spell_like_cpp(id))
                    .map(|e| e.spell_class_set)
            })
            .unwrap_or(0);
        let max_base_combo = hub
            .catalogs
            .power_type_store_like_cpp()
            .and_then(|s| s.get_by_power_type_like_cpp(PowerType::ComboPoints as i8))
            .map_or(DEFAULT_MAX_COMBO_POINTS_LIKE_CPP, |e| e.max_base_power);
        (min_ms, max_ms, attrs, dispel_type, family, max_base_combo)
    };

    if minduration <= 0 {
        return FALLBACK_AURA_DURATION_MS_LIKE_CPP;
    }

    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    let caster_is_session_player = caster_guid == player_guid && !player_guid.is_empty();

    // 1. C++ `WorldObject::CalcSpellDuration` (`Object.cpp:2364-2401`).
    let mut duration = minduration;
    if maxduration != minduration && caster_is_session_player {
        let consumed_cp = metadata
            .consumed_power_costs_like_cpp
            .amount_for_power_type(PowerType::ComboPoints as i8);
        if let Some(cp) = consumed_cp
            && cp > 0
        {
            let matching_row = host.core().canonical_player_snapshot_like_cpp(|player| {
                let auras = &player.unit().subsystems().auras;
                spell_info
                    .power_costs
                    .iter()
                    .find(|row| {
                        row.power_type == PowerType::ComboPoints as i8
                            && (row.required_aura_spell_id == 0
                                || auras
                                    .runtime_applications_like_cpp()
                                    .values()
                                    .any(|a| a.spell_id == row.required_aura_spell_id as i32))
                    })
                    .cloned()
            });
            if let Some(Some(row)) = matching_row {
                let mut base_combo_cost = row
                    .mana_cost
                    .saturating_add(row.optional_cost.min(i32::MAX as u32) as i32);
                if row.power_cost_pct != 0.0 {
                    let pct_part =
                        (f64::from(max_base_combo) * f64::from(row.power_cost_pct) / 100.0) as i32;
                    base_combo_cost = base_combo_cost.saturating_add(pct_part);
                }
                duration = interpolate_combo_spell_duration_ms_like_cpp(
                    minduration,
                    maxduration,
                    base_combo_cost,
                    cp,
                );
            }
        }
    }

    // 2. C++ `Aura::CalcMaxDuration` `SpellModOp::Duration` (`SpellAuras.cpp:891-892`).
    if caster_is_session_player && duration > 0 {
        duration =
            apply_player_spell_mod_like_cpp(host, spell_id, SpellModOp::Duration, duration as f32)
                .round()
                .max(0.0) as i32;
    }

    // 3. C++ `SPELL_ATTR8_HASTE_AFFECTS_DURATION` (`SpellAuras.cpp:915-916`).
    if (attrs[8] & attributes::SPELL_ATTR8_HASTE_AFFECTS_DURATION) != 0 && duration > 0 {
        let mod_cast_speed = if caster_is_session_player {
            host.core()
                .canonical_player_snapshot_like_cpp(|p| p.unit().data().mod_casting_speed)
                .unwrap_or(1.0)
        } else {
            1.0
        };
        if mod_cast_speed > 0.0 && (mod_cast_speed - 1.0).abs() > 1e-5 {
            duration = ((duration as f32) * mod_cast_speed).max(1.0) as i32;
        }
    }

    // 4. C++ `WorldObject::ModSpellDuration` (`Object.cpp:2403-2466`).
    if (attrs[7] & attributes::SPELL_ATTR7_NO_TARGET_DURATION_MOD) == 0 && duration > 0 {
        let is_positive = wow_data::represented_spell_is_positive_like_cpp(spell_info);
        if !is_positive {
            let hub = host.hub_ref();
            let store = hub.catalogs.spell_store().map(AsRef::as_ref);
            let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
            let mechanic_mask = mechanic_mask_for_effect_mask_like_cpp(
                store,
                spell_info,
                spell_id,
                spell_difficulty_id,
                difficulties,
                effect_mask,
            );
            let (mech_always, mech_not_stack, dispel_always, dispel_not_stack) =
                if target_guid == player_guid || target_guid.is_empty() {
                    host.core()
                        .canonical_player_snapshot_like_cpp(|player| {
                            collect_target_duration_mods_like_cpp(
                                &player.unit().subsystems().auras,
                                store,
                                difficulties,
                                mechanic_mask,
                                dispel_type,
                            )
                        })
                        .unwrap_or((0, 0, 0, 0))
                } else if target_guid.is_any_type_creature() {
                    host.core()
                        .with_represented_creature_like_cpp(target_guid, |creature| {
                            collect_target_duration_mods_like_cpp(
                                &creature.unit().subsystems().auras,
                                store,
                                difficulties,
                                mechanic_mask,
                                dispel_type,
                            )
                        })
                        .unwrap_or((0, 0, 0, 0))
                } else {
                    (0, 0, 0, 0)
                };
            duration = apply_negative_duration_mods_like_cpp(
                duration,
                mech_always,
                mech_not_stack,
                dispel_always,
                dispel_not_stack,
            );
        } else if (target_guid == player_guid || target_guid.is_empty())
            && spell_family_name == SPELLFAMILY_POTION_LIKE_CPP
            && let Ok(spell_u32) = u32::try_from(spell_id)
        {
            // Mixology (`Object.cpp:2452-2462`): double elixir duration when
            // target has aura 53042 and knows the elixir creation spell (`effect0.trigger_spell`).
            let is_elixir = {
                let cats = &host.hub_ref().catalogs;
                cats.is_spell_member_of_spell_group_like_cpp(
                    spell_u32,
                    SPELL_GROUP_ELIXIR_BATTLE_LIKE_CPP,
                ) || cats.is_spell_member_of_spell_group_like_cpp(
                    spell_u32,
                    SPELL_GROUP_ELIXIR_GUARDIAN_LIKE_CPP,
                )
            };
            if is_elixir {
                let trigger_spell = spell_info
                    .effects()
                    .first()
                    .map_or(0, |e| e.effect_trigger_spell);
                let has_mixology_aura = host
                    .core()
                    .canonical_player_snapshot_like_cpp(|player| {
                        player
                            .unit()
                            .subsystems()
                            .auras
                            .runtime_applications_like_cpp()
                            .values()
                            .any(|a| a.spell_id == SPELL_MIXOLOGY_AURA_LIKE_CPP)
                    })
                    .unwrap_or(false);
                let knows_recipe = trigger_spell == 0
                    || host
                        .with_player_spell_runtime_like_cpp(|rt| {
                            rt.known_spells_like_cpp().contains(&trigger_spell)
                        })
                        .unwrap_or(false);
                if has_mixology_aura && knows_recipe {
                    duration = duration.saturating_mul(2);
                }
            }
        }
    }

    duration.max(0) as u32
}

/// Stamp combo-point-scaled per-effect amounts onto an applied player or creature aura
/// (e.g. Rupture, Rip, Envenom, Savage Roar) so periodic ticks and aura modifiers use
/// the scaled `PointsPerResource` values rather than static DB2 `effect_base_points`.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_combo_scaled_aura_amounts_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    spell_difficulty_id: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    effect_mask: u32,
    metadata: SpellCastMetadata,
) {
    let cp = resolve_combo_points_for_cast_like_cpp(host, caster_guid, metadata);
    if cp <= 0 {
        return;
    }
    let mut scaled_effects: Vec<(u8, i32)> = Vec::new();
    let mut any_changed = false;
    for eff in spell_info.effects().iter().filter(|e| {
        e.effect == spell_effect_types::SPELL_EFFECT_APPLY_AURA
            && 1u32
                .checked_shl(e.effect_index)
                .is_some_and(|bit| effect_mask & bit != 0)
    }) {
        let scaled = calc_combo_scaled_effect_base_points_like_cpp(
            host,
            spell_info,
            spell_id,
            spell_difficulty_id,
            eff.effect_index,
            eff.effect_base_points,
            caster_guid,
            metadata,
        );
        if scaled != eff.effect_base_points {
            any_changed = true;
        }
        if let Ok(idx_u8) = u8::try_from(eff.effect_index) {
            scaled_effects.push((idx_u8, scaled));
        }
    }
    if !any_changed || scaled_effects.is_empty() {
        return;
    }

    let player_guid = host.player_guid().unwrap_or(ObjectGuid::EMPTY);
    if target_guid == player_guid || target_guid.is_empty() {
        let _ = host.core().with_owned_player_mut_like_cpp(|player| {
            let existing = player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .find(|a| a.spell_id == spell_id && a.caster_guid == caster_guid)
                .cloned();
            if let Some(mut app) = existing {
                app.represented_effect_amounts = scaled_effects
                    .iter()
                    .map(
                        |&(effect_index, amount)| RepresentedAuraEffectAmountLikeCpp {
                            effect_index,
                            amount,
                        },
                    )
                    .collect();
                player.insert_player_visible_aura_like_cpp(app);
            }
        });
    } else if target_guid.is_any_type_creature()
        && let Ok(spell_u32) = u32::try_from(spell_id)
    {
        let _ =
            host.core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                    let auras = &mut creature.unit_mut().subsystems_mut().auras;
                    let aura_ref = wow_entities::AuraRef::new(spell_u32, caster_guid);
                    let stacks = auras
                        .loaded_aura_state_like_cpp(aura_ref)
                        .map_or(1u8, |s| s.stack_amount.max(1));
                    let slot = auras
                        .applied_auras
                        .iter()
                        .find(|a| a.spell_id == spell_u32 && a.caster_guid == caster_guid)
                        .map(|a| a.slot);
                    let Some(slot) = slot else {
                        return;
                    };
                    for &(idx, per_stack) in &scaled_effects {
                        let total = per_stack.saturating_mul(i32::from(stacks));
                        let eff_ref = AppliedAuraRef::new(
                            spell_u32,
                            caster_guid,
                            slot,
                            1u32 << u32::from(idx),
                        );
                        auras.applied_aura_amounts.insert(eff_ref, total);
                    }
                    if let Some(vis) = auras.visible_aura_applications_like_cpp.get_mut(&slot) {
                        vis.effect_amounts = scaled_effects
                            .iter()
                            .map(
                                |&(effect_index, per_stack)| VisibleAuraEffectAmountLikeCpp {
                                    effect_index,
                                    amount: per_stack.saturating_mul(i32::from(stacks)),
                                },
                            )
                            .collect();
                    }
                });
    }
}

/// C++ `Spell::EffectAddComboPoints` (`SpellEffects.cpp:3164-3181`):
/// requires a non-empty unit target, positive `base_points`, and a landed spell
/// (no miss recorded on the primary target); clamps to max combo points (`>= 5`)
/// and emits `SMSG_POWER_UPDATE` + `UpdateObject` VALUES strictly outside locks.
pub(super) fn apply_add_combo_points_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    base_points: i32,
    target_guid: ObjectGuid,
    player_guid: ObjectGuid,
) {
    if base_points <= 0 || target_guid.is_empty() {
        return;
    }
    if host
        .split_spell_state_ref()
        .0
        .cast_primary_target_missed_like_cpp()
    {
        debug!(
            spell_id,
            "SPELL_EFFECT_ADD_COMBO_POINTS skipped due to cast miss"
        );
        return;
    }
    let mutation = host.core().mutate_canonical_player_like_cpp(|player| {
        let unit = player.unit_mut();
        if unit.get_power_index(PowerType::ComboPoints).is_none() {
            return None;
        }
        let cur = unit.get_power(PowerType::ComboPoints);
        let max_cp = unit
            .get_max_power(PowerType::ComboPoints)
            .max(DEFAULT_MAX_COMBO_POINTS_LIKE_CPP);
        let next = cur.saturating_add(base_points).min(max_cp);
        if next == cur {
            return None;
        }
        unit.set_power(PowerType::ComboPoints, next);
        Some((cur, next, player.values_update(true)))
    });
    if let Some(Some((cur, next, update))) = mutation {
        debug!(spell_id, cur, next, "SPELL_EFFECT_ADD_COMBO_POINTS applied");
        host.send_packet(&PowerUpdate {
            guid: player_guid,
            powers: vec![(next, PowerType::ComboPoints as u8)],
        });
        host.core().send_player_values_update_like_cpp(&update);
    }
}

/// C++ `Spell::TakePower` `SPELL_ATTR1_DISCOUNT_POWER_ON_MISS` (`Spell.cpp:5401-5416`):
/// when the primary target missed and the spell carries `SPELL_ATTR1_DISCOUNT_POWER_ON_MISS`,
/// applies `SpellModOp::PowerCostOnMiss` to each consumed power cost and refunds the
/// difference (`taken - discounted`) back to the player with `SMSG_POWER_UPDATE`.
pub(super) fn maybe_refund_power_cost_on_miss_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    spell_difficulty_id: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    metadata: SpellCastMetadata,
) {
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    if caster_guid != player_guid
        || target_guid.is_empty()
        || metadata.consumed_power_costs_like_cpp.is_empty()
        || !host
            .split_spell_state_ref()
            .0
            .cast_primary_target_missed_like_cpp()
    {
        return;
    }
    let has_discount_attr = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        hub.catalogs.spell_store().is_some_and(|s| {
            s.has_attribute_for_difficulty_like_cpp(
                spell_id,
                spell_difficulty_id,
                difficulties,
                1,
                attributes::SPELL_ATTR1_DISCOUNT_POWER_ON_MISS,
            )
        })
    };
    if !has_discount_attr {
        return;
    }

    let mut refunds: Vec<(i8, i32)> = Vec::new();
    for &(power_raw, taken_amount) in metadata.consumed_power_costs_like_cpp.as_slice() {
        if taken_amount <= 0 {
            continue;
        }
        let discounted = apply_player_spell_mod_like_cpp(
            host,
            spell_id,
            SpellModOp::PowerCostOnMiss,
            taken_amount as f32,
        )
        .round()
        .max(0.0) as i32;
        if discounted < taken_amount {
            refunds.push((power_raw, taken_amount - discounted));
        }
    }
    if refunds.is_empty() {
        return;
    }

    let outcome = host.core().mutate_canonical_player_like_cpp(|player| {
        let mut updated_powers: Vec<(i32, u8)> = Vec::new();
        for &(power_raw, refund) in &refunds {
            if power_raw == PowerType::Health as i8 {
                let cur = player.unit().data().health;
                let max_hp = player.unit().data().max_health;
                let next = cur.saturating_add(refund.max(0) as u64).min(max_hp);
                if next != cur {
                    player.unit_mut().set_health(next);
                }
                continue;
            }
            let Some(pt) = PowerType::from_i8(power_raw)
                .filter(|&p| !matches!(p, PowerType::None | PowerType::Max))
            else {
                continue;
            };
            if player.unit().get_power_index(pt).is_none() {
                continue;
            }
            let cur = player.get_power(pt);
            let max_val = player.get_max_power(pt);
            let next = cur.saturating_add(refund).min(max_val.max(cur));
            if next != cur {
                player.unit_mut().set_power(pt, next);
                updated_powers.push((next, pt as u8));
            }
        }
        (!updated_powers.is_empty()).then(|| (updated_powers, player.values_update(true)))
    });
    if let Some(Some((updated_powers, update))) = outcome {
        debug!(
            spell_id,
            ?updated_powers,
            "SPELL_ATTR1_DISCOUNT_POWER_ON_MISS refunded power"
        );
        host.send_packet(&PowerUpdate {
            guid: player_guid,
            powers: updated_powers,
        });
        host.core().send_player_values_update_like_cpp(&update);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_value_and_duration_math_match_cpp_formulas() {
        assert_eq!(
            apply_combo_points_to_effect_value_like_cpp(100, 0.0, 50.0, 0.0, 5),
            350
        );
        assert_eq!(
            apply_combo_points_to_effect_value_like_cpp(100, 0.0, 50.0, 0.0, 0),
            100
        );
        assert_eq!(
            apply_combo_points_to_effect_value_like_cpp(200, 1.5, 0.0, 0.25, 4),
            400
        );
        // Slice and Dice: 9000..21000 across 5 CP -> 3000ms per CP? (21000-9000)/5 = 2400 -> 1 CP = 11400, 5 CP = 21000.
        assert_eq!(
            interpolate_combo_spell_duration_ms_like_cpp(9_000, 21_000, 5, 1),
            11_400
        );
        assert_eq!(
            interpolate_combo_spell_duration_ms_like_cpp(9_000, 21_000, 5, 5),
            21_000
        );
        assert_eq!(
            interpolate_combo_spell_duration_ms_like_cpp(6_000, 6_000, 5, 5),
            6_000
        );
        // Negative duration mod takes min(always, not_stack), never doubles them.
        assert_eq!(
            apply_negative_duration_mods_like_cpp(6_000, -15, -25, 0, 0),
            4_500
        );
        assert_eq!(
            apply_negative_duration_mods_like_cpp(6_000, -30, -20, -10, -25),
            3_150
        );
    }
}
