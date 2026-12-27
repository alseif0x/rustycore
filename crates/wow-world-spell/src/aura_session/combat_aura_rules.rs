// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.147 combat aura rules (`L3`/`L4` / `#48`):
//! - `SPELL_AURA_REFLECT_SPELLS` (`28`) / `SPELL_AURA_REFLECT_SPELLS_SCHOOL` (`74`)
//!   charge consumption on reflect (`SpellMgr.cpp:1833-1837`, `SpellAuraEffects.cpp:1255-1259`).
//! - `Unit::CalculateAOEAvoidance` (`Unit.cpp:11641-11648`, `229` / `310`).
//! - `ThreatReference::UpdateTauntState` `SPELL_AURA_MOD_DETAUNT` (`221`, `ThreatManager.cpp:125-128`).
//! - `Unit::IsBlockCritical` (`253`, `Unit.cpp:2454-2459`).
//! - `Unit::RewardRage` `SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT` (`213`, `Unit.cpp:12324-12334`).

use wow_core::ObjectGuid;
use wow_data::spell::aura_types;
use wow_data::spell::resolve_spell_aura_options_entry;
use wow_data::{DifficultyStore, SpellAuraOptionsStore, SpellStore};

use super::power_cost_auras::total_aura_modifier_including_runtime_like_cpp;
use super::wotlk_aura_effects::resolve_spell_effects_for_wotlk_aura;

/// Outcome of dropping 1 charge from matching charged `SpellReflect` auras (`28` / `74`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ReflectChargeDropOutcomeLikeCpp {
    /// Aura slots whose charges reached `0` and were removed from `AuraSubsystem`.
    pub removed_slots: Vec<u8>,
    /// Aura slots whose charges decremented to a non-zero remaining value `(slot, remaining)`.
    pub updated_slots: Vec<(u8, u8)>,
}

/// C++ `SpellImplicitTargetInfo::IsArea` (`SpellInfo.cpp:75-78, 250-394`):
/// returns true when `target` is an area or cone target selector.
#[must_use]
const fn is_area_implicit_target_like_cpp(target: u32) -> bool {
    matches!(
        target,
        7 | 8
            | 15
            | 16
            | 20
            | 24
            | 30
            | 31
            | 33
            | 34
            | 37
            | 51
            | 52
            | 54
            | 56
            | 59
            | 60
            | 61
            | 93
            | 104
            | 105
            | 108
            | 109
            | 110
            | 115
            | 116
            | 118
            | 119
            | 120
            | 122
            | 123
            | 128
            | 129
            | 130
            | 136
            | 151
    )
}

/// C++ `SpellInfo::IsTargetingArea()` (`SpellInfo.cpp`): true when any effect of
/// `spell_id` uses an area or cone implicit target.
#[must_use]
pub fn spell_is_area_of_effect_like_cpp(
    store: Option<&SpellStore>,
    spell_id: i32,
    difficulty: u8,
    difficulties: Option<&DifficultyStore>,
) -> bool {
    let Some(store) = store else {
        return false;
    };
    let Some(effects) =
        resolve_spell_effects_for_wotlk_aura(store, spell_id, difficulty, difficulties)
    else {
        return false;
    };
    effects.iter().any(|eff| {
        is_area_implicit_target_like_cpp(eff.implicit_target_1)
            || is_area_implicit_target_like_cpp(eff.implicit_target_2)
    })
}

