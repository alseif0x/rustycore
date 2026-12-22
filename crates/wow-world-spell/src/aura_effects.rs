// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Aura-effect projections over canonical player and creature applications.
//!
//! Session-independent: moved out of `wow-world` under #1263 F5.

use std::collections::HashMap;
use wow_data::SpellStore;
use wow_entities::{AppliedAuraRef, AuraApplicationLikeCpp};
pub use wow_world_core::session::{
    AppliedAuraEffectLikeCpp, player_aura_effects_all_like_cpp,
    player_aura_effects_by_spell_aura_type_like_cpp,
    player_aura_effects_full_by_spell_aura_type_like_cpp,
};

/// One represented `SPELL_AURA_SCHOOL_ABSORB` shield of a player victim.
///
/// C++ `Unit::CalcAbsorbResist` (`Unit.cpp:1813-1880`) copies
/// `GetAuraEffectsByType(SPELL_AURA_SCHOOL_ABSORB)`, sorts it with
/// `Trinity::AbsorbAuraOrderPred` and depletes each effect's amount. The
/// application slot and effect index are carried here because the depletion is
/// a canonical aura-amount write, not a recomputation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RepresentedAbsorbShieldLikeCpp {
    /// The aura application slot that owns the effect.
    pub slot: u8,
    /// C++ `AuraEffect::GetEffIndex()`.
    pub effect_index: u8,
    /// C++ `AuraEffect::GetId()`.
    pub spell_id: i32,
    /// C++ `SpellInfo::GetCategory()` (`SpellInfo.cpp:1361-1364`), the
    /// `AbsorbAuraOrderPred` Ice Barrier rank.
    pub category_id: u32,
    /// C++ `AuraEffect::GetAmount()`. A negative amount is an infinite-absorb
    /// script shield, which C++ clamps to zero before absorbing.
    pub amount: i32,
    /// C++ `SpellInfo::HasAttribute(SPELL_ATTR6_ABSORB_CANNOT_BE_IGNORE)`: an
    /// absorb that an attacker's `SPELL_AURA_MOD_TARGET_ABSORB_SCHOOL` cannot
    /// reduce (`Unit.cpp:1830-1832`).
    pub cannot_be_ignored: bool,
}

/// C++ `Unit::CalcAbsorbResist`'s `SPELL_AURA_SCHOOL_ABSORB` selection
/// (`Unit.cpp:1812-1825`): every active absorb effect whose `MiscValue` covers
/// the incoming school mask.
///
/// Auras are visited in ascending slot order so the input to the priority sort
/// is deterministic; the amount prefers the represented `AuraEffect` value and
/// falls back to the spell effect's no-caster calculation, exactly like the
/// generic aura projection.
pub fn player_absorb_shields_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    spell_store: &SpellStore,
    difficulty_id: u8,
    difficulty_store: Option<&wow_data::DifficultyStore>,
    school_mask: u32,
) -> Vec<RepresentedAbsorbShieldLikeCpp> {
    let mut slots: Vec<u8> = auras.keys().copied().collect();
    slots.sort_unstable();
    let mut shields = Vec::new();
    for slot in slots {
        let aura = &auras[&slot];
        let Some(spell) = spell_store.get(aura.spell_id) else {
            continue;
        };
        let category_id = spell_store
            .hit_metadata_for_difficulty_like_cpp(aura.spell_id, difficulty_id, difficulty_store)
            .map_or(0, |metadata| metadata.category_id);
        for effect in spell.effects().iter().filter(|effect| {
            effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_SCHOOL_ABSORB
                && 1u32
                    .checked_shl(effect.effect_index)
                    .is_some_and(|bit| aura.effect_mask & bit != 0)
                // C++ `!(absorbAurEff->GetMiscValue() & damageInfo.GetSchoolMask())`.
                && (effect.effect_misc_value_1 as u32) & school_mask != 0
        }) {
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|represented| {
                    u8::try_from(effect.effect_index).ok() == Some(represented.effect_index)
                })
                .map(|represented| represented.amount)
                .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
            shields.push(RepresentedAbsorbShieldLikeCpp {
                slot,
                effect_index: u8::try_from(effect.effect_index).unwrap_or(0),
                spell_id: aura.spell_id,
                category_id,
                amount,
                cannot_be_ignored: spell_store.has_attribute_for_difficulty_like_cpp(
                    aura.spell_id,
                    difficulty_id,
                    difficulty_store,
                    6,
                    wow_data::spell::attributes::SPELL_ATTR6_ABSORB_CANNOT_BE_IGNORE,
                ),
            });
        }
    }
    shields
}

