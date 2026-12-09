// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Issue #33 `[M3.4] Proc system (proc flags/chance/charges/ppm -> trigger spell)`:
//! - `ProcEventRuntimeInfoLikeCpp` and `Unit::ProcSkillsAndAuras` /
//!   `Unit::TriggerAurasProcOnEvent` (`Unit.cpp:5382-5412`, `9758-9864`).
//! - `Aura::GetProcEffectMask`, `PrepareProcToTrigger`, `PrepareProcChargeDrop`,
//!   `ConsumeProcCharges`, `CalcProcChance`, `CalcPPMProcChance`, and
//!   `TriggerProcOnEvent` (`SpellAuras.cpp:1753-2012`).
//! - `AuraEffect::HandleProc` (`SpellAuraEffects.cpp:1290-1323`, `5939-6006`):
//!   `SPELL_AURA_PROC_TRIGGER_SPELL`, `SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE`,
//!   `SPELL_AURA_PROC_TRIGGER_DAMAGE`, `SPELL_AURA_DUMMY` (when it carries a
//!   trigger spell), and breakable CC removal on taken damage.
//! - Player weapon-enchant combat procs (`spell_enchant_proc_event_like_cpp`).
//!
//! All entity/map locks are dropped before any triggered spell cast or async
//! damage delivery runs.

use std::time::Instant;

use rand::Rng;
use wow_core::ObjectGuid;
use wow_data::spell::{
    PROC_ATTR_REDUCE_PROC_60_LIKE_CPP, PROC_ATTR_TRIGGERED_CAN_PROC_LIKE_CPP,
    PROC_ATTR_USE_STACKS_FOR_CHARGES_LIKE_CPP, PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP,
    PROC_FLAG_DEAL_RANGED_ATTACK_LIKE_CPP, PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP,
    PROC_FLAG_OFF_HAND_WEAPON_SWING_LIKE_CPP, PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP,
    PROC_FLAG_TAKE_HARMFUL_ABILITY_LIKE_CPP, PROC_FLAG_TAKE_HARMFUL_PERIODIC_LIKE_CPP,
    PROC_FLAG_TAKE_HARMFUL_SPELL_LIKE_CPP, PROC_FLAG_TAKE_MELEE_ABILITY_LIKE_CPP,
    PROC_FLAG_TAKE_MELEE_SWING_LIKE_CPP, PROC_FLAG_TAKE_RANGED_ABILITY_LIKE_CPP,
    PROC_FLAG_TAKE_RANGED_ATTACK_LIKE_CPP, SpellProcEntryLikeCpp, SpellProcEventInfoLikeCpp,
    SpellProcEventSpellInfoLikeCpp, attributes, aura_types,
    can_spell_trigger_proc_on_event_like_cpp, resolve_spell_family,
};
use wow_entities::{
    EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_OFFHAND, INVENTORY_SLOT_BAG_0, SpellCastMetadata,
    TRIGGERED_FULL_MASK_LIKE_CPP,
};
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellExecutionHostLikeCpp;

/// C++ `Unit::ProcSkillsAndAuras` (`Unit.cpp:5386`): hard recursion limit.
pub const PROC_CHAIN_HARD_LIMIT_LIKE_CPP: i32 = 10;

const AUTO_ATTACK_PROC_FLAG_MASK_LIKE_CPP: u32 =
    PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP | PROC_FLAG_DEAL_RANGED_ATTACK_LIKE_CPP;

const TAKEN_HIT_PROC_FLAG_MASK_LIKE_CPP: u32 = PROC_FLAG_TAKE_MELEE_SWING_LIKE_CPP
    | PROC_FLAG_TAKE_MELEE_ABILITY_LIKE_CPP
    | PROC_FLAG_TAKE_RANGED_ATTACK_LIKE_CPP
    | PROC_FLAG_TAKE_RANGED_ABILITY_LIKE_CPP
    | PROC_FLAG_TAKE_HARMFUL_ABILITY_LIKE_CPP
    | PROC_FLAG_TAKE_HARMFUL_SPELL_LIKE_CPP
    | PROC_FLAG_TAKE_HARMFUL_PERIODIC_LIKE_CPP
    | PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP;

/// Runtime proc event payload mirroring C++ `ProcEventInfo` (`Unit.h`).
#[derive(Debug, Clone, Default)]
pub struct ProcEventRuntimeInfoLikeCpp {
    pub actor_guid: ObjectGuid,
    pub action_target_guid: ObjectGuid,
    pub type_mask_actor: [u32; 2],
    pub type_mask_action_target: [u32; 2],
    pub spell_type_mask: u32,
    pub spell_phase_mask: u32,
    pub hit_mask: u32,
    pub school_mask: u8,
    pub triggering_spell_id: Option<i32>,
    pub triggering_spell_difficulty: u8,
    pub triggering_spell_is_triggered: bool,
    pub triggering_spell_from_item: bool,
    pub triggering_spell_triggered_by_aura_spell_id: Option<i32>,
    pub triggering_spell_proc_chain_length: i32,
    pub triggering_spell_has_positive_power_cost: Option<bool>,
    /// Weapon attack speed in milliseconds for classic weapon PPM calculation
    /// (`Unit::GetPPMProcChance`).
    pub weapon_speed_ms: Option<u32>,
    /// True for off-hand melee weapon swings (`OFF_ATTACK`), false for main-hand.
    pub is_offhand_attack: bool,
    /// Damage dealt by the triggering hit (used for breakable CC threshold checks).
    pub damage_amount: u32,
    /// Heal amount applied by the triggering event.
    pub heal_amount: u32,
}

/// Summary of proc dispatch outcomes for observability and focused testing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProcDispatchSummaryLikeCpp {
    pub triggered_auras: usize,
    pub triggered_spells: Vec<i32>,
    pub triggered_damage_effects: usize,
    pub broken_cc_slots: Vec<u8>,
    pub expired_slots: Vec<u8>,
}