/// Drop 1 charge from every charged `SPELL_AURA_REFLECT_SPELLS` (`28`) or matching-school
/// `SPELL_AURA_REFLECT_SPELLS_SCHOOL` (`74`) runtime aura on `victim_auras`
/// (`SpellMgr.cpp:1833-1837`, `SpellAuraEffects.cpp:1255-1259`).
///
/// Uncharged reflect auras (`charges == 0`) represent infinite-charge buffs and remain
/// active. When a charged reflect aura drops to `0`, it is removed from both
/// `runtime_applications_like_cpp` and `applied_aura_types` so callers can emit
/// `SMSG_AURA_UPDATE` strictly outside `MapManager`.
pub fn consume_spell_reflect_charge_like_cpp(
    victim_auras: &mut wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    aura_options: Option<&SpellAuraOptionsStore>,
    difficulties: Option<&DifficultyStore>,
    school_mask: u32,
) -> ReflectChargeDropOutcomeLikeCpp {
    let mut matching: Vec<(u8, i32, u8)> = Vec::new();
    for (&slot, app) in victim_auras.runtime_applications_like_cpp() {
        let matches_reflect = if let Some(store) = store
            && let Some(effects) = resolve_spell_effects_for_wotlk_aura(
                store,
                app.spell_id,
                app.difficulty_id,
                difficulties,
            ) {
            effects.iter().any(|eff| {
                1u32.checked_shl(eff.effect_index)
                    .is_some_and(|bit| app.effect_mask & bit != 0)
                    && (eff.effect_aura == aura_types::SPELL_AURA_REFLECT_SPELLS
                        || (eff.effect_aura == aura_types::SPELL_AURA_REFLECT_SPELLS_SCHOOL
                            && ((app
                                .represented_misc_value
                                .unwrap_or(eff.effect_misc_value_1)
                                as u32)
                                & school_mask)
                                != 0))
            })
        } else {
            let sid = app.spell_id as u32;
            let has_28 = victim_auras
                .applied_aura_types
                .get(&aura_types::SPELL_AURA_REFLECT_SPELLS)
                .is_some_and(|list| list.iter().any(|a| a.slot == slot && a.spell_id == sid));
            let has_74 = victim_auras
                .applied_aura_types
                .get(&aura_types::SPELL_AURA_REFLECT_SPELLS_SCHOOL)
                .is_some_and(|list| {
                    list.iter().any(|a| {
                        a.slot == slot
                            && a.spell_id == sid
                            && ((victim_auras
                                .applied_aura_misc_values
                                .get(a)
                                .copied()
                                .unwrap_or(0) as u32)
                                & school_mask)
                                != 0
                    })
                });
            has_28 || has_74
        };
        if !matches_reflect {
            continue;
        }
        let persisted_charges = victim_auras
            .aura_persistence_metadata(slot)
            .map(|m| m.charges)
            .unwrap_or(0);
        let proc_state_charges = victim_auras
            .aura_proc_state_like_cpp(slot)
            .filter(|p| p.using_charges)
            .map(|p| p.remain_charges)
            .unwrap_or(0);
        let db2_charges = aura_options
            .and_then(|opts| {
                resolve_spell_aura_options_entry(
                    opts,
                    app.spell_id as u32,
                    app.difficulty_id,
                    difficulties,
                )
                .ok()
                .flatten()
            })
            .map(|e| e.proc_charges.clamp(0, i32::from(u8::MAX)) as u8)
            .unwrap_or(0);
        let current_charges = if persisted_charges > 0 {
            persisted_charges
        } else if proc_state_charges > 0 {
            proc_state_charges
        } else {
            db2_charges
        };
        if current_charges > 0 {
            matching.push((slot, app.spell_id, current_charges));
        }
    }

    matching.sort_by_key(|(slot, _, _)| *slot);
    let mut outcome = ReflectChargeDropOutcomeLikeCpp::default();
    for (slot, spell_id, current_charges) in matching {
        let next = current_charges.saturating_sub(1);
        if next == 0 {
            let _ = victim_auras.remove_runtime_application_like_cpp(slot);
            for aura_type in [
                aura_types::SPELL_AURA_REFLECT_SPELLS,
                aura_types::SPELL_AURA_REFLECT_SPELLS_SCHOOL,
            ] {
                if let Some(list) = victim_auras.applied_aura_types.get_mut(&aura_type) {
                    let removed: Vec<_> = list
                        .iter()
                        .copied()
                        .filter(|a| a.slot == slot && a.spell_id == spell_id as u32)
                        .collect();
                    list.retain(|a| !(a.slot == slot && a.spell_id == spell_id as u32));
                    for r in removed {
                        victim_auras.applied_aura_amounts.remove(&r);
                        victim_auras.applied_aura_misc_values.remove(&r);
                    }
                }
            }
            outcome.removed_slots.push(slot);
        } else {
            let mut meta = victim_auras
                .aura_persistence_metadata(slot)
                .cloned()
                .unwrap_or(wow_entities::AuraPersistenceMetadata {
                    item_guid: ObjectGuid::EMPTY,
                    cast_item_id: 0,
                    cast_item_level: 0,
                    recalculate_mask: 0,
                    charges: next,
                    base_amounts: Vec::new(),
                });
            meta.charges = next;
            let _ = victim_auras.set_aura_persistence_metadata(slot, meta);
            if victim_auras.aura_proc_state_like_cpp(slot).is_some() {
                let proc_state = victim_auras.aura_proc_state_mut_or_init_like_cpp(
                    slot,
                    next,
                    std::time::Instant::now(),
                );
                proc_state.remain_charges = next;
                proc_state.using_charges = true;
            }
            outcome.updated_slots.push((slot, next));
        }
    }
    outcome
}