/// C++ `Unit::CalcAbsorbResist`'s school-absorb selection for a creature
/// victim. Creature aura applications use the canonical `AppliedAuraRef`
/// tables rather than the player's runtime-application map, but the mutable
/// amount still belongs to the same canonical aura subsystem. Reading that
/// amount here keeps a later hit from recreating an already-spent creature
/// shield from the spell's base points.
pub fn creature_absorb_shields_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    spell_store: &SpellStore,
    difficulty_id: u8,
    difficulty_store: Option<&wow_data::DifficultyStore>,
    school_mask: u32,
) -> Vec<RepresentedAbsorbShieldLikeCpp> {
    let mut applied = auras.applied_auras.clone();
    applied.sort_by_key(|aura| (aura.slot, aura.effect_mask));
    let mut shields = Vec::new();
    for aura in applied {
        let spell_id = i32::try_from(aura.spell_id).unwrap_or(0);
        let Some(spell) = spell_store.get(spell_id) else {
            continue;
        };
        let category_id = spell_store
            .hit_metadata_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
            .map_or(0, |metadata| metadata.category_id);
        for effect in spell.effects().iter().filter(|effect| {
            effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_SCHOOL_ABSORB
                && 1u32
                    .checked_shl(effect.effect_index)
                    .is_some_and(|bit| aura.effect_mask & bit != 0)
                && (effect.effect_misc_value_1 as u32) & school_mask != 0
        }) {
            let applied_effect = wow_entities::AppliedAuraRef::new(
                aura.spell_id,
                aura.caster_guid,
                aura.slot,
                1_u32 << effect.effect_index,
            );
            let amount = auras
                .applied_aura_amounts
                .get(&applied_effect)
                .copied()
                .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
            shields.push(RepresentedAbsorbShieldLikeCpp {
                slot: aura.slot,
                effect_index: u8::try_from(effect.effect_index).unwrap_or(0),
                spell_id,
                category_id,
                amount,
                cannot_be_ignored: spell_store.has_attribute_for_difficulty_like_cpp(
                    spell_id,
                    difficulty_id,
                    difficulty_store,
                    6,
                    wow_data::spell::attributes::SPELL_ATTR6_ABSORB_CANNOT_BE_IGNORE,
                ),
            });
        }
    }
    shields
}

/// One represented `SPELL_AURA_MANA_SHIELD` of a player victim.
///
/// C++ `Unit::CalcAbsorbResist`'s mana-shield loop (`Unit.cpp:1886-1930`) reads
/// the effect's amount as the damage cap and
/// `SpellEffectInfo::CalcValueMultiplier` (`Amplitude`) as the mana drained per
/// absorbed point.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct RepresentedManaShieldLikeCpp {
    /// The aura application slot that owns the effect.
    pub slot: u8,
    /// C++ `AuraEffect::GetEffIndex()`.
    pub effect_index: u8,
    /// C++ `AuraEffect::GetId()`.
    pub spell_id: i32,
    /// C++ `AuraEffect::GetAmount()`. A negative amount is an infinite-absorb
    /// script shield, which C++ clamps to zero.
    pub amount: i32,
    /// C++ `SpellEffectInfo::CalcValueMultiplier(caster)`'s data term: the mana
    /// the shield drains per point of absorbed damage.
    pub mana_multiplier: f32,
    /// C++ `SpellInfo::HasAttribute(SPELL_ATTR6_ABSORB_CANNOT_BE_IGNORE)`.
    pub cannot_be_ignored: bool,
}