/// Classic C++ `Unit::GetPPMProcChance(WeaponSpeed, PPM)` (`Unit.cpp`):
/// `WeaponSpeed * PPM / 600.0f` (returns percentage in `[0.0, 100.0+]`).
pub fn calc_ppm_proc_chance_like_cpp(weapon_speed_ms: u32, procs_per_minute: f32) -> f32 {
    if procs_per_minute <= 0.0 || weapon_speed_ms == 0 {
        return 0.0;
    }
    (weapon_speed_ms as f32) * procs_per_minute / 600.0
}

/// C++ `Aura::CalcPPMProcChance` (`SpellAuras.cpp:1997-2012`): real-PPM formula
/// with bad-luck protection (`seconds_since_last_attempt` clamped to 10s,
/// `seconds_since_last_proc` clamped to 1000s), returning percentage `[0.0, 100.0]`.
pub fn calc_real_ppm_proc_chance_like_cpp(
    ppm: f32,
    seconds_since_last_attempt: f32,
    seconds_since_last_proc: f32,
) -> f32 {
    if ppm <= 0.0 {
        return 0.0;
    }
    let average_proc_interval = 60.0 / ppm;
    let attempt_secs = seconds_since_last_attempt.clamp(0.0, 10.0);
    let proc_secs = seconds_since_last_proc.clamp(0.0, 1000.0);
    let bad_luck_mult = (1.0 + ((proc_secs / average_proc_interval - 1.5) * 3.0)).max(1.0);
    let chance = (bad_luck_mult * ppm * attempt_secs / 60.0).clamp(0.0, 1.0);
    chance * 100.0
}

/// C++ `Aura::CalcProcChance` (`SpellAuras.cpp:1944-1971`).
pub fn calc_proc_chance_like_cpp(
    proc_entry: &SpellProcEntryLikeCpp,
    weapon_speed_ms: Option<u32>,
    actor_level: u8,
    seconds_since_last_attempt: Option<f32>,
    seconds_since_last_proc: Option<f32>,
) -> f32 {
    let mut chance = proc_entry.chance;
    if proc_entry.procs_per_minute > 0.0 {
        if let Some(speed_ms) = weapon_speed_ms {
            chance = calc_ppm_proc_chance_like_cpp(speed_ms, proc_entry.procs_per_minute);
        } else if let (Some(attempt_s), Some(success_s)) =
            (seconds_since_last_attempt, seconds_since_last_proc)
        {
            chance = calc_real_ppm_proc_chance_like_cpp(
                proc_entry.procs_per_minute,
                attempt_s,
                success_s,
            );
        }
    }
    if (proc_entry.attributes_mask & PROC_ATTR_REDUCE_PROC_60_LIKE_CPP) != 0 && actor_level > 60 {
        let factor = (1.0 - f32::from(actor_level - 60) / 30.0).max(0.0);
        chance *= factor;
    }
    chance
}

fn is_breakable_cc_aura_type(aura_type: i32) -> bool {
    matches!(
        aura_type,
        aura_types::SPELL_AURA_MOD_CONFUSE
            | aura_types::SPELL_AURA_MOD_FEAR
            | aura_types::SPELL_AURA_MOD_STUN
            | aura_types::SPELL_AURA_MOD_ROOT
            | aura_types::SPELL_AURA_TRANSFORM
    )
}

fn resolve_spell_proc_entry_like_cpp(
    catalogs: &wow_world_core::session::SessionCatalogs,
    spell_id: i32,
    difficulty_id: u8,
) -> Option<SpellProcEntryLikeCpp> {
    let Ok(spell_id_u32) = u32::try_from(spell_id) else {
        return None;
    };
    let difficulty_store = catalogs.difficulty_store().map(AsRef::as_ref);
    if let Some(store) = catalogs.spell_catalogs.spell_proc_store.as_deref()
        && let Some(entry) = store.spell_proc_entry_with_fallback_like_cpp(
            spell_id_u32,
            u32::from(difficulty_id),
            |diff| {
                let d = u8::try_from(diff).ok()?;
                if d == 0 {
                    return None;
                }
                let fb = difficulty_store
                    .and_then(|s| s.get(u32::from(d)))
                    .map_or(0, |row| row.fallback_difficulty_id);
                if fb == d { None } else { Some(u32::from(fb)) }
            },
        )
    {
        return Some(entry.clone());
    }

    // Fallback to DB2 `SpellAuraOptions` implicit proc fields when no explicit
    // `spell_proc` override row is installed.
    let aura_options = catalogs
        .spell_catalogs
        .spell_aura_options_store
        .as_deref()?;
    let opt = aura_options
        .entries_like_cpp()
        .find(|row| row.spell_id == spell_id_u32 && row.difficulty_id == difficulty_id)
        .or_else(|| {
            aura_options
                .entries_like_cpp()
                .find(|row| row.spell_id == spell_id_u32 && row.difficulty_id == 0)
        })?;
    let proc_flags = [opt.proc_type_mask[0] as u32, opt.proc_type_mask[1] as u32];
    if proc_flags[0] == 0 && proc_flags[1] == 0 {
        return None;
    }
    let chance = if opt.proc_chance > 0 {
        f32::from(opt.proc_chance)
    } else {
        100.0
    };
    Some(SpellProcEntryLikeCpp {
        school_mask: 0,
        spell_family_name: 0,
        spell_family_mask: [0; 4],
        proc_flags,
        spell_type_mask: wow_data::spell::PROC_SPELL_TYPE_MASK_ALL_LIKE_CPP,
        spell_phase_mask: wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: 0,
        attributes_mask: 0,
        disable_effects_mask: 0,
        procs_per_minute: 0.0,
        chance,
        cooldown_ms: opt.proc_category_recovery.max(0) as u32,
        charges: opt.proc_charges.max(0) as u32,
    })
}

fn spell_attrs_for_difficulty(
    catalogs: &wow_world_core::session::SessionCatalogs,
    spell_id: i32,
    difficulty_id: u8,
) -> [u32; 15] {
    catalogs
        .spell_store()
        .and_then(|store| {
            store.misc_attributes_for_difficulty_like_cpp(
                spell_id,
                difficulty_id,
                catalogs.difficulty_store().map(AsRef::as_ref),
            )
        })
        .unwrap_or([0; 15])
}

