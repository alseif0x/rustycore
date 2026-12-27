// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pure C++ 3.4.3 canonical-unit dispel, spellsteal, resistance, and backlash
//! helpers shared by player casts (`dispel_and_steal.rs`) and creature/boss
//! casts (`wow-world-creature/src/creature_spell_dispel.rs`).

use std::collections::HashSet;
use std::time::Instant;

use wow_constants::SpellModOp;
use wow_core::{ObjectGuid, irand_like_cpp, urand_like_cpp};
use wow_data::progression_rewards::FactionTemplateStore;
use wow_data::spell::{attributes, aura_types};
use wow_data::{
    DifficultyStore, SpellAuraOptionsStore, SpellClassOptionsEntry, SpellClassOptionsStore,
    SpellStore,
};
use wow_entities::{
    AppliedAuraRef, AuraApplicationLikeCpp, AuraPersistenceMetadata, DIMINISHING_NONE,
    RepresentedAuraEffectAmountLikeCpp, Unit,
};
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};

use super::damage_break::sync_unit_cc_flags_and_states_from_auras_like_cpp;
use super::diminishing::classify_spell_diminish_info_like_cpp;

/// C++ `AFLAG_*` constants (`SpellAuraDefines.h`).
pub const AFLAG_NOCASTER_LIKE_CPP: u32 = 0x0000_0001;
pub const AFLAG_CANCELABLE_LIKE_CPP: u32 = 0x0000_0002;
pub const AFLAG_DURATION_LIKE_CPP: u32 = 0x0000_0004;
pub const AFLAG_NEGATIVE_LIKE_CPP: u32 = 0x0000_0010;
pub const AFLAG_POSITIVE_LIKE_CPP: u32 = 0x0000_0100;

/// C++ Spellsteal maximum stolen aura duration (`2 * MINUTE * IN_MILLISECONDS`, `Unit.cpp:3899`).
pub const MAX_STOLEN_AURA_DURATION_MS_LIKE_CPP: u32 = 120_000;
/// C++ `SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL` (`spell_warlock.cpp:64`).
pub const SPELL_WARLOCK_UNSTABLE_AFFLICTION_DISPEL_LIKE_CPP: i32 = 31117;
/// C++ `SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL` (`spell_priest.cpp:168`).
pub const SPELL_PRIEST_VAMPIRIC_TOUCH_DISPEL_LIKE_CPP: i32 = 64085;
/// Fallback silence duration for `31117` when `SpellDuration.db2` omits it in synthetic tests.
pub const UNSTABLE_AFFLICTION_SILENCE_FALLBACK_MS_LIKE_CPP: u32 = 5_000;

/// WotLK 3.4.3 Unstable Affliction ranks (`spell_warlock.cpp:944`).
#[inline]
#[must_use]
pub const fn is_unstable_affliction_spell_like_cpp(spell_id: i32) -> bool {
    matches!(
        spell_id,
        30108 | 30404 | 30405 | 34438 | 34439 | 35183 | 47841 | 47843
    )
}

/// WotLK 3.4.3 Vampiric Touch ranks (`spell_priest.cpp:2692`).
#[inline]
#[must_use]
pub const fn is_vampiric_touch_spell_like_cpp(spell_id: i32) -> bool {
    matches!(spell_id, 34914 | 34916 | 34917 | 48159 | 48160)
}