/// C++ `Unit::CalcAbsorbResist`'s `SPELL_AURA_MANA_SHIELD` selection
/// (`Unit.cpp:1886-1897`): every active mana-shield effect whose `MiscValue`
/// covers the incoming school mask.
///
/// C++ iterates `GetAuraEffectsByType` in application order; the represented
/// projection visits auras in ascending slot order so the loop is
/// deterministic.
pub fn player_mana_shields_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    spell_store: &SpellStore,
    difficulty_id: u8,
    difficulty_store: Option<&wow_data::DifficultyStore>,
    school_mask: u32,
) -> Vec<RepresentedManaShieldLikeCpp> {
    let mut slots: Vec<u8> = auras.keys().copied().collect();
    slots.sort_unstable();
    let mut shields = Vec::new();
    for slot in slots {
        let aura = &auras[&slot];
        let Some(spell) = spell_store.get(aura.spell_id) else {
            continue;
        };
        for effect in spell.effects().iter().filter(|effect| {
            effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_MANA_SHIELD
                && 1u32
                    .checked_shl(effect.effect_index)
                    .is_some_and(|bit| aura.effect_mask & bit != 0)
                // C++ `!(absorbAurEff->GetMiscValue() & damageInfo.GetSchoolMask())`.
                && (effect.effect_misc_value_1 as u32) & school_mask != 0
        }) {
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|represented| {
                    u8::try_from(effect.effect_index).ok() == Some(represented.effect_index)
                })
                .map(|represented| represented.amount)
                .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
            shields.push(RepresentedManaShieldLikeCpp {
                slot,
                effect_index: u8::try_from(effect.effect_index).unwrap_or(0),
                spell_id: aura.spell_id,
                amount,
                mana_multiplier: effect.calc_value_multiplier_like_cpp(),
                cannot_be_ignored: spell_store.has_attribute_for_difficulty_like_cpp(
                    aura.spell_id,
                    difficulty_id,
                    difficulty_store,
                    6,
                    wow_data::spell::attributes::SPELL_ATTR6_ABSORB_CANNOT_BE_IGNORE,
                ),
            });
        }
    }
    shields
}

/// One represented `SPELL_AURA_SCHOOL_HEAL_ABSORB` of a player victim.
///
/// C++ `Unit::CalcHealAbsorb` (`Unit.cpp:2020-2084`) copies
/// `GetAuraEffectsByType(SPELL_AURA_SCHOOL_HEAL_ABSORB)` and depletes each
/// effect's amount by the heal it consumed; the application slot and effect
/// index are carried so the depletion is a canonical aura-amount write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RepresentedHealAbsorbShieldLikeCpp {
    /// The aura application slot that owns the effect.
    pub slot: u8,
    /// C++ `AuraEffect::GetEffIndex()`.
    pub effect_index: u8,
    /// C++ `AuraEffect::GetAmount()`. A negative amount is an infinite-absorb
    /// script shield, which C++ clamps to zero.
    pub amount: i32,
}

/// C++ `Unit::CalcHealAbsorb`'s `SPELL_AURA_SCHOOL_HEAL_ABSORB` selection
/// (`Unit.cpp:2025-2034`): every active heal-absorb effect whose `MiscValue`
/// covers the heal's school mask, in the aura order C++
/// `GetAuraEffectsByType` returns.
pub fn player_heal_absorb_shields_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    spell_store: &SpellStore,
    school_mask: u32,
) -> Vec<RepresentedHealAbsorbShieldLikeCpp> {
    let mut slots: Vec<u8> = auras.keys().copied().collect();
    slots.sort_unstable();
    let mut shields = Vec::new();
    for slot in slots {
        let aura = &auras[&slot];
        let Some(spell) = spell_store.get(aura.spell_id) else {
            continue;
        };
        for effect in spell.effects().iter().filter(|effect| {
            effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_SCHOOL_HEAL_ABSORB
                && 1u32
                    .checked_shl(effect.effect_index)
                    .is_some_and(|bit| aura.effect_mask & bit != 0)
                // C++ `!(absorbAurEff->GetMiscValue() & healInfo.GetSchoolMask())`.
                && (effect.effect_misc_value_1 as u32) & school_mask != 0
        }) {
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|represented| {
                    u8::try_from(effect.effect_index).ok() == Some(represented.effect_index)
                })
                .map(|represented| represented.amount)
                .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
            shields.push(RepresentedHealAbsorbShieldLikeCpp {
                slot,
                effect_index: u8::try_from(effect.effect_index).unwrap_or(0),
                amount,
            });
        }
    }
    shields
}