#[derive(Debug, Clone)]
struct PlannedProcEffect {
    aura_type: i32,
    trigger_spell_id: i32,
    base_amount: i32,
}

#[derive(Debug, Clone)]
struct PlannedProcExecution {
    owner_is_player: bool,
    owner_guid: ObjectGuid,
    slot: u8,
    aura_spell_id: i32,
    proc_target_guid: ObjectGuid,
    use_stacks_for_charges: bool,
    consume_charges_after_proc: bool,
    burn_charge_without_effects: bool,
    effects: Vec<PlannedProcEffect>,
}

/// Evaluate candidate proc auras on one unit (`AuraSubsystem`) and apply C++
/// `PrepareProcToTrigger` (charge drop, cooldown, attempt/success timestamps)
/// atomically while holding the unit borrow.
#[allow(clippy::too_many_arguments)]
fn collect_and_prepare_unit_procs_like_cpp(
    catalogs: &wow_world_core::session::SessionCatalogs,
    auras: &mut wow_entities::AuraSubsystem,
    owner_is_player: bool,
    owner_guid: ObjectGuid,
    owner_level: u8,
    actor_is_player: bool,
    actor_level: u8,
    type_mask: [u32; 2],
    proc_target_guid: ObjectGuid,
    event: &ProcEventRuntimeInfoLikeCpp,
    event_spell_attrs: [u32; 15],
    event_spell_family: Option<SpellProcEventSpellInfoLikeCpp>,
    now: Instant,
    roll: &mut dyn FnMut(f32) -> bool,
) -> Vec<PlannedProcExecution> {
    if (type_mask[0] == 0 && type_mask[1] == 0) || !auras.can_proc() {
        return Vec::new();
    }
    let Some(spell_store) = catalogs.spell_store() else {
        return Vec::new();
    };
    let difficulties = catalogs.difficulty_store().map(AsRef::as_ref);
    let taken_hit = (type_mask[0] & TAKEN_HIT_PROC_FLAG_MASK_LIKE_CPP) != 0;

    let mut slots: Vec<(u8, i32, u8, u32, Instant)> = auras
        .runtime_applications_like_cpp()
        .values()
        .map(|app| {
            (
                app.slot,
                app.spell_id,
                app.difficulty_id,
                app.effect_mask,
                app.applied_at,
            )
        })
        .collect();
    slots.sort_unstable_by_key(|(slot, ..)| *slot);

    let event_data = SpellProcEventInfoLikeCpp {
        type_mask,
        actor_is_player,
        action_target_exists: !event.action_target_guid.is_empty(),
        action_target_is_honor_or_xp: true,
        proc_spell_has_positive_power_cost: event.triggering_spell_has_positive_power_cost,
        school_mask: event.school_mask,
        spell_info: event_spell_family,
        spell_type_mask: event.spell_type_mask,
        spell_phase_mask: event.spell_phase_mask,
        hit_mask: event.hit_mask,
    };

    let mut planned = Vec::new();
    let do_not_consume_resources =
        (event_spell_attrs[6] & attributes::SPELL_ATTR6_DO_NOT_CONSUME_RESOURCES) != 0;

    for (slot, aura_spell_id, aura_difficulty, aura_effect_mask, applied_at) in slots {
        let Some(proc_entry) =
            resolve_spell_proc_entry_like_cpp(catalogs, aura_spell_id, aura_difficulty)
        else {
            continue;
        };
        let aura_attrs = spell_attrs_for_difficulty(catalogs, aura_spell_id, aura_difficulty);

        // C++ `Aura::GetProcEffectMask` (`SpellAuras.cpp:1802-1835`):
        if event.triggering_spell_id.is_some() {
            // Do not allow an aura to proc from a spell triggered by itself.
            if event.triggering_spell_triggered_by_aura_spell_id == Some(aura_spell_id) {
                continue;
            }
            // Triggered spells cannot proc unless explicitly allowed.
            let can_proc_from_procs = (aura_attrs[3] & attributes::SPELL_ATTR3_CAN_PROC_FROM_PROCS)
                != 0
                || (proc_entry.attributes_mask & PROC_ATTR_TRIGGERED_CAN_PROC_LIKE_CPP) != 0
                || (type_mask[0] & AUTO_ATTACK_PROC_FLAG_MASK_LIKE_CPP) != 0;
            if !can_proc_from_procs
                && event.triggering_spell_is_triggered
                && (event_spell_attrs[3] & attributes::SPELL_ATTR3_NOT_A_PROC) == 0
            {
                continue;
            }
            if taken_hit {
                if (event_spell_attrs[3] & attributes::SPELL_ATTR3_SUPPRESS_TARGET_PROCS) != 0
                    && (aura_attrs[7]
                        & attributes::SPELL_ATTR7_CAN_PROC_FROM_SUPPRESSED_TARGET_PROCS)
                        == 0
                {
                    continue;
                }
            } else if (event_spell_attrs[3] & attributes::SPELL_ATTR3_SUPPRESS_CASTER_PROCS) != 0
                && (event_spell_attrs[12]
                    & attributes::SPELL_ATTR12_ENABLE_PROCS_FROM_SUPPRESSED_CASTER_PROCS)
                    == 0
                && (aura_attrs[12] & attributes::SPELL_ATTR12_CAN_PROC_FROM_SUPPRESSED_CASTER_PROCS)
                    == 0
            {
                continue;
            }
        }

        let default_charges = proc_entry.charges.min(u32::from(u8::MAX)) as u8;
        let state = auras.aura_proc_state_mut_or_init_like_cpp(slot, default_charges, applied_at);
        if state.using_charges && state.remain_charges == 0 {
            continue;
        }
        if state.is_on_cooldown(now) {
            continue;
        }

        // C++ `SpellMgr::CanSpellTriggerProcOnEvent` (`SpellAuras.cpp:1862`).
        if !can_spell_trigger_proc_on_event_like_cpp(&proc_entry, &event_data) {
            continue;
        }

        let effects_slice = spell_store
            .effects_for_difficulty_like_cpp(aura_spell_id, aura_difficulty, difficulties)
            .filter(|slice| !slice.is_empty())
            .or_else(|| {
                spell_store
                    .get(aura_spell_id)
                    .map(wow_data::SpellInfo::effects)
            });
        let Some(effects_slice) = effects_slice else {
            continue;
        };

        let mut matching_effects = Vec::new();
        for eff in effects_slice {
            if eff.effect_index >= 32 {
                continue;
            }
            let bit = 1u32 << eff.effect_index;
            if (aura_effect_mask & bit) == 0 || (proc_entry.disable_effects_mask & bit) != 0 {
                continue;
            }
            let handles_proc = match eff.effect_aura {
                aura_types::SPELL_AURA_PROC_TRIGGER_SPELL
                | aura_types::SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE
                | aura_types::SPELL_AURA_PROC_TRIGGER_DAMAGE => true,
                aura_types::SPELL_AURA_DUMMY => eff.effect_trigger_spell > 0,
                t if is_breakable_cc_aura_type(t) => taken_hit && event.damage_amount > 0,
                _ => false,
            };
            if handles_proc {
                matching_effects.push(PlannedProcEffect {
                    aura_type: eff.effect_aura,
                    trigger_spell_id: eff.effect_trigger_spell,
                    base_amount: eff.effect_base_points,
                });
            }
        }
        if matching_effects.is_empty() {
            continue;
        }

        let secs_since_attempt = now
            .saturating_duration_since(state.last_proc_attempt)
            .as_secs_f32();
        let secs_since_success = now
            .saturating_duration_since(state.last_proc_success)
            .as_secs_f32();
        let chance = calc_proc_chance_like_cpp(
            &proc_entry,
            event.weapon_speed_ms,
            if actor_level > 0 {
                actor_level
            } else {
                owner_level
            },
            Some(secs_since_attempt),
            Some(secs_since_success),
        );
        state.record_attempt(now);

        let rolled = roll(chance);
        let use_stacks =
            (proc_entry.attributes_mask & PROC_ATTR_USE_STACKS_FOR_CHARGES_LIKE_CPP) != 0;

        if rolled {
            let mut consume_charges_after_proc = false;
            if !use_stacks && state.using_charges && !do_not_consume_resources {
                state.drop_charge();
                consume_charges_after_proc = state.remain_charges == 0;
            }
            state.add_cooldown(proc_entry.cooldown_ms, now);
            state.record_success(now);

            let effective_target =
                if (aura_attrs[8] & attributes::SPELL_ATTR8_TARGET_PROCS_ON_CASTER) != 0
                    && taken_hit
                {
                    event.actor_guid
                } else {
                    proc_target_guid
                };
            planned.push(PlannedProcExecution {
                owner_is_player,
                owner_guid,
                slot,
                aura_spell_id,
                proc_target_guid: effective_target,
                use_stacks_for_charges: use_stacks,
                consume_charges_after_proc,
                burn_charge_without_effects: false,
                effects: matching_effects,
            });
        } else {
            // C++ `Unit::GetProcAurasTriggeredOnEvent` (`Unit.cpp:9771-9783`):
            if (aura_attrs[2] & attributes::SPELL_ATTR2_PROC_COOLDOWN_ON_FAILURE) != 0 {
                state.add_cooldown(proc_entry.cooldown_ms, now);
            }
            if (aura_attrs[0] & attributes::SPELL_ATTR0_PROC_FAILURE_BURNS_CHARGE) != 0 {
                let mut consume_charges_after_proc = false;
                if !use_stacks && state.using_charges && !do_not_consume_resources {
                    state.drop_charge();
                    consume_charges_after_proc = state.remain_charges == 0;
                }
                planned.push(PlannedProcExecution {
                    owner_is_player,
                    owner_guid,
                    slot,
                    aura_spell_id,
                    proc_target_guid,
                    use_stacks_for_charges: use_stacks,
                    consume_charges_after_proc,
                    burn_charge_without_effects: true,
                    effects: Vec::new(),
                });
            }
        }
    }

    planned
}

