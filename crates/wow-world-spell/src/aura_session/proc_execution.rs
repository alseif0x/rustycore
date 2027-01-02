// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Planned proc batch execution, melee/jump triggers, and unit tests.

use std::sync::atomic::{AtomicI64, Ordering};

use super::*;

static NEXT_PROC_FALLBACK_CAST_COUNTER: AtomicI64 = AtomicI64::new(1);

/// C++ `Spell::Spell()` (`Spell.cpp:580-583`): every triggered/proc spell must
/// carry a non-empty `HighGuid::Cast` `m_castId` and resolved `SpellCastVisual`;
/// emitting `ObjectGuid::EMPTY` in `SMSG_SPELL_GO` crashes the 3.4.3.54261 client
/// with `ERROR #132 ACCESS_VIOLATION`.
fn proc_cast_id_and_visual_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
) -> (ObjectGuid, SpellCastVisual) {
    let cast_id = host
        .next_represented_spell_cast_guid_like_cpp(spell_id)
        .unwrap_or_else(|| {
            let counter = NEXT_PROC_FALLBACK_CAST_COUNTER.fetch_add(1, Ordering::Relaxed);
            crate::spell_cast_adapter::represented_spell_cast_guid_for_map_like_cpp(
                0,
                host.core().current_map_id,
                spell_id,
                counter,
            )
        });
    let hub = host.hub_ref();
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let spell_visual_id = u32::try_from(spell_id)
        .ok()
        .and_then(|id| {
            let store = hub
                .config
                .creature_aggro_config_like_cpp
                .spell_x_spell_visual_store
                .as_deref()?;
            let rows = wow_data::spell::resolve_spell_visual_rows(
                store,
                id,
                difficulty_id,
                hub.catalogs.difficulty_store().map(AsRef::as_ref),
            )
            .ok()?;
            rows.into_iter()
                .find(|row| {
                    row.caster_player_condition_id == 0
                        && row.viewer_player_condition_id == 0
                        && row.viewer_unit_condition_id == 0
                        && (row.caster_unit_condition_id == 0
                            || crate::eval_player_caster_unit_condition_like_cpp(
                                host.core(),
                                row.caster_unit_condition_id,
                                hub.catalogs.condition_presence.as_deref(),
                                hub.catalogs.spell_store().map(AsRef::as_ref),
                            )
                            .unwrap_or(false))
                })
                .map(|row| row.id)
        })
        .unwrap_or(0);
    (
        cast_id,
        SpellCastVisual {
            spell_visual_id,
            script_visual_id: 0,
        },
    )
}