/// C++ `Unit::CalcHealAbsorb`'s `SPELL_AURA_SCHOOL_HEAL_ABSORB` selection for
/// a creature target (`Unit.cpp:2025-2034`), reading mutable shield pools from
/// both `AuraSubsystem::applied_aura_amounts` and non-duplicated DB2-backed
/// `AuraSubsystem::runtime_applications_like_cpp`.
pub fn creature_heal_absorb_shields_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    spell_store: &SpellStore,
    school_mask: u32,
) -> Vec<RepresentedHealAbsorbShieldLikeCpp> {
    let mut applied = auras.applied_auras.clone();
    applied.sort_by_key(|aura| (aura.slot, aura.effect_mask));
    let mut shields = Vec::new();
    let mut seen_slot_effects: Vec<(u8, u8)> = Vec::new();
    for aura in applied {
        let spell_id = i32::try_from(aura.spell_id).unwrap_or(0);
        let Some(spell) = spell_store.get(spell_id) else {
            continue;
        };
        for effect in spell.effects().iter().filter(|effect| {
            effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_SCHOOL_HEAL_ABSORB
                && 1u32
                    .checked_shl(effect.effect_index)
                    .is_some_and(|bit| aura.effect_mask & bit != 0)
                && (effect.effect_misc_value_1 as u32) & school_mask != 0
        }) {
            let applied_effect = wow_entities::AppliedAuraRef::new(
                aura.spell_id,
                aura.caster_guid,
                aura.slot,
                1_u32 << effect.effect_index,
            );
            let amount = auras
                .applied_aura_amounts
                .get(&applied_effect)
                .copied()
                .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
            let eff_idx = u8::try_from(effect.effect_index).unwrap_or(0);
            seen_slot_effects.push((aura.slot, eff_idx));
            shields.push(RepresentedHealAbsorbShieldLikeCpp {
                slot: aura.slot,
                effect_index: eff_idx,
                amount,
            });
        }
    }
    let runtime = auras.runtime_applications_like_cpp();
    let mut runtime_slots: Vec<u8> = runtime.keys().copied().collect();
    runtime_slots.sort_unstable();
    for slot in runtime_slots {
        let aura = &runtime[&slot];
        let Some(spell) = spell_store.get(aura.spell_id) else {
            continue;
        };
        for effect in spell.effects().iter().filter(|effect| {
            effect.effect_aura == wow_data::spell::aura_types::SPELL_AURA_SCHOOL_HEAL_ABSORB
                && (aura.effect_mask == 0
                    || 1u32
                        .checked_shl(effect.effect_index)
                        .is_some_and(|bit| aura.effect_mask & bit != 0))
                && (effect.effect_misc_value_1 as u32) & school_mask != 0
        }) {
            let eff_idx = u8::try_from(effect.effect_index).unwrap_or(0);
            if seen_slot_effects.contains(&(slot, eff_idx)) {
                continue;
            }
            let amount = aura
                .represented_effect_amounts
                .iter()
                .find(|represented| represented.effect_index == eff_idx)
                .map(|represented| represented.amount)
                .unwrap_or_else(|| effect.calc_value_no_caster_like_cpp());
            seen_slot_effects.push((slot, eff_idx));
            shields.push(RepresentedHealAbsorbShieldLikeCpp {
                slot,
                effect_index: eff_idx,
                amount,
            });
        }
    }
    shields
}