/// Collect player weapon-enchant combat spell procs on melee swings
/// (`Player::CastItemCombatSpell`, using `spell_enchant_proc_event_like_cpp`).
fn collect_weapon_enchant_procs_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    event: &ProcEventRuntimeInfoLikeCpp,
    roll: &mut dyn FnMut(f32) -> bool,
) -> Vec<(i32, ObjectGuid)> {
    let melee_swing = (event.type_mask_actor[0]
        & (PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP
            | PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP
            | PROC_FLAG_OFF_HAND_WEAPON_SWING_LIKE_CPP))
        != 0;
    if !melee_swing || event.action_target_guid.is_empty() {
        return Vec::new();
    }
    let Some(player_guid) = host.player_guid() else {
        return Vec::new();
    };
    if event.actor_guid != player_guid {
        return Vec::new();
    }
    let equip_slot = if event.is_offhand_attack {
        EQUIPMENT_SLOT_OFFHAND
    } else {
        EQUIPMENT_SLOT_MAINHAND
    };
    let enchant_ids: Vec<u32> = host
        .core()
        .with_owned_player_like_cpp(|player| {
            let item_guid = player.get_item_by_pos(INVENTORY_SLOT_BAG_0, equip_slot)?;
            let item = player
                .inventory_runtime_like_cpp()
                .item_objects()
                .get(&item_guid)?;
            Some(
                item.data()
                    .enchantments
                    .iter()
                    .filter_map(|e| u32::try_from(e.id).ok().filter(|&id| id > 0))
                    .collect::<Vec<_>>(),
            )
        })
        .flatten()
        .unwrap_or_default();
    if enchant_ids.is_empty() {
        return Vec::new();
    }

    let hub = host.hub_ref();
    let Some(ench_store) = hub
        .catalogs
        .spell_catalogs
        .spell_item_enchantment_store
        .as_deref()
    else {
        return Vec::new();
    };

    let mut triggered = Vec::new();
    for enchant_id in enchant_ids {
        let Some(ench) = ench_store.get(enchant_id) else {
            continue;
        };
        let proc_override = hub.catalogs.spell_enchant_proc_event_like_cpp(enchant_id);
        for idx in 0..3 {
            // C++ `ITEM_ENCHANTMENT_TYPE_COMBAT_SPELL = 1`
            if ench.effect[idx] != 1 {
                continue;
            }
            let spell_id = ench.effect_arg[idx] as i32;
            if spell_id <= 0 {
                continue;
            }
            if let Some(ov) = proc_override
                && ov.hit_mask != 0
                && (event.hit_mask & ov.hit_mask) == 0
            {
                continue;
            }
            let chance = if let Some(ov) = proc_override {
                if ov.procs_per_minute > 0.0 {
                    calc_ppm_proc_chance_like_cpp(
                        event.weapon_speed_ms.unwrap_or(2000),
                        ov.procs_per_minute,
                    )
                } else if ov.chance > 0.0 {
                    ov.chance
                } else {
                    f32::from(ench.effect_points_min[idx].max(0) as u16)
                }
            } else {
                f32::from(ench.effect_points_min[idx].max(0) as u16)
            };
            if chance > 0.0 && roll(chance) {
                triggered.push((spell_id, event.action_target_guid));
            }
        }
    }
    triggered
}