fn school_mask_multiplier_like_cpp(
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

/// C++ `Unit::CalculateAOEAvoidance` (`Unit.cpp:11641-11648`): multiplies incoming AoE
/// damage by `SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE` (`229`), and when `npc_caster` is true
/// also by `SPELL_AURA_MOD_CREATURE_AOE_DAMAGE_AVOIDANCE` (`310`).
#[must_use]
pub fn victim_aoe_damage_avoidance_multiplier_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    school_mask: u32,
    npc_caster: bool,
) -> f32 {
    let mut mult = school_mask_multiplier_like_cpp(
        victim_auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_MOD_AOE_DAMAGE_AVOIDANCE,
        school_mask,
    );
    if npc_caster {
        mult *= school_mask_multiplier_like_cpp(
            victim_auras,
            store,
            difficulties,
            aura_types::SPELL_AURA_MOD_CREATURE_AOE_DAMAGE_AVOIDANCE,
            school_mask,
        );
    }
    mult.max(0.0)
}

/// C++ `ThreatReference::UpdateTauntState` (`ThreatManager.cpp:125-128`): returns true
/// when `victim_auras` has an active `SPELL_AURA_MOD_DETAUNT` (`221`) cast by `owner_guid`.
#[must_use]
pub fn victim_has_detaunt_from_caster_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    owner_guid: ObjectGuid,
) -> bool {
    if owner_guid.is_empty() {
        return false;
    }
    if victim_auras
        .applied_aura_types
        .get(&aura_types::SPELL_AURA_MOD_DETAUNT)
        .is_some_and(|list| list.iter().any(|a| a.caster_guid == owner_guid))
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
            app.caster_guid == owner_guid
                && resolve_spell_effects_for_wotlk_aura(
                    store,
                    app.spell_id,
                    app.difficulty_id,
                    difficulties,
                )
                .is_some_and(|effects| {
                    effects.iter().any(|eff| {
                        1u32.checked_shl(eff.effect_index)
                            .is_some_and(|bit| app.effect_mask & bit != 0)
                            && eff.effect_aura == aura_types::SPELL_AURA_MOD_DETAUNT
                    })
                })
        })
}

/// C++ `Unit::IsBlockCritical` (`Unit.cpp:2456`): total `SPELL_AURA_MOD_BLOCK_CRIT_CHANCE` (`253`).
#[must_use]
pub fn victim_block_crit_chance_like_cpp(
    victim_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
) -> i32 {
    total_aura_modifier_including_runtime_like_cpp(
        victim_auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_MOD_BLOCK_CRIT_CHANCE,
        None,
    )
}

/// C++ `Unit::RewardRage` (`Unit.cpp:12329`): total `SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT` (`213`).
#[must_use]
pub fn attacker_rage_from_damage_dealt_pct_like_cpp(
    attacker_auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
) -> i32 {
    total_aura_modifier_including_runtime_like_cpp(
        attacker_auras,
        store,
        difficulties,
        aura_types::SPELL_AURA_MOD_RAGE_FROM_DAMAGE_DEALT,
        None,
    )
}

/// C++ `Unit::ModifyPower` (`Unit.cpp:8218`): multiplicative `SPELL_AURA_MOD_POWER_GAIN_PCT` (`329`)
/// filtered by exact `MiscValue == power_type`.
#[must_use]
pub fn unit_power_gain_multiplier_like_cpp(
    auras: &wow_entities::AuraSubsystem,
    store: Option<&SpellStore>,
    difficulties: Option<&DifficultyStore>,
    power_type: i32,
) -> f32 {
    let mut multiplier = 1.0_f32;
    for app in auras.runtime_applications_like_cpp().values() {
        let Some(store) = store else { continue };
        let Some(effects) = resolve_spell_effects_for_wotlk_aura(
            store,
            app.spell_id,
            app.difficulty_id,
            difficulties,
        ) else {
            continue;
        };
        let stacks = i32::from(app.stack_count.max(1));
        for eff in effects {
            if eff.effect_aura != aura_types::SPELL_AURA_MOD_POWER_GAIN_PCT {
                continue;
            }
            if !1u32
                .checked_shl(eff.effect_index)
                .is_some_and(|bit| app.effect_mask & bit != 0)
            {
                continue;
            }
            if eff.effect_misc_value_1 != power_type {
                continue;
            }
            let amount = app
                .represented_effect_amounts
                .iter()
                .find(|r| u32::from(r.effect_index) == eff.effect_index)
                .map_or(eff.effect_base_points.saturating_mul(stacks), |r| r.amount);
            multiplier *= 1.0 + (amount as f32) / 100.0;
        }
    }
    multiplier.max(0.0)
}