/// Dispel filter mode matching `Unit::GetDispellableAuraList` vs `Spell::EffectStealBeneficialBuff`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispelModeLikeCpp {
    Dispel { is_friendly: bool, is_reflect: bool },
    Steal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DispellableAuraCandidateLikeCpp {
    pub slot: u8,
    pub spell_id: i32,
    pub difficulty_id: u8,
    pub caster_guid: ObjectGuid,
    pub is_positive: bool,
    pub dispel_chance: i32,
    pub charges: u8,
    pub dispel_charges_attr: bool,
    pub dispel_all_stacks: bool,
    pub effect_mask: u32,
    pub remaining_ms: i32,
    pub max_duration_ms: i32,
    pub represented_effect_amounts: Vec<RepresentedAuraEffectAmountLikeCpp>,
    pub aura_flags: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DispelSuccessEntryLikeCpp {
    pub slot: u8,
    pub spell_id: i32,
    pub difficulty_id: u8,
    pub caster_guid: ObjectGuid,
    pub harmful: bool,
    pub removed_charges: u8,
    pub dispel_charges_attr: bool,
    pub effect_mask: u32,
    pub remaining_ms: i32,
    pub max_duration_ms: i32,
    pub represented_effect_amounts: Vec<RepresentedAuraEffectAmountLikeCpp>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DispelRollOutcomeLikeCpp {
    pub succeeded: Vec<DispelSuccessEntryLikeCpp>,
    pub failed_spells: Vec<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispelBacklashKindLikeCpp {
    /// Warlock Unstable Affliction (`spell_warlock.cpp:952-971`): `31117` (`dot * 9` + silence) on dispeller.
    UnstableAffliction { dot_amount: i32 },
    /// Priest Vampiric Touch (`spell_priest.cpp:2700-2719`): `64085` (`dot * 8`) on aura owner.
    VampiricTouch { dot_amount: i32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispelBacklashEventLikeCpp {
    pub kind: DispelBacklashKindLikeCpp,
    pub aura_spell_id: i32,
    pub aura_caster_guid: ObjectGuid,
    pub aura_owner_guid: ObjectGuid,
    pub dispeller_guid: ObjectGuid,
    pub difficulty_id: u8,
}

#[derive(Debug, Clone, Default)]
pub struct UnitDispelMutationResultLikeCpp {
    pub removed_slots: Vec<u8>,
    pub updated_slots: Vec<(u8, AuraApplicationLikeCpp, Option<u8>)>,
    pub backlash_events: Vec<DispelBacklashEventLikeCpp>,
}

/// C++ `Unit::IsFriendlyTo` check via canonical faction templates.
#[must_use]
pub fn units_are_friendly_like_cpp(
    target_guid: ObjectGuid,
    caster_guid: ObjectGuid,
    target_faction: u32,
    caster_faction: u32,
    faction_templates: Option<&FactionTemplateStore>,
) -> bool {
    if target_guid == caster_guid {
        return true;
    }
    if target_faction > 0 && caster_faction > 0 {
        if target_faction == caster_faction {
            return true;
        }
        if let Some(store) = faction_templates
            && let (Some(tf), Some(cf)) = (store.get(target_faction), store.get(caster_faction))
        {
            return tf.is_friendly_to_like_cpp(cf) || cf.is_friendly_to_like_cpp(tf);
        }
        return false;
    }
    target_guid.is_player() && caster_guid.is_player() && target_faction == caster_faction
}

/// C++ `Aura::CalcDispelChance` (`SpellAuras.cpp:1203-1216`) + `Player::ApplySpellMod`
/// (`Player.cpp:21520-21593`) for `SpellModOp::DispelResistance = 28`.
#[must_use]
pub fn calc_dispel_chance_on_unit_like_cpp(
    aura_caster_unit: Option<&Unit>,
    aura_spell_id: i32,
    spell_store: &SpellStore,
    class_options: Option<&SpellClassOptionsStore>,
) -> i32 {
    let (Some(caster), Some(spell_id_u32), Some(class_options)) = (
        aura_caster_unit,
        u32::try_from(aura_spell_id).ok(),
        class_options,
    ) else {
        return 100;
    };
    let Some(target_opts) = class_options.entry_for_spell_like_cpp(spell_id_u32) else {
        return 100;
    };
    if target_opts.spell_class_set == 0 {
        return 100;
    }

    let op_misc = SpellModOp::DispelResistance as i32;
    let mut flat = 0_i32;
    let mut pct_mods: Vec<i32> = Vec::new();
    let auras = &caster.subsystems().auras;
    let mut seen_slots = HashSet::new();
    let mut slots: Vec<u8> = auras
        .runtime_applications_like_cpp()
        .keys()
        .copied()
        .collect();
    slots.sort_unstable();
    for slot in slots {
        seen_slots.insert(slot);
        let aura = &auras.runtime_applications_like_cpp()[&slot];
        accumulate_dispel_resist_mod(
            aura.spell_id,
            aura.effect_mask,
            &aura.represented_effect_amounts,
            target_opts,
            op_misc,
            spell_store,
            class_options,
            &mut flat,
            &mut pct_mods,
        );
    }
    for applied in &auras.applied_auras {
        if !seen_slots.contains(&applied.slot) {
            accumulate_dispel_resist_mod(
                applied.spell_id as i32,
                applied.effect_mask,
                &[],
                target_opts,
                op_misc,
                spell_store,
                class_options,
                &mut flat,
                &mut pct_mods,
            );
        }
    }
    let mut mul = 1.0_f64;
    if flat != 0 {
        for pct in pct_mods {
            mul *= 1.0 + f64::from(pct) / 100.0;
        }
    }
    let resist_chance = (f64::from(flat) * mul).trunc() as i32;
    100 - resist_chance.clamp(0, 100)
}

#[allow(clippy::too_many_arguments)]
fn accumulate_dispel_resist_mod(
    source_spell_id: i32,
    effect_mask: u32,
    represented_amounts: &[RepresentedAuraEffectAmountLikeCpp],
    target_opts: &SpellClassOptionsEntry,
    op_misc: i32,
    spell_store: &SpellStore,
    class_options: &SpellClassOptionsStore,
    flat: &mut i32,
    pct_mods: &mut Vec<i32>,
) {
    let Some(source_id) = u32::try_from(source_spell_id).ok() else {
        return;
    };
    let Some(source_opts) = class_options.entry_for_spell_like_cpp(source_id) else {
        return;
    };
    if source_opts.spell_class_set != target_opts.spell_class_set {
        return;
    }
    let Some(source_spell) = spell_store.get(source_spell_id) else {
        return;
    };
    for effect in source_spell.effects() {
        let Some(bit) = 1_u32.checked_shl(effect.effect_index) else {
            continue;
        };
        if effect_mask & bit == 0 || effect.effect_misc_value_1 != op_misc {
            continue;
        }
        let mask_hit = effect
            .effect_spell_class_mask
            .iter()
            .zip(target_opts.spell_class_mask.iter())
            .any(|(s, t)| *s & *t != 0);
        if !mask_hit {
            continue;
        }
        let amount = represented_amounts
            .iter()
            .find(|r| u32::from(r.effect_index) == effect.effect_index)
            .map(|r| r.amount)
            .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
        if amount == 0 {
            continue;
        }
        if effect.effect_aura == aura_types::SPELL_AURA_ADD_FLAT_MODIFIER {
            *flat = flat.saturating_add(amount);
        } else if effect.effect_aura == aura_types::SPELL_AURA_ADD_PCT_MODIFIER {
            pct_mods.push(amount);
        }
    }
}

/// Resolve active charges for an aura carrying `SPELL_ATTR7_DISPEL_REMOVES_CHARGES`.
#[must_use]
pub fn resolve_aura_charges_for_dispel_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    slot: u8,
    spell_id: i32,
    difficulty_id: u8,
    stack_fallback: u8,
    aura_options: Option<&SpellAuraOptionsStore>,
) -> u8 {
    if let Some(p) = auras.aura_proc_state_like_cpp(slot)
        && p.using_charges
    {
        return p.remain_charges;
    }
    if let Some(m) = auras.aura_persistence_metadata(slot)
        && m.charges > 0
    {
        return m.charges;
    }
    if let Some(opts) = aura_options
        && let Ok(id) = u32::try_from(spell_id)
    {
        let c = opts.proc_charges_like_cpp(id, difficulty_id);
        if c > 0 {
            return c;
        }
    }
    stack_fallback.max(1)
}

/// Collect dispellable/stealable auras directly from a canonical `Unit`
/// (`Unit.cpp:4571-4607`, `SpellEffects.cpp:4667-4693`).
#[allow(clippy::too_many_arguments)]
pub fn collect_dispellable_auras_on_unit_like_cpp(
    target_unit: &Unit,
    dispel_mask: u32,
    mode: DispelModeLikeCpp,
    fallback_difficulty_id: u8,
    spell_store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    aura_options: Option<&SpellAuraOptionsStore>,
    now: Instant,
    calc_chance: impl Fn(i32, ObjectGuid) -> i32,
) -> Vec<DispellableAuraCandidateLikeCpp> {
    if dispel_mask == 0 {
        return Vec::new();
    }
    let auras = &target_unit.subsystems().auras;
    let mut candidates = Vec::new();
    let mut seen_slots = HashSet::new();
    let mut slots: Vec<u8> = auras
        .runtime_applications_like_cpp()
        .keys()
        .copied()
        .collect();
    slots.sort_unstable();
    for slot in slots {
        seen_slots.insert(slot);
        let app = &auras.runtime_applications_like_cpp()[&slot];
        if let Some(c) = evaluate_candidate(
            auras,
            slot,
            app.spell_id,
            app.difficulty_id,
            app.caster_guid,
            app.aura_flags,
            app.stack_count,
            app.effect_mask,
            remaining_ms_for_runtime_app(app, now),
            app.duration_total,
            app.represented_effect_amounts.clone(),
            dispel_mask,
            mode,
            spell_store,
            difficulties,
            aura_options,
            &calc_chance,
        ) {
            candidates.push(c);
        }
    }
    let mut applied_by_slot: Vec<(u8, u32, ObjectGuid, u32)> = Vec::new();
    for applied in &auras.applied_auras {
        if seen_slots.contains(&applied.slot) {
            continue;
        }
        if let Some(e) = applied_by_slot.iter_mut().find(|(s, id, cg, _)| {
            *s == applied.slot && *id == applied.spell_id && *cg == applied.caster_guid
        }) {
            e.3 |= applied.effect_mask;
        } else {
            applied_by_slot.push((
                applied.slot,
                applied.spell_id,
                applied.caster_guid,
                applied.effect_mask,
            ));
        }
    }
    applied_by_slot.sort_by_key(|(s, _, _, _)| *s);
    for (slot, id_u32, caster_guid, effect_mask) in applied_by_slot {
        if let Ok(spell_id) = i32::try_from(id_u32)
            && let Some(c) = evaluate_candidate(
                auras,
                slot,
                spell_id,
                fallback_difficulty_id,
                caster_guid,
                0,
                1,
                effect_mask,
                -1,
                -1,
                Vec::new(),
                dispel_mask,
                mode,
                spell_store,
                difficulties,
                aura_options,
                &calc_chance,
            )
        {
            candidates.push(c);
        }
    }
    candidates
}

fn remaining_ms_for_runtime_app(app: &AuraApplicationLikeCpp, now: Instant) -> i32 {
    if app.duration_total < 0 {
        return -1;
    }
    let elapsed = i32::try_from(now.saturating_duration_since(app.applied_at).as_millis())
        .unwrap_or(i32::MAX);
    app.duration_remaining.saturating_sub(elapsed).max(0)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_candidate(
    auras: &wow_entities::AuraSubsystem,
    slot: u8,
    spell_id: i32,
    difficulty_id: u8,
    caster_guid: ObjectGuid,
    aura_flags: u32,
    stack_count: u8,
    effect_mask: u32,
    remaining_ms: i32,
    max_duration_ms: i32,
    represented_effect_amounts: Vec<RepresentedAuraEffectAmountLikeCpp>,
    dispel_mask: u32,
    mode: DispelModeLikeCpp,
    spell_store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    aura_options: Option<&SpellAuraOptionsStore>,
    calc_chance: &impl Fn(i32, ObjectGuid) -> i32,
) -> Option<DispellableAuraCandidateLikeCpp> {
    if spell_store.is_passive_like_cpp(spell_id) {
        return None;
    }
    let aura_dispel =
        spell_store.dispel_type_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties);
    if aura_dispel == 0
        || aura_dispel >= 32
        || (dispel_mask & (1u32 << aura_dispel)) == 0
        || auras.is_immuned_to_dispel_type_like_cpp(aura_dispel)
    {
        return None;
    }
    let info = spell_store.get(spell_id)?;
    let is_positive = if (aura_flags & AFLAG_POSITIVE_LIKE_CPP) != 0 {
        true
    } else if (aura_flags & AFLAG_NEGATIVE_LIKE_CPP) != 0 {
        false
    } else {
        wow_data::represented_spell_is_positive_like_cpp(info)
    };
    let attrs = spell_store
        .misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
        .unwrap_or([0; 15]);
    match mode {
        DispelModeLikeCpp::Dispel {
            is_friendly,
            is_reflect,
        } => {
            if is_reflect != (is_positive == is_friendly) {
                return None;
            }
        }
        DispelModeLikeCpp::Steal => {
            if !is_positive || (attrs[4] & attributes::SPELL_ATTR4_CANNOT_BE_STOLEN) != 0 {
                return None;
            }
        }
    }
    let dispel_chance = calc_chance(spell_id, caster_guid);
    if dispel_chance <= 0 {
        return None;
    }
    let dispel_charges_attr = (attrs[7] & attributes::SPELL_ATTR7_DISPEL_REMOVES_CHARGES) != 0;
    let dispel_all_stacks = (attrs[1] & attributes::SPELL_ATTR1_DISPEL_ALL_STACKS) != 0;
    let charges = if dispel_charges_attr {
        resolve_aura_charges_for_dispel_like_cpp(
            auras,
            slot,
            spell_id,
            difficulty_id,
            stack_count,
            aura_options,
        )
    } else {
        stack_count.max(1)
    };
    if charges == 0 {
        return None;
    }
    Some(DispellableAuraCandidateLikeCpp {
        slot,
        spell_id,
        difficulty_id,
        caster_guid,
        is_positive,
        dispel_chance,
        charges,
        dispel_charges_attr,
        dispel_all_stacks,
        effect_mask: effect_mask.max(1),
        remaining_ms,
        max_duration_ms,
        represented_effect_amounts,
        aura_flags,
    })
}

/// C++ `Spell::EffectDispel` / `EffectStealBeneficialBuff` roll loop (`SpellEffects.cpp:2088-2136`).
pub fn execute_dispel_rolls_with_rng_like_cpp(
    mut candidates: Vec<DispellableAuraCandidateLikeCpp>,
    count_limit: usize,
    mut pick_index: impl FnMut(usize) -> usize,
    mut roll_chance: impl FnMut(i32) -> bool,
) -> DispelRollOutcomeLikeCpp {
    let mut outcome = DispelRollOutcomeLikeCpp::default();
    let mut remaining = candidates.len();
    for _ in 0..count_limit {
        if remaining == 0 {
            break;
        }
        let idx = pick_index(remaining).min(remaining - 1);
        if roll_chance(candidates[idx].dispel_chance) {
            let removed = if candidates[idx].dispel_all_stacks {
                candidates[idx].charges
            } else {
                1
            };
            let c = &mut candidates[idx];
            if let Some(e) = outcome.succeeded.iter_mut().find(|e| {
                e.spell_id == c.spell_id && e.caster_guid == c.caster_guid && e.slot == c.slot
            }) {
                e.removed_charges = e.removed_charges.saturating_add(removed);
            } else {
                outcome.succeeded.push(DispelSuccessEntryLikeCpp {
                    slot: c.slot,
                    spell_id: c.spell_id,
                    difficulty_id: c.difficulty_id,
                    caster_guid: c.caster_guid,
                    harmful: !c.is_positive,
                    removed_charges: removed,
                    dispel_charges_attr: c.dispel_charges_attr,
                    effect_mask: c.effect_mask,
                    remaining_ms: c.remaining_ms,
                    max_duration_ms: c.max_duration_ms,
                    represented_effect_amounts: c.represented_effect_amounts.clone(),
                });
            }
            c.charges = c.charges.saturating_sub(removed);
            if c.charges == 0 {
                remaining -= 1;
                candidates.swap(idx, remaining);
            }
        } else {
            outcome.failed_spells.push(candidates[idx].spell_id);
        }
    }
    outcome
}

#[inline]
#[must_use]
pub fn roll_dispel_chance_like_cpp(chance: i32) -> bool {
    if chance >= 100 {
        true
    } else if chance <= 0 {
        false
    } else {
        irand_like_cpp(0, 99) < chance
    }
}

pub fn execute_dispel_rolls_like_cpp(
    candidates: Vec<DispellableAuraCandidateLikeCpp>,
    count_limit: usize,
) -> DispelRollOutcomeLikeCpp {
    execute_dispel_rolls_with_rng_like_cpp(
        candidates,
        count_limit,
        |rem| urand_like_cpp(0, (rem - 1) as u32) as usize,
        roll_dispel_chance_like_cpp,
    )
}

#[inline]
#[must_use]
pub fn cap_stolen_aura_duration_ms_like_cpp(remaining_ms: i32) -> u32 {
    if remaining_ms <= 0 {
        MAX_STOLEN_AURA_DURATION_MS_LIKE_CPP
    } else {
        (remaining_ms as u32).min(MAX_STOLEN_AURA_DURATION_MS_LIKE_CPP)
    }
}

#[must_use]
pub fn resolve_backlash_dot_amount_like_cpp(
    spell_id: i32,
    difficulty_id: u8,
    represented_effect_amounts: &[RepresentedAuraEffectAmountLikeCpp],
    spell_store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
) -> i32 {
    let effects = spell_store
        .effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
        .filter(|s| !s.is_empty())
        .or_else(|| spell_store.get(spell_id).map(wow_data::SpellInfo::effects));
    let Some(effects) = effects else {
        return represented_effect_amounts
            .first()
            .map_or(0, |r| r.amount.max(0));
    };
    let periodic_eff = effects
        .iter()
        .find(|e| e.effect_index == 1 && e.effect_aura == aura_types::SPELL_AURA_PERIODIC_DAMAGE)
        .or_else(|| {
            effects
                .iter()
                .find(|e| e.effect_aura == aura_types::SPELL_AURA_PERIODIC_DAMAGE)
        });
    let Some(eff) = periodic_eff else {
        return 0;
    };
    represented_effect_amounts
        .iter()
        .find(|r| u32::from(r.effect_index) == eff.effect_index)
        .map(|r| r.amount)
        .unwrap_or_else(|| eff.calc_value_no_caster_like_cpp())
        .max(0)
}

pub fn maybe_backlash_event_like_cpp(
    entry: &DispelSuccessEntryLikeCpp,
    target_guid: ObjectGuid,
    dispeller_guid: ObjectGuid,
    spell_store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
) -> Option<DispelBacklashEventLikeCpp> {
    let kind = if is_unstable_affliction_spell_like_cpp(entry.spell_id) {
        DispelBacklashKindLikeCpp::UnstableAffliction {
            dot_amount: resolve_backlash_dot_amount_like_cpp(
                entry.spell_id,
                entry.difficulty_id,
                &entry.represented_effect_amounts,
                spell_store,
                difficulties,
            ),
        }
    } else if is_vampiric_touch_spell_like_cpp(entry.spell_id) {
        DispelBacklashKindLikeCpp::VampiricTouch {
            dot_amount: resolve_backlash_dot_amount_like_cpp(
                entry.spell_id,
                entry.difficulty_id,
                &entry.represented_effect_amounts,
                spell_store,
                difficulties,
            ),
        }
    } else {
        return None;
    };
    Some(DispelBacklashEventLikeCpp {
        kind,
        aura_spell_id: entry.spell_id,
        aura_caster_guid: entry.caster_guid,
        aura_owner_guid: target_guid,
        dispeller_guid,
        difficulty_id: entry.difficulty_id,
    })
}

/// Apply dispelled/stolen charge or stack decrements and full removals onto a canonical `Unit`.
#[allow(clippy::too_many_arguments)]
pub fn apply_dispel_removals_on_unit_like_cpp(
    unit: &mut Unit,
    target_guid: ObjectGuid,
    dispeller_guid: ObjectGuid,
    succeeded: &[DispelSuccessEntryLikeCpp],
    is_steal: bool,
    spell_store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    aura_options: Option<&SpellAuraOptionsStore>,
    now: Instant,
    now_ms: u64,
) -> UnitDispelMutationResultLikeCpp {
    let mut result = UnitDispelMutationResultLikeCpp::default();
    let auras = &mut unit.subsystems_mut().auras;
    for entry in succeeded {
        let remove_completely = if entry.dispel_charges_attr {
            let cur = resolve_aura_charges_for_dispel_like_cpp(
                auras,
                entry.slot,
                entry.spell_id,
                entry.difficulty_id,
                auras
                    .runtime_applications_like_cpp()
                    .get(&entry.slot)
                    .map_or(1, |a| a.stack_count),
                aura_options,
            );
            let next = cur.saturating_sub(entry.removed_charges);
            if next == 0 {
                true
            } else {
                let p = auras.aura_proc_state_mut_or_init_like_cpp(entry.slot, cur, now);
                p.using_charges = true;
                p.remain_charges = next;
                let mut meta = auras
                    .aura_persistence_metadata(entry.slot)
                    .cloned()
                    .unwrap_or(AuraPersistenceMetadata {
                        item_guid: ObjectGuid::EMPTY,
                        cast_item_id: 0,
                        cast_item_level: 0,
                        recalculate_mask: 0,
                        charges: next,
                        base_amounts: Vec::new(),
                    });
                meta.charges = next;
                let _ = auras.set_aura_persistence_metadata(entry.slot, meta);
                if let Some(app) = auras
                    .runtime_applications_like_cpp()
                    .get(&entry.slot)
                    .cloned()
                {
                    result.updated_slots.push((entry.slot, app, Some(next)));
                }
                false
            }
        } else if let Some(app) = auras.runtime_application_mut_like_cpp(entry.slot) {
            let next = app.stack_count.saturating_sub(entry.removed_charges);
            if next == 0 {
                true
            } else {
                app.stack_count = next;
                result.updated_slots.push((entry.slot, app.clone(), None));
                false
            }
        } else {
            true
        };

        if remove_completely {
            let _ = auras.remove_runtime_application_like_cpp(entry.slot);
            if let Ok(spell_u32) = u32::try_from(entry.spell_id) {
                for eff_idx in 0..u32::BITS {
                    let bit = 1u32 << eff_idx;
                    if entry.effect_mask & bit != 0 {
                        let _ = auras.unapply_aura(
                            AppliedAuraRef::new(spell_u32, entry.caster_guid, entry.slot, bit),
                            0,
                        );
                    }
                }
                let _ = auras.remove_auras_due_to_spell_like_cpp(spell_u32, entry.caster_guid, 0);
            }
            let _ = auras.clear_visible(entry.slot);
            if let Some(info) = spell_store.get(entry.spell_id) {
                let dr = classify_spell_diminish_info_like_cpp(
                    info,
                    entry.difficulty_id,
                    difficulties,
                    class_options,
                );
                if dr.group != DIMINISHING_NONE {
                    auras.apply_diminishing_aura(dr.group, false, now_ms);
                }
            }
            if !result.removed_slots.contains(&entry.slot) {
                result.removed_slots.push(entry.slot);
            }
        }
        if !is_steal
            && let Some(ev) = maybe_backlash_event_like_cpp(
                entry,
                target_guid,
                dispeller_guid,
                spell_store,
                difficulties,
            )
        {
            result.backlash_events.push(ev);
        }
    }
    if !result.removed_slots.is_empty() {
        sync_unit_cc_flags_and_states_from_auras_like_cpp(unit, Some(spell_store), difficulties, 0);
    }
    result
}

/// Build an `SMSG_AURA_UPDATE` covering removed and updated slots.
#[must_use]
pub fn build_aura_update_for_dispel_mutations_like_cpp(
    unit_guid: ObjectGuid,
    removed_slots: &[u8],
    updated_slots: &[(u8, AuraApplicationLikeCpp, Option<u8>)],
    now: Instant,
) -> Option<AuraUpdate> {
    if removed_slots.is_empty() && updated_slots.is_empty() {
        return None;
    }
    let mut auras = Vec::with_capacity(removed_slots.len() + updated_slots.len());
    for &slot in removed_slots {
        auras.push(AuraInfoLikeCpp {
            slot,
            aura_data: None,
        });
    }
    for (slot, app, charge_override) in updated_slots {
        let rem = remaining_ms_for_runtime_app(app, now);
        auras.push(AuraInfoLikeCpp {
            slot: *slot,
            aura_data: Some(AuraDataInfoLikeCpp {
                cast_id: ObjectGuid::EMPTY,
                spell_id: app.spell_id,
                spell_visual_id: 0,
                flags: app.aura_flags as u16,
                active_flags: app.effect_mask,
                caster_guid: app.caster_guid,
                cast_level: 1,
                applications: charge_override.unwrap_or(app.stack_count),
                duration_ms: (app.duration_total >= 0).then_some(app.duration_total),
                remaining_ms: (app.duration_total >= 0).then_some(rem),
                points: app
                    .represented_effect_amounts
                    .iter()
                    .map(|r| r.amount as f32)
                    .collect(),
            }),
        });
    }
    Some(AuraUpdate {
        unit_guid,
        update_all: false,
        auras,
    })
}

/// Remove auras carrying `mechanic_u32` on a canonical `Unit` (`Spell::EffectDispelMechanic`).
#[allow(clippy::too_many_arguments)]
pub fn dispel_mechanic_auras_on_unit_like_cpp(
    unit: &mut Unit,
    mechanic_u32: u32,
    fallback_difficulty_id: u8,
    spell_store: &SpellStore,
    difficulties: Option<&DifficultyStore>,
    class_options: Option<&SpellClassOptionsStore>,
    now_ms: u64,
    calc_chance: impl Fn(i32, ObjectGuid) -> i32,
) -> Vec<u8> {
    if mechanic_u32 == 0 || mechanic_u32 >= 64 {
        return Vec::new();
    }
    let mechanic_bit = 1u64 << mechanic_u32;
    let matches_mechanic = |spell_id: i32, diff: u8| -> bool {
        let Some(info) = spell_store.get(spell_id) else {
            return false;
        };
        let effects = spell_store
            .effects_for_difficulty_like_cpp(spell_id, diff, difficulties)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| info.effects());
        effects.iter().any(|eff| {
            u32::try_from(eff.effect_mechanic)
                .ok()
                .is_some_and(|m| m < 64 && ((1u64 << m) & mechanic_bit) != 0)
        })
    };
    let mut targets: Vec<(u8, i32, ObjectGuid, u8, u32)> = Vec::new();
    let mut seen_slots = HashSet::new();
    {
        let auras = &unit.subsystems().auras;
        let mut slots: Vec<u8> = auras
            .runtime_applications_like_cpp()
            .keys()
            .copied()
            .collect();
        slots.sort_unstable();
        for slot in slots {
            seen_slots.insert(slot);
            let app = &auras.runtime_applications_like_cpp()[&slot];
            if matches_mechanic(app.spell_id, app.difficulty_id)
                && roll_dispel_chance_like_cpp(calc_chance(app.spell_id, app.caster_guid))
            {
                targets.push((
                    slot,
                    app.spell_id,
                    app.caster_guid,
                    app.difficulty_id,
                    app.effect_mask,
                ));
            }
        }
        for applied in &auras.applied_auras {
            if seen_slots.contains(&applied.slot) {
                continue;
            }
            let sid = applied.spell_id as i32;
            if matches_mechanic(sid, fallback_difficulty_id)
                && roll_dispel_chance_like_cpp(calc_chance(sid, applied.caster_guid))
            {
                targets.push((
                    applied.slot,
                    sid,
                    applied.caster_guid,
                    fallback_difficulty_id,
                    applied.effect_mask,
                ));
            }
        }
    }
    if targets.is_empty() {
        return Vec::new();
    }
    let mut removed_slots = Vec::new();
    {
        let auras = &mut unit.subsystems_mut().auras;
        for (slot, spell_id, caster_guid, diff, effect_mask) in targets {
            let _ = auras.remove_runtime_application_like_cpp(slot);
            if let Ok(spell_u32) = u32::try_from(spell_id) {
                for eff_idx in 0..u32::BITS {
                    let bit = 1u32 << eff_idx;
                    if effect_mask & bit != 0 {
                        let _ = auras.unapply_aura(
                            AppliedAuraRef::new(spell_u32, caster_guid, slot, bit),
                            0,
                        );
                    }
                }
                let _ = auras.remove_auras_due_to_spell_like_cpp(spell_u32, caster_guid, 0);
            }
            let _ = auras.clear_visible(slot);
            if let Some(info) = spell_store.get(spell_id) {
                let dr =
                    classify_spell_diminish_info_like_cpp(info, diff, difficulties, class_options);
                if dr.group != DIMINISHING_NONE {
                    auras.apply_diminishing_aura(dr.group, false, now_ms);
                }
            }
            if !removed_slots.contains(&slot) {
                removed_slots.push(slot);
            }
        }
    }
    if !removed_slots.is_empty() {
        sync_unit_cc_flags_and_states_from_auras_like_cpp(
            unit,
            Some(spell_store),
            difficulties,
            fallback_difficulty_id,
        );
    }
    removed_slots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispel_roll_loop_respects_all_stacks_charges_and_failed_spells() {
        let mk = |slot: u8, spell_id: i32, chance: i32, charges: u8, all_stacks: bool| {
            DispellableAuraCandidateLikeCpp {
                slot,
                spell_id,
                difficulty_id: 0,
                caster_guid: ObjectGuid::EMPTY,
                is_positive: false,
                dispel_chance: chance,
                charges,
                dispel_charges_attr: false,
                dispel_all_stacks: all_stacks,
                effect_mask: 1,
                remaining_ms: 10_000,
                max_duration_ms: 10_000,
                represented_effect_amounts: Vec::new(),
                aura_flags: AFLAG_NEGATIVE_LIKE_CPP,
            }
        };
        let candidates = vec![
            mk(0, 100, 100, 3, false),
            mk(1, 200, 100, 5, true),
            mk(2, 300, 50, 1, false),
        ];
        let mut picks = vec![0usize, 0, 1, 1].into_iter();
        let mut rolls = vec![true, true, true, false].into_iter();
        let out = execute_dispel_rolls_with_rng_like_cpp(
            candidates,
            4,
            |_| picks.next().unwrap_or(0),
            |_| rolls.next().unwrap_or(false),
        );
        assert_eq!(out.succeeded.len(), 2);
        assert_eq!(out.succeeded[0].spell_id, 100);
        assert_eq!(out.succeeded[0].removed_charges, 2);
        assert_eq!(out.succeeded[1].spell_id, 200);
        assert_eq!(out.succeeded[1].removed_charges, 5);
        assert_eq!(out.failed_spells, vec![300]);
    }
}