/// Production entry point mirroring C++ `Unit::ProcSkillsAndAuras` (`Unit.cpp:5382`).
pub async fn trigger_auras_proc_on_event_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    event: &ProcEventRuntimeInfoLikeCpp,
) -> ProcDispatchSummaryLikeCpp {
    let now = Instant::now();
    let batch = plan_auras_proc_with_thread_rng_like_cpp(host, event, now);
    execute_planned_proc_batch_like_cpp(host, item_guid_generator, creature_spawn_catalogs, batch)
        .await
}

fn plan_auras_proc_with_thread_rng_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    event: &ProcEventRuntimeInfoLikeCpp,
    now: Instant,
) -> Option<PlannedProcBatch> {
    let mut rng = rand::thread_rng();
    let mut roller = |chance: f32| {
        if chance <= 0.0 {
            false
        } else if chance >= 100.0 {
            true
        } else {
            rng.gen_range(0.0_f32..100.0_f32) < chance
        }
    };
    plan_auras_proc_on_event_like_cpp(host, event, now, &mut roller)
}

/// Deterministic C++ `Unit::ProcSkillsAndAuras` / `Unit::TriggerAurasProcOnEvent`
/// accepting an explicit clock (`now`) and chance roller (`roll(chance_pct) -> bool`)
/// so unit tests can assert exact proc chance, PPM, ICD, charge, and recursion contracts.
pub async fn trigger_auras_proc_on_event_with_clock_and_roller_like_cpp<
    H: SpellExecutionHostLikeCpp,
>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    event: &ProcEventRuntimeInfoLikeCpp,
    now: Instant,
    roll: &mut (dyn FnMut(f32) -> bool + Send),
) -> ProcDispatchSummaryLikeCpp {
    let batch = plan_auras_proc_on_event_like_cpp(host, event, now, roll);
    execute_planned_proc_batch_like_cpp(host, item_guid_generator, creature_spawn_catalogs, batch)
        .await
}

struct PlannedProcBatch {
    player_guid: ObjectGuid,
    next_chain_length: i32,
    old_player_chain_length: Option<i32>,
    planned: Vec<PlannedProcExecution>,
    enchant_spells: Vec<(i32, ObjectGuid)>,
}

fn plan_auras_proc_on_event_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    event: &ProcEventRuntimeInfoLikeCpp,
    now: Instant,
    roll: &mut dyn FnMut(f32) -> bool,
) -> Option<PlannedProcBatch> {
    // C++ `Unit::ProcSkillsAndAuras` (`Unit.cpp:5386-5391`): recursion guard.
    if event.triggering_spell_proc_chain_length >= PROC_CHAIN_HARD_LIMIT_LIKE_CPP {
        tracing::error!(
            chain_length = event.triggering_spell_proc_chain_length,
            spell_id = ?event.triggering_spell_id,
            "Unit::ProcSkillsAndAuras: proc chain hard limit reached; aborting proc recursion"
        );
        return None;
    }

    let player_guid = host.player_guid()?;

    let (event_spell_attrs, event_spell_family) = {
        let hub = host.hub_ref();
        match event.triggering_spell_id {
            Some(spell_id) => {
                let attrs = spell_attrs_for_difficulty(
                    hub.catalogs,
                    spell_id,
                    event.triggering_spell_difficulty,
                );
                let family = hub
                    .catalogs
                    .spell_class_options_store()
                    .and_then(|store| {
                        resolve_spell_family(
                            store.as_ref(),
                            spell_id,
                            event.triggering_spell_difficulty,
                            hub.catalogs.difficulty_store().map(AsRef::as_ref),
                        )
                        .ok()
                    })
                    .map(|(name, mask)| SpellProcEventSpellInfoLikeCpp {
                        spell_family_name: u32::from(name),
                        spell_family_mask: mask,
                    });
                (attrs, family)
            }
            None => ([0; 15], None),
        }
    };

    let actor_is_player = event.actor_guid == player_guid;
    let target_is_player = event.action_target_guid == player_guid;
    let player_level = host
        .core()
        .with_owned_player_like_cpp(|p| p.unit().data().level as u8)
        .unwrap_or(1);

    let mut planned = Vec::new();
    let mut old_player_chain_length: Option<i32> = None;
    let mut next_chain_length = event.triggering_spell_proc_chain_length + 1;

    if actor_is_player || target_is_player {
        let current_chain = host
            .core()
            .with_owned_player_like_cpp(|p| p.unit().subsystems().auras.proc_chain_length)
            .unwrap_or(0);
        if current_chain >= PROC_CHAIN_HARD_LIMIT_LIKE_CPP {
            return None;
        }
        old_player_chain_length = Some(current_chain);
        next_chain_length = (current_chain + 1).max(event.triggering_spell_proc_chain_length + 1);

        let hub = host.hub_ref();
        let mut player_planned = Vec::new();
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            auras.proc_chain_length = next_chain_length;
            if actor_is_player && (event.type_mask_actor[0] != 0 || event.type_mask_actor[1] != 0) {
                let proc_target = if event.action_target_guid.is_empty() {
                    player_guid
                } else {
                    event.action_target_guid
                };
                player_planned.extend(collect_and_prepare_unit_procs_like_cpp(
                    hub.catalogs,
                    auras,
                    true,
                    player_guid,
                    player_level,
                    true,
                    player_level,
                    event.type_mask_actor,
                    proc_target,
                    event,
                    event_spell_attrs,
                    event_spell_family,
                    now,
                    roll,
                ));
            }
            if target_is_player
                && (event.type_mask_action_target[0] != 0 || event.type_mask_action_target[1] != 0)
            {
                let proc_target = if event.actor_guid.is_empty() {
                    player_guid
                } else {
                    event.actor_guid
                };
                player_planned.extend(collect_and_prepare_unit_procs_like_cpp(
                    hub.catalogs,
                    auras,
                    true,
                    player_guid,
                    player_level,
                    actor_is_player,
                    player_level,
                    event.type_mask_action_target,
                    proc_target,
                    event,
                    event_spell_attrs,
                    event_spell_family,
                    now,
                    roll,
                ));
            }
        });
        planned.extend(player_planned);
    }

    if !target_is_player
        && !event.action_target_guid.is_empty()
        && event.action_target_guid.is_creature()
        && (event.type_mask_action_target[0] != 0 || event.type_mask_action_target[1] != 0)
    {
        let hub = host.hub_mut();
        let catalogs = &*hub.catalogs;
        let mut creature_planned = Vec::new();
        let _ = hub.core.mutate_canonical_creature_by_guid_like_cpp(
            event.action_target_guid,
            |creature| {
                let c_level = creature.unit().data().level as u8;
                let auras = &mut creature.unit_mut().subsystems_mut().auras;
                creature_planned.extend(collect_and_prepare_unit_procs_like_cpp(
                    catalogs,
                    auras,
                    false,
                    event.action_target_guid,
                    c_level,
                    actor_is_player,
                    if actor_is_player {
                        player_level
                    } else {
                        c_level
                    },
                    event.type_mask_action_target,
                    event.actor_guid,
                    event,
                    event_spell_attrs,
                    event_spell_family,
                    now,
                    roll,
                ));
            },
        );
        planned.extend(creature_planned);
    }

    let enchant_spells = collect_weapon_enchant_procs_like_cpp(host, event, roll);

    Some(PlannedProcBatch {
        player_guid,
        next_chain_length,
        old_player_chain_length,
        planned,
        enchant_spells,
    })
}