pub(super) async fn execute_planned_proc_batch_like_cpp<H: SpellExecutionHostLikeCpp>(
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
    let script_store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_script_names_store_like_cpp()
        .cloned();
    for item in planned {
        if !item.burn_charge_without_effects {
            summary.triggered_auras += 1;
            let on_proc = crate::spell_scripts::run_session_aura_proc_hook_like_cpp(
                host.core(),
                script_store.as_deref(),
                crate::spell_scripts::AuraHookKindLikeCpp::OnProc,
                item.aura_spell_id,
                0,
                item.aura_caster_guid,
                item.owner_guid,
                item.proc_target_guid,
                item.proc_spell_id,
                item.proc_damage,
                item.proc_heal,
                item.proc_hit_mask,
                item.proc_type_mask,
                item.remain_charges,
                item.stack_amount,
            );
            if !on_proc.actions.is_empty() {
                let _ = crate::spell_scripts::flush_script_actions_for_player_host_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    on_proc.actions,
                    next_chain_length,
                )
                .await;
            }
            if !on_proc.prevent_default_action {
                for eff in &item.effects {
                    let on_eff = crate::spell_scripts::run_session_aura_proc_hook_like_cpp(
                        host.core(),
                        script_store.as_deref(),
                        crate::spell_scripts::AuraHookKindLikeCpp::OnEffectProc,
                        item.aura_spell_id,
                        eff.effect_index,
                        item.aura_caster_guid,
                        item.owner_guid,
                        item.proc_target_guid,
                        item.proc_spell_id,
                        item.proc_damage,
                        item.proc_heal,
                        item.proc_hit_mask,
                        item.proc_type_mask,
                        item.remain_charges,
                        item.stack_amount,
                    );
                    if !on_eff.actions.is_empty() {
                        let _ =
                            crate::spell_scripts::flush_script_actions_for_player_host_like_cpp(
                                host,
                                item_guid_generator,
                                creature_spawn_catalogs,
                                on_eff.actions,
                                next_chain_length,
                            )
                            .await;
                    }
                    if !on_eff.prevent_default_action {
                        match eff.aura_type {
                            aura_types::SPELL_AURA_PROC_TRIGGER_SPELL
                            | aura_types::SPELL_AURA_DUMMY
                            | aura_types::SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE => {
                                if eff.trigger_spell_id <= 0 {
                                    continue;
                                }
                                let spell_exists =
                                    host.hub_ref().catalogs.spell_store().is_some_and(|store| {
                                        store.get(eff.trigger_spell_id).is_some()
                                    });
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
                                metadata.triggering_aura_spell_id_like_cpp =
                                    Some(item.aura_spell_id);
                                metadata.proc_chain_length_like_cpp = next_chain_length;
                                if eff.aura_type
                                    == aura_types::SPELL_AURA_PROC_TRIGGER_SPELL_WITH_VALUE
                                {
                                    metadata.triggered_effect_base_points_override_like_cpp =
                                        Some(eff.base_amount);
                                }
                                let (cast_id, visual) =
                                    proc_cast_id_and_visual_like_cpp(host, eff.trigger_spell_id);
                                let cast_res = Box::pin(
                                    crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                                        host,
                                        item_guid_generator,
                                        creature_spawn_catalogs,
                                        eff.trigger_spell_id,
                                        item.proc_target_guid,
                                        cast_id,
                                        visual,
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
                                    let (cast_id, visual) =
                                        proc_cast_id_and_visual_like_cpp(host, item.aura_spell_id);
                                    if host
                                        .apply_damage_from_caster_like_cpp(
                                            item_guid_generator,
                                            Some(item.aura_spell_id),
                                            item.owner_guid,
                                            item.proc_target_guid,
                                            damage,
                                            cast_id,
                                            visual.spell_visual_id,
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
                    let after_eff = crate::spell_scripts::run_session_aura_proc_hook_like_cpp(
                        host.core(),
                        script_store.as_deref(),
                        crate::spell_scripts::AuraHookKindLikeCpp::AfterEffectProc,
                        item.aura_spell_id,
                        eff.effect_index,
                        item.aura_caster_guid,
                        item.owner_guid,
                        item.proc_target_guid,
                        item.proc_spell_id,
                        item.proc_damage,
                        item.proc_heal,
                        item.proc_hit_mask,
                        item.proc_type_mask,
                        item.remain_charges,
                        item.stack_amount,
                    );
                    if !after_eff.actions.is_empty() {
                        let _ =
                            crate::spell_scripts::flush_script_actions_for_player_host_like_cpp(
                                host,
                                item_guid_generator,
                                creature_spawn_catalogs,
                                after_eff.actions,
                                next_chain_length,
                            )
                            .await;
                    }
                }
            }
            let after_proc = crate::spell_scripts::run_session_aura_proc_hook_like_cpp(
                host.core(),
                script_store.as_deref(),
                crate::spell_scripts::AuraHookKindLikeCpp::AfterProc,
                item.aura_spell_id,
                0,
                item.aura_caster_guid,
                item.owner_guid,
                item.proc_target_guid,
                item.proc_spell_id,
                item.proc_damage,
                item.proc_heal,
                item.proc_hit_mask,
                item.proc_type_mask,
                item.remain_charges,
                item.stack_amount,
            );
            if !after_proc.actions.is_empty() {
                let _ = crate::spell_scripts::flush_script_actions_for_player_host_like_cpp(
                    host,
                    item_guid_generator,
                    creature_spawn_catalogs,
                    after_proc.actions,
                    next_chain_length,
                )
                .await;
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
    for proc_cast in enchant_spells {
        let spell_id = proc_cast.spell_id;
        let target_guid = proc_cast.target_guid;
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
        metadata.triggered_effect_base_points_override_like_cpp = proc_cast.base_points_override;
        let (cast_id, visual) = proc_cast_id_and_visual_like_cpp(host, spell_id);
        let cast_res = Box::pin(
            crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                spell_id,
                target_guid,
                cast_id,
                visual,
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

/// Dispatch C++ `Unit::ProcSkillsAndAuras` (`Unit.cpp:5382`) reactive victim-side
/// hit/crit/block procs on a remote canonical PvP player target after a spell lands.
///
/// Acquires `canonical_map_manager` briefly to evaluate the victim player's auras and
/// decrement/expire proc charges, then runs `OnProc` / `OnEffectProc` hooks strictly
/// outside any map lock. Returns `(summary, expired_victim_aura_slots)`.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_pvp_victim_spell_procs_like_cpp<H: crate::SpellEffectHostLikeCpp>(
    host: &mut H,
    map_id: u16,
    instance_id: u32,
    caster_guid: ObjectGuid,
    victim_guid: ObjectGuid,
    caster_level: u8,
    spell_id: Option<i32>,
    difficulty: u8,
    dmg_class: Option<i8>,
    school_mask: u32,
    damage_amount: u32,
    is_crit: bool,
    is_blocked: bool,
) -> (ProcDispatchSummaryLikeCpp, Vec<u8>) {
    use crate::spell_crit_and_resist::{
        SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP, SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP,
    };

    let mut summary = ProcDispatchSummaryLikeCpp::default();
    let mut expired_slots = Vec::new();
    let Some(manager) = host.core().canonical_map_manager.as_ref().cloned() else {
        return (summary, expired_slots);
    };
    let take_flag = match dmg_class {
        Some(SPELL_DAMAGE_CLASS_MELEE_LIKE_CPP) => {
            wow_data::spell::PROC_FLAG_TAKE_MELEE_ABILITY_LIKE_CPP
        }
        Some(SPELL_DAMAGE_CLASS_RANGED_LIKE_CPP) => {
            wow_data::spell::PROC_FLAG_TAKE_RANGED_ABILITY_LIKE_CPP
        }
        _ => wow_data::spell::PROC_FLAG_TAKE_HARMFUL_SPELL_LIKE_CPP,
    };
    let mut hit_mask = if is_crit {
        wow_data::spell::PROC_HIT_CRITICAL_LIKE_CPP
    } else {
        wow_data::spell::PROC_HIT_NORMAL_LIKE_CPP
    };
    if is_blocked {
        hit_mask |= wow_data::spell::PROC_HIT_BLOCK_LIKE_CPP;
    }
    let event = ProcEventRuntimeInfoLikeCpp {
        actor_guid: caster_guid,
        action_target_guid: victim_guid,
        type_mask_actor: [0, 0],
        type_mask_action_target: [take_flag | PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP, 0],
        spell_type_mask: wow_data::spell::PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
        spell_phase_mask: wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP
            | wow_data::spell::PROC_SPELL_PHASE_FINISH_LIKE_CPP,
        hit_mask,
        school_mask: (school_mask & 0xFF) as u8,
        triggering_spell_id: spell_id,
        triggering_spell_difficulty: difficulty,
        damage_amount,
        ..Default::default()
    };

    let (event_spell_attrs, event_spell_family) = {
        let hub = host.hub_ref();
        match spell_id {
            Some(sid) => {
                let attrs = spell_attrs_for_difficulty(hub.catalogs, sid, difficulty);
                let family = hub
                    .catalogs
                    .spell_class_options_store()
                    .and_then(|store| {
                        resolve_spell_family(
                            store.as_ref(),
                            sid,
                            difficulty,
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

    let blocked = std::collections::HashSet::new();
    let now = Instant::now();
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

    let planned = {
        let hub = host.hub_ref();
        let Ok(mut mgr) = manager.lock() else {
            return (summary, expired_slots);
        };
        let Some(map_entry) = mgr.find_map_mut(u32::from(map_id), instance_id) else {
            return (summary, expired_slots);
        };
        let Some(victim) = map_entry.map_mut().get_typed_player_mut(victim_guid) else {
            return (summary, expired_slots);
        };
        let victim_level = victim.unit().data().level.clamp(1, i32::from(u8::MAX)) as u8;
        let auras = &mut victim.unit_mut().subsystems_mut().auras;
        if auras.proc_chain_length >= PROC_CHAIN_HARD_LIMIT_LIKE_CPP {
            return (summary, expired_slots);
        }
        let items = collect_and_prepare_unit_procs_like_cpp(
            hub.catalogs,
            auras,
            true,
            victim_guid,
            victim_level,
            caster_guid.is_player(),
            caster_level.max(1),
            event.type_mask_action_target,
            caster_guid,
            &event,
            event_spell_attrs,
            event_spell_family,
            &blocked,
            now,
            &mut roller,
        );
        for item in &items {
            let should_remove = if item.use_stacks_for_charges {
                auras.mod_runtime_aura_stack_count_like_cpp(item.slot, -1) == Some(0)
            } else {
                item.consume_charges_after_proc
            };
            if should_remove
                && auras
                    .remove_runtime_application_like_cpp(item.slot)
                    .is_some()
            {
                expired_slots.push(item.slot);
            }
        }
        items
    };

    let script_store = host
        .hub_ref()
        .catalogs
        .spell_catalogs
        .spell_script_names_store_like_cpp()
        .cloned();
    for item in planned {
        if !item.burn_charge_without_effects {
            summary.triggered_auras += 1;
            let _ = crate::spell_scripts::run_session_aura_proc_hook_like_cpp(
                host.core(),
                script_store.as_deref(),
                crate::spell_scripts::AuraHookKindLikeCpp::OnProc,
                item.aura_spell_id,
                0,
                item.aura_caster_guid,
                item.owner_guid,
                item.proc_target_guid,
                item.proc_spell_id,
                item.proc_damage,
                item.proc_heal,
                item.proc_hit_mask,
                item.proc_type_mask,
                item.remain_charges,
                item.stack_amount,
            );
            for eff in &item.effects {
                let _ = crate::spell_scripts::run_session_aura_proc_hook_like_cpp(
                    host.core(),
                    script_store.as_deref(),
                    crate::spell_scripts::AuraHookKindLikeCpp::OnEffectProc,
                    item.aura_spell_id,
                    eff.effect_index,
                    item.aura_caster_guid,
                    item.owner_guid,
                    item.proc_target_guid,
                    item.proc_spell_id,
                    item.proc_damage,
                    item.proc_heal,
                    item.proc_hit_mask,
                    item.proc_type_mask,
                    item.remain_charges,
                    item.stack_amount,
                );
                if eff.trigger_spell_id > 0 {
                    summary.triggered_spells.push(eff.trigger_spell_id);
                }
            }
        }
    }
    summary.expired_slots = expired_slots.clone();
    (summary, expired_slots)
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
    let (mh_weapon_speed_ms, oh_weapon_speed_ms) = host
        .core()
        .with_owned_player_like_cpp(|p| {
            let speeds = p.unit().base_attack_speed();
            (speeds[0], speeds[1])
        })
        .unwrap_or((2000, 2000));
    for &(hit_info, damage) in swings {
        let is_offhand = (hit_info & HITINFO_OFFHAND_LIKE_CPP) != 0;
        let hand_flag = if is_offhand {
            PROC_FLAG_OFF_HAND_WEAPON_SWING_LIKE_CPP
        } else {
            PROC_FLAG_MAIN_HAND_WEAPON_SWING_LIKE_CPP
        };
        let swing_weapon_speed_ms = if is_offhand {
            oh_weapon_speed_ms
        } else {
            mh_weapon_speed_ms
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
            weapon_speed_ms: Some(swing_weapon_speed_ms),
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
    fn deep_freeze_immunity_state_71761_rejects_fireball_and_matches_deep_freeze_immune() {
        let catalogs = wow_world_core::session::SessionCatalogs::default();
        let proc_entry =
            resolve_spell_proc_entry_like_cpp(&catalogs, 71_761, 0).expect("71761 proc entry");
        // Fireball (133): Mage family 3, mask [1, 0, 8, 0], normal hit -> must NOT proc 71761.
        let fireball_event = SpellProcEventInfoLikeCpp {
            type_mask: [PROC_FLAG_DEAL_HARMFUL_SPELL_LIKE_CPP, 0],
            actor_is_player: true,
            action_target_exists: true,
            action_target_is_honor_or_xp: true,
            proc_spell_has_positive_power_cost: Some(true),
            school_mask: 0x04,
            spell_info: Some(SpellProcEventSpellInfoLikeCpp {
                spell_family_name: 3,
                spell_family_mask: [1, 0, 8, 0],
            }),
            spell_type_mask: wow_data::spell::PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
            spell_phase_mask: wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP,
            hit_mask: wow_data::spell::PROC_HIT_NORMAL_LIKE_CPP,
        };
        assert!(!can_spell_trigger_proc_on_event_like_cpp(
            &proc_entry,
            &fireball_event
        ));
        // Deep Freeze (44572): Mage family 3, mask [0, 0x0010_0000, 0, 0], immune hit -> procs!
        let deep_freeze_immune = SpellProcEventInfoLikeCpp {
            spell_info: Some(SpellProcEventSpellInfoLikeCpp {
                spell_family_name: 3,
                spell_family_mask: [0, 0x0010_0000, 0, 0],
            }),
            spell_type_mask: wow_data::spell::PROC_SPELL_TYPE_NO_DMG_HEAL_LIKE_CPP,
            hit_mask: PROC_HIT_IMMUNE_LIKE_CPP,
            ..fireball_event
        };
        assert!(can_spell_trigger_proc_on_event_like_cpp(
            &proc_entry,
            &deep_freeze_immune
        ));
    }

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