/// Commit one spent absorb shield's remainder on a canonical creature's
/// `AuraSubsystem` across both `applied_aura_amounts` and DB2-backed
/// `runtime_applications_like_cpp`, and optionally remove the aura slot when
/// depleted. Returns `(caster_guid, spell_id)` when a matching effect was found.
pub fn write_creature_absorbed_shield_amount_like_cpp(
    creature: &mut wow_entities::Creature,
    slot: u8,
    effect_index: u8,
    remaining: i32,
    remove_if_depleted: bool,
) -> Option<(wow_core::ObjectGuid, i32)> {
    let auras = &mut creature.unit_mut().subsystems_mut().auras;
    let bit = 1_u32.checked_shl(u32::from(effect_index))?;
    let mut owner_info = None;

    if let Some(matching) = auras
        .applied_auras
        .iter()
        .find(|aura| aura.slot == slot && aura.effect_mask & bit != 0)
        .copied()
        && let Ok(spell_id) = i32::try_from(matching.spell_id)
    {
        let effect_ref =
            wow_entities::AppliedAuraRef::new(matching.spell_id, matching.caster_guid, slot, bit);
        auras
            .applied_aura_amounts
            .insert(effect_ref, remaining.max(0));
        owner_info = Some((matching.caster_guid, spell_id));
    }

    if let Some(runtime_aura) = auras.runtime_application_mut_like_cpp(slot) {
        if owner_info.is_none() {
            owner_info = Some((runtime_aura.caster_guid, runtime_aura.spell_id));
        }
        match runtime_aura
            .represented_effect_amounts
            .iter_mut()
            .find(|represented| represented.effect_index == effect_index)
        {
            Some(represented) => represented.amount = remaining.max(0),
            None => runtime_aura
                .represented_effect_amounts
                .push(wow_entities::RepresentedAuraEffectAmountLikeCpp {
                    effect_index,
                    amount: remaining.max(0),
                }),
        }
    }

    owner_info?;

    if remove_if_depleted {
        let same_slot: Vec<wow_entities::AppliedAuraRef> = auras
            .applied_auras
            .iter()
            .filter(|aura| aura.slot == slot)
            .copied()
            .collect();
        for applied in same_slot {
            let _ = auras.unapply_aura(applied, 0);
        }
        let _ = auras.remove_runtime_application_like_cpp(slot);
        let _ = auras.clear_visible(slot);
    }
    owner_info
}

/// C++ `Unit::HasAuraWithMechanic` (`Unit.cpp:4714-4729`) over a canonical
/// Player's `AuraApplication` map: the union of each application's
/// `SpellInfo::Mechanic` and its applied `IsEffect()` slots' mechanics, read at
/// the application's own difficulty.
pub fn aura_application_mechanic_mask_like_cpp(
    auras: &HashMap<u8, AuraApplicationLikeCpp>,
    spell_store: &SpellStore,
    difficulty_store: Option<&wow_data::DifficultyStore>,
) -> u64 {
    auras.values().fold(0_u64, |mask, aura| {
        mask | spell_mechanic_mask_like_cpp(
            spell_store,
            difficulty_store,
            aura.spell_id,
            aura.difficulty_id,
            aura.effect_mask,
        )
    })
}

/// C++ `Unit::HasAuraWithMechanic` over a creature's `AppliedAuraRef` list.
/// Those refs do not retain a difficulty, so the caller supplies the one it
/// resolves the rest of the victim's state with.
pub fn applied_aura_mechanic_mask_like_cpp(
    applied_auras: &[AppliedAuraRef],
    spell_store: &SpellStore,
    difficulty_id: u8,
    difficulty_store: Option<&wow_data::DifficultyStore>,
) -> u64 {
    applied_auras.iter().fold(0_u64, |mask, aura| {
        mask | spell_mechanic_mask_like_cpp(
            spell_store,
            difficulty_store,
            i32::try_from(aura.spell_id).unwrap_or(0),
            difficulty_id,
            aura.effect_mask,
        )
    })
}