async fn execute_planned_proc_batch_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    batch: Option<PlannedProcBatch>,
) -> ProcDispatchSummaryLikeCpp {
    let mut summary = ProcDispatchSummaryLikeCpp::default();
    let Some(PlannedProcBatch {
        player_guid,
        next_chain_length,
        old_player_chain_length,
        planned,
        enchant_spells,
    }) = batch
    else {
        return summary;
    };

    // Execute every planned proc effect strictly outside any map/entity lock!
    for item in planned {
        if !item.burn_charge_without_effects {
            summary.triggered_auras += 1;
            for eff in &item.effects {
                match eff.aura_type {
                    aura_types::SPELL_AURA_PROC_TRIGGER_SPELL
                    | aura_types::SPELL_AURA_DUMMY
                    | aura_types::SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE => {
                        if eff.trigger_spell_id <= 0 {
                            continue;
                        }
                        let spell_exists = host
                            .hub_ref()
                            .catalogs
                            .spell_store()
                            .is_some_and(|store| store.get(eff.trigger_spell_id).is_some());
                        if !spell_exists {
                            tracing::error!(
                                aura_spell_id = item.aura_spell_id,
                                trigger_spell_id = eff.trigger_spell_id,
                                "AuraEffect::HandleProcTriggerSpellAuraProc: triggered spell missing from SpellStore"
                            );
                            continue;
                        }
                        let mut metadata = SpellCastMetadata::default();
                        metadata.caster_guid_override = Some(item.owner_guid);
                        metadata.trigger_cast_flags_like_cpp = TRIGGERED_FULL_MASK_LIKE_CPP;
                        metadata.triggering_aura_spell_id_like_cpp = Some(item.aura_spell_id);
                        metadata.proc_chain_length_like_cpp = next_chain_length;
                        if eff.aura_type == aura_types::SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE {
                            metadata.triggered_effect_base_points_override_like_cpp =
                                Some(eff.base_amount);
                        }
                        let cast_res = Box::pin(
                            crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                                host,
                                item_guid_generator,
                                creature_spawn_catalogs,
                                eff.trigger_spell_id,
                                item.proc_target_guid,
                                ObjectGuid::EMPTY,
                                SpellCastVisual::default(),
                                SpellTargetData::default(),
                                metadata,
                            ),
                        )
                        .await;
                        if cast_res.is_ok() {
                            summary.triggered_spells.push(eff.trigger_spell_id);
                        }
                    }
                    aura_types::SPELL_AURA_PROC_TRIGGER_DAMAGE => {
                        if let Ok(damage) = u32::try_from(eff.base_amount)
                            && damage > 0
                            && !item.proc_target_guid.is_empty()
                        {
                            let cast_id = ObjectGuid::EMPTY;
                            if host
                                .apply_damage_from_caster_like_cpp(
                                    item_guid_generator,
                                    Some(item.aura_spell_id),
                                    item.owner_guid,
                                    item.proc_target_guid,
                                    damage,
                                    cast_id,
                                    0,
                                )
                                .await
                                .is_ok()
                            {
                                summary.triggered_damage_effects += 1;
                            }
                        }
                    }
                    t if is_breakable_cc_aura_type(t) => {
                        if item.owner_is_player {
                            if host.remove_aura(item.slot).is_ok() {
                                crate::sync_player_cc_unit_flags_like_cpp(host);
                                summary.broken_cc_slots.push(item.slot);
                            }
                        } else {
                            let removed = host
                                .core_mut()
                                .mutate_canonical_creature_by_guid_like_cpp(
                                    item.owner_guid,
                                    |creature| {
                                        creature
                                            .unit_mut()
                                            .subsystems_mut()
                                            .auras
                                            .remove_runtime_application_like_cpp(item.slot)
                                            .is_some()
                                    },
                                )
                                .unwrap_or(false);
                            if removed {
                                summary.broken_cc_slots.push(item.slot);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        // C++ `Aura::ConsumeProcCharges` (`SpellAuras.cpp:1780-1792`):
        if item.use_stacks_for_charges {
            let should_remove = if item.owner_is_player {
                host.core()
                    .mutate_canonical_player_like_cpp(|player| {
                        player
                            .unit_mut()
                            .subsystems_mut()
                            .auras
                            .mod_runtime_aura_stack_count_like_cpp(item.slot, -1)
                            == Some(0)
                    })
                    .unwrap_or(false)
            } else {
                host.core_mut()
                    .mutate_canonical_creature_by_guid_like_cpp(item.owner_guid, |creature| {
                        creature
                            .unit_mut()
                            .subsystems_mut()
                            .auras
                            .mod_runtime_aura_stack_count_like_cpp(item.slot, -1)
                            == Some(0)
                    })
                    .unwrap_or(false)
            };
            if should_remove {
                remove_expired_proc_aura_like_cpp(
                    host,
                    item.owner_is_player,
                    item.owner_guid,
                    item.slot,
                    &mut summary,
                );
            }
        } else if item.consume_charges_after_proc {
            remove_expired_proc_aura_like_cpp(
                host,
                item.owner_is_player,
                item.owner_guid,
                item.slot,
                &mut summary,
            );
        }
    }

    // Execute triggered weapon enchantment spells outside all entity locks.
    for (spell_id, target_guid) in enchant_spells {
        let spell_exists = host
            .hub_ref()
            .catalogs
            .spell_store()
            .is_some_and(|store| store.get(spell_id).is_some());
        if !spell_exists {
            continue;
        }
        let mut metadata = SpellCastMetadata::default();
        metadata.caster_guid_override = Some(player_guid);
        metadata.trigger_cast_flags_like_cpp = TRIGGERED_FULL_MASK_LIKE_CPP;
        metadata.proc_chain_length_like_cpp = next_chain_length;
        let cast_res = Box::pin(
            crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                spell_id,
                target_guid,
                ObjectGuid::EMPTY,
                SpellCastVisual::default(),
                SpellTargetData::default(),
                metadata,
            ),
        )
        .await;
        if cast_res.is_ok() {
            summary.triggered_spells.push(spell_id);
        }
    }

    // Restore `proc_chain_length` (`Unit.cpp:9863`).
    if let Some(old_len) = old_player_chain_length {
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            player.unit_mut().subsystems_mut().auras.proc_chain_length = old_len;
        });
    }

    summary
}

fn remove_expired_proc_aura_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    owner_is_player: bool,
    owner_guid: ObjectGuid,
    slot: u8,
    summary: &mut ProcDispatchSummaryLikeCpp,
) {
    if owner_is_player {
        if host.remove_aura(slot).is_ok() {
            crate::sync_player_cc_unit_flags_like_cpp(host);
            summary.expired_slots.push(slot);
        }
    } else {
        let removed = host
            .core_mut()
            .mutate_canonical_creature_by_guid_like_cpp(owner_guid, |creature| {
                creature
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .remove_runtime_application_like_cpp(slot)
                    .is_some()
            })
            .unwrap_or(false);
        if removed {
            summary.expired_slots.push(slot);
        }
    }
}

/// Convenience helper for melee swing delivery (`session_commands.rs` /
/// `ApplyPlayerMeleeResultLikeCpp` & `ApplyCreatureMeleeDamageLikeCpp`):
/// skips silently when `creature_spawns` catalog is absent.
pub async fn trigger_melee_proc_on_player_session_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    event: &ProcEventRuntimeInfoLikeCpp,
) -> ProcDispatchSummaryLikeCpp {
    let Some(creature_spawn_catalogs) = host.split_spell_state_ref().0.creature_spawns.clone()
    else {
        return ProcDispatchSummaryLikeCpp::default();
    };
    trigger_auras_proc_on_event_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs.as_ref(),
        event,
    )
    .await
}

/// C++ `MovementHandler.cpp:463`:
/// `Unit::ProcSkillsAndAuras(plrMover, nullptr, PROC_FLAG_JUMP, PROC_FLAG_NONE, PROC_SPELL_TYPE_MASK_ALL, PROC_SPELL_PHASE_NONE, PROC_HIT_NONE, nullptr, nullptr, nullptr);`
pub async fn trigger_player_jump_proc_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
) {
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    let event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: player_guid,
        action_target_guid: ObjectGuid::EMPTY,
        type_mask_actor: [wow_data::spell::PROC_FLAG_JUMP_LIKE_CPP, 0],
        type_mask_action_target: [0, 0],
        spell_type_mask: wow_data::spell::PROC_SPELL_TYPE_MASK_ALL_LIKE_CPP,
        spell_phase_mask: 0,
        hit_mask: 0,
        school_mask: 0,
        triggering_spell_id: None,
        triggering_spell_difficulty: 0,
        triggering_spell_is_triggered: false,
        triggering_spell_from_item: false,
        triggering_spell_triggered_by_aura_spell_id: None,
        triggering_spell_proc_chain_length: 0,
        triggering_spell_has_positive_power_cost: None,
        weapon_speed_ms: None,
        is_offhand_attack: false,
        damage_amount: 0,
        heal_amount: 0,
    };
    let _ = trigger_auras_proc_on_event_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        &event,
    )
    .await;
}

const HITINFO_OFFHAND_LIKE_CPP: u32 = 0x0000_0004;
const HITINFO_MISS_LIKE_CPP: u32 = 0x0000_0010;
const HITINFO_CRITICALHIT_LIKE_CPP: u32 = 0x0000_0200;
const HITINFO_BLOCK_LIKE_CPP: u32 = 0x0000_2000;