/// The mechanic bits one `AuraApplication`/`AppliedAuraRef` contributes: its
/// spell's own `Mechanic` plus every applied `IsEffect()` slot that carries one.
fn spell_mechanic_mask_like_cpp(
    spell_store: &SpellStore,
    difficulty_store: Option<&wow_data::DifficultyStore>,
    spell_id: i32,
    difficulty_id: u8,
    effect_mask: u32,
) -> u64 {
    let Some(metadata) =
        spell_store.hit_metadata_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
    else {
        return 0;
    };
    let mut mask = mechanic_bit_like_cpp(i32::from(metadata.spell_mechanic)).unwrap_or(0);
    let effects =
        spell_store.effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store);
    for (effect_index, mechanic) in metadata.effect_mechanics {
        if !(1..32).contains(&effect_index) || effect_mask & (1_u32 << effect_index) == 0 {
            continue;
        }
        let is_effect = effects.is_some_and(|effects| {
            effects
                .iter()
                .any(|effect| effect.effect_index == effect_index && effect.effect != 0)
        });
        if is_effect {
            mask |= mechanic_bit_like_cpp(mechanic).unwrap_or(0);
        }
    }
    mask
}

/// C++ `UI64LIT(1) << mechanic` for a positive mechanic; `None` for the unset
/// or out-of-range value a malformed row could carry.
fn mechanic_bit_like_cpp(mechanic: i32) -> Option<u64> {
    (1..64).contains(&mechanic).then(|| 1_u64 << mechanic)
}

/// C++ `Unit::GetAuraEffectsByType`/`GetTotalAuraModifier*` over a creature's
/// `AuraApplicationMap`: every active effect of the unit's applied auras,
/// resolved at the caller's difficulty.
///
/// The player-side counterpart is
/// [`player_aura_effects_by_spell_aura_type_like_cpp`]; a creature's
/// `AppliedAuraRef` carries no represented effect amounts, so the effect's
/// no-caster calculation is the value, exactly like the mechanic-mask
/// projection.
pub fn creature_aura_effects_like_cpp(
    applied_auras: &[AppliedAuraRef],
    spell_store: &SpellStore,
    difficulty_id: u8,
    difficulty_store: Option<&wow_data::DifficultyStore>,
) -> Vec<AppliedAuraEffectLikeCpp> {
    let mut effects = Vec::new();
    for aura in applied_auras {
        let spell_id = i32::try_from(aura.spell_id).unwrap_or(0);
        let Some(spell_effects) =
            spell_store.effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulty_store)
        else {
            continue;
        };
        for effect in spell_effects.iter().filter(|effect| {
            effect.effect_aura != 0
                && 1u32
                    .checked_shl(effect.effect_index)
                    .is_some_and(|bit| aura.effect_mask & bit != 0)
        }) {
            effects.push(AppliedAuraEffectLikeCpp {
                slot: aura.slot,
                spell_id,
                caster_guid: aura.caster_guid,
                aura_type: effect.effect_aura,
                misc_value: effect.effect_misc_value_1,
                misc_value_b: effect.effect_misc_value_2,
                amount: effect.calc_value_no_caster_like_cpp(),
            });
        }
    }
    effects
}

/// Commit one spent absorb shield's `AuraEffect` remainder on a canonical
/// Player (`AuraEffect::ChangeAmount`).
///
/// The represented `AuraEffect` amount is the shield pool the absorb
/// projections read first; an amount no stage has written yet falls back to the
/// spell effect's no-caster value, so the first depletion writes the exact
/// remainder the next hit must see.
pub fn write_absorbed_shield_amount_like_cpp(
    player: &mut wow_entities::Player,
    slot: u8,
    effect_index: u8,
    remaining: i32,
) {
    let Some(aura) = player
        .unit_mut()
        .subsystems_mut()
        .auras
        .runtime_application_mut_like_cpp(slot)
    else {
        return;
    };
    match aura
        .represented_effect_amounts
        .iter_mut()
        .find(|represented| represented.effect_index == effect_index)
    {
        Some(represented) => represented.amount = remaining.max(0),
        None => {
            aura.represented_effect_amounts
                .push(wow_entities::RepresentedAuraEffectAmountLikeCpp {
                    effect_index,
                    amount: remaining.max(0),
                })
        }
    }
}