/// Map C++ `CalcDamageInfo::HitInfo` (`UnitDefines.h:443-457`) into `ProcFlagsHit`.
pub fn melee_hit_mask_from_hit_info_like_cpp(hit_info: u32) -> u32 {
    if (hit_info & HITINFO_MISS_LIKE_CPP) != 0 {
        return wow_data::spell::PROC_HIT_MISS_LIKE_CPP;
    }
    let mut mask = if (hit_info & HITINFO_CRITICALHIT_LIKE_CPP) != 0 {
        wow_data::spell::PROC_HIT_CRITICAL_LIKE_CPP
    } else {
        wow_data::spell::PROC_HIT_NORMAL_LIKE_CPP
    };
    if (hit_info & HITINFO_BLOCK_LIKE_CPP) != 0 {
        mask |= wow_data::spell::PROC_HIT_BLOCK_LIKE_CPP;
    }
    mask
}

/// Dispatch melee dealt procs for each swing in `ApplyPlayerMeleeResultLikeCppCommand`.
pub async fn trigger_player_melee_swings_proc_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    attacker_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    swings: &[(u32, u32)],
) {
    if victim_guid.is_empty() || swings.is_empty() {
        return;
    }
    let weapon_speed_ms = host
        .core()
        .with_owned_player_like_cpp(|p| p.unit().base_attack_speed()[0])
        .unwrap_or(2000);
    for &(hit_info, damage) in swings {
        let is_offhand = (hit_info & HITINFO_OFFHAND_LIKE_CPP) != 0;
        let hand_flag = if is_offhand {
            PROC_FLAG_OFF_HAND_WEAPON_SWING_LIKE_CPP
        } else {
            PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP
        };
        let event = ProcEventRuntimeInfoLikeCpp {
            actor_guid: attacker_guid,
            action_target_guid: victim_guid,
            type_mask_actor: [PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP | hand_flag, 0],
            type_mask_action_target: [
                PROC_FLAG_TAKE_MELEE_SWING_LIKE_CPP
                    | if damage > 0 {
                        PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP
                    } else {
                        0
                    },
                0,
            ],
            spell_type_mask: wow_data::spell::PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
            spell_phase_mask: wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP,
            hit_mask: melee_hit_mask_from_hit_info_like_cpp(hit_info),
            school_mask: 1,
            weapon_speed_ms: Some(weapon_speed_ms),
            is_offhand_attack: is_offhand,
            damage_amount: damage,
            ..Default::default()
        };
        let _ =
            trigger_melee_proc_on_player_session_like_cpp(host, item_guid_generator, &event).await;
    }
}

/// Dispatch melee taken procs when a creature hits the canonical player.
pub async fn trigger_creature_melee_taken_proc_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    attacker_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    hit_info: u32,
    damage: u32,
) {
    let event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: attacker_guid,
        action_target_guid: victim_guid,
        type_mask_actor: [0, 0],
        type_mask_action_target: [
            PROC_FLAG_TAKE_MELEE_SWING_LIKE_CPP
                | if damage > 0 {
                    PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP
                } else {
                    0
                },
            0,
        ],
        spell_type_mask: wow_data::spell::PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: melee_hit_mask_from_hit_info_like_cpp(hit_info),
        school_mask: 1,
        damage_amount: damage,
        ..Default::default()
    };
    let _ = trigger_melee_proc_on_player_session_like_cpp(host, item_guid_generator, &event).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ppm_real_ppm_level60_and_hit_mask_match_cpp() {
        // Classic weapon PPM: 2400ms * 10 PPM / 600 = 40.0%
        assert!((calc_ppm_proc_chance_like_cpp(2400, 10.0) - 40.0).abs() < 1e-4);
        assert_eq!(calc_ppm_proc_chance_like_cpp(0, 10.0), 0.0);
        assert_eq!(calc_ppm_proc_chance_like_cpp(2400, 0.0), 0.0);

        // Real-PPM: 6 PPM (avg interval 10s), 2s since attempt, 5s since proc -> mult=1.0, 20%
        let rppm_base = calc_real_ppm_proc_chance_like_cpp(6.0, 2.0, 5.0);
        assert!((rppm_base - 20.0).abs() < 1e-4);
        // Bad-luck protection: 20s since proc (2.0x avg interval -> mult = 1 + (2.0 - 1.5)*3 = 2.5) -> 50%
        let rppm_blp = calc_real_ppm_proc_chance_like_cpp(6.0, 2.0, 20.0);
        assert!((rppm_blp - 50.0).abs() < 1e-4);

        // Level > 60 reduction (`PROC_ATTR_REDUCE_PROC_60`): lvl 75 reduces by 50%, lvl 90 -> 0%
        let entry = SpellProcEntryLikeCpp {
            school_mask: 0,
            spell_family_name: 0,
            spell_family_mask: [0; 4],
            proc_flags: [PROC_FLAG_DEAL_MELEE_SWING_LIKE_CPP, 0],
            spell_type_mask: 0,
            spell_phase_mask: 0,
            hit_mask: 0,
            attributes_mask: PROC_ATTR_REDUCE_PROC_60_LIKE_CPP,
            disable_effects_mask: 0,
            procs_per_minute: 0.0,
            chance: 80.0,
            cooldown_ms: 0,
            charges: 0,
        };
        assert!((calc_proc_chance_like_cpp(&entry, None, 60, None, None) - 80.0).abs() < 1e-4);
        assert!((calc_proc_chance_like_cpp(&entry, None, 75, None, None) - 40.0).abs() < 1e-4);
        assert!((calc_proc_chance_like_cpp(&entry, None, 90, None, None) - 0.0).abs() < 1e-4);

        // HitInfo -> ProcFlagsHit mapping
        assert_eq!(
            melee_hit_mask_from_hit_info_like_cpp(HITINFO_MISS_LIKE_CPP),
            wow_data::spell::PROC_HIT_MISS_LIKE_CPP
        );
        assert_eq!(
            melee_hit_mask_from_hit_info_like_cpp(0),
            wow_data::spell::PROC_HIT_NORMAL_LIKE_CPP
        );
        assert_eq!(
            melee_hit_mask_from_hit_info_like_cpp(
                HITINFO_CRITICALHIT_LIKE_CPP | HITINFO_BLOCK_LIKE_CPP
            ),
            wow_data::spell::PROC_HIT_CRITICAL_LIKE_CPP | wow_data::spell::PROC_HIT_BLOCK_LIKE_CPP
        );
    }
}
