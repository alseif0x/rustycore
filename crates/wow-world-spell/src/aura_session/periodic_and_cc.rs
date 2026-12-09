// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Issue #32 `[M3.3] Complete aura lifecycle, periodic effects and gameplay modifiers`:
//! - Periodic aura tick engine (`AuraEffect::Update` / `PeriodicTick`,
//!   `SpellAuraEffects.cpp:1080-1215`) producing `SMSG_SPELL_PERIODIC_AURA_LOG`
//!   for DoTs, DoT%, HoTs, periodic energize, periodic leech, and periodic
//!   trigger spells on both players and creatures — driven by the existing
//!   session/map tick `diff_ms` with zero parallel timers.
//! - Unit crowd-control state handlers (`HandleModStun`, `HandleModRoot`,
//!   `HandleModFear`, `HandleModConfuse`, `HandleModSilence`, `HandleModPacify`,
//!   `HandleModPacifySilence`) keeping canonical `UnitFlags` + `MovementFlag::ROOT`
//!   synchronized on apply, expire, cancel, dispel, and death.
//! - `SPELL_EFFECT_DISPEL` (`Spell::EffectDispel`, `SpellEffects.cpp:2071-2175`)
//!   with `DispelType` / `DISPEL_ALL_MASK` filtering and `SMSG_SPELL_DISPELL_LOG`.

use num_traits::FromPrimitive;
use wow_constants::{DeathState, PowerType, UnitFlags, movement::MovementFlag};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes, aura_types, dispel_types};
use wow_entities::{SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP};
use wow_packet::ServerPacket;
use wow_packet::packets::spell::{
    SpellCastVisual, SpellDispellData, SpellDispellLogPkt, SpellPeriodicAuraLogEffect,
    SpellPeriodicAuraLogPkt, SpellTargetData,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellExecutionHostLikeCpp;
use crate::execution_session::publish_player_cast_frame_like_cpp;

const CC_UNIT_FLAGS_MASK: UnitFlags = UnitFlags::STUNNED
    .union(UnitFlags::CONFUSED)
    .union(UnitFlags::FLEEING)
    .union(UnitFlags::SILENCED)
    .union(UnitFlags::PACIFIED);

fn is_periodic_aura_type(aura_type: i32) -> bool {
    matches!(
        aura_type,
        aura_types::SPELL_AURA_PERIODIC_DAMAGE
            | aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT
            | aura_types::SPELL_AURA_PERIODIC_HEAL
            | aura_types::SPELL_AURA_OBS_MOD_HEALTH
            | aura_types::SPELL_AURA_PERIODIC_ENERGIZE
            | aura_types::SPELL_AURA_OBS_MOD_POWER
            | aura_types::SPELL_AURA_PERIODIC_LEECH
            | aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL
            | aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE
    )
}

fn cc_flags_from_aura_type(aura_type: i32) -> (UnitFlags, bool) {
    match aura_type {
        aura_types::SPELL_AURA_MOD_STUN => (UnitFlags::STUNNED, false),
        aura_types::SPELL_AURA_MOD_CONFUSE => (UnitFlags::CONFUSED, false),
        aura_types::SPELL_AURA_MOD_FEAR => (UnitFlags::FLEEING, false),
        aura_types::SPELL_AURA_MOD_SILENCE => (UnitFlags::SILENCED, false),
        aura_types::SPELL_AURA_MOD_PACIFY => (UnitFlags::PACIFIED, false),
        aura_types::SPELL_AURA_MOD_PACIFY_SILENCE => {
            (UnitFlags::PACIFIED | UnitFlags::SILENCED, false)
        }
        aura_types::SPELL_AURA_MOD_ROOT => (UnitFlags::empty(), true),
        _ => (UnitFlags::empty(), false),
    }
}

fn resolve_spell_effects_slice<'a>(
    store: &'a wow_data::SpellStore,
    spell_id: i32,
    difficulty_id: u8,
    difficulties: Option<&wow_data::DifficultyStore>,
) -> Option<&'a [wow_data::SpellEffectInfo]> {
    store
        .effects_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
        .filter(|slice| !slice.is_empty())
        .or_else(|| store.get(spell_id).map(wow_data::SpellInfo::effects))
}

fn resolve_effect_period_ms(
    store: &wow_data::SpellStore,
    spell_id: i32,
    difficulty_id: u8,
    effect: &wow_data::SpellEffectInfo,
    difficulties: Option<&wow_data::DifficultyStore>,
) -> u32 {
    let db2_period = store.effect_aura_period_for_difficulty_like_cpp(
        spell_id,
        difficulty_id,
        effect.effect_index,
        difficulties,
    );
    if db2_period > 0 {
        return db2_period as u32;
    }
    if effect.effect_amplitude > 0.0 {
        return effect.effect_amplitude.round().max(1.0) as u32;
    }
    0
}

fn frame_metadata_with_current_revision<H: SpellExecutionHostLikeCpp>(
    host: &H,
) -> SpellCastMetadata {
    let revision = host.core().player_handle_like_cpp.and_then(|handle| {
        let manager = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
        manager
            .player_active_residence_revision_like_cpp(handle)
            .map(|(_, rev)| rev)
    });
    SpellCastMetadata {
        prepared_residence_revision: revision,
        ..Default::default()
    }
}

fn publish_periodic_aura_log_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    pkt: &SpellPeriodicAuraLogPkt,
) {
    let meta = frame_metadata_with_current_revision(host);
    publish_player_cast_frame_like_cpp(host, meta, pkt.to_bytes());
}

/// Recompute canonical player `UnitFlags` (`STUNNED`, `CONFUSED`, `FLEEING`,
/// `SILENCED`, `PACIFIED`) and `MovementFlag::ROOT` from active player auras.
/// When a new CC state blocks an in-progress cast or channel (without its
/// `SPELL_ATTR5_ALLOW_WHILE_*` override), interrupts that cast/channel cleanly.
pub fn sync_player_cc_unit_flags_like_cpp<H: SpellExecutionHostLikeCpp>(host: &mut H) {
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let (desired_cc_flags, desired_rooted) = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let Some(store) = hub.catalogs.spell_store() else {
            return;
        };
        let Some(auras) = hub.resolved_player_visible_auras_like_cpp() else {
            return;
        };
        let mut flags = UnitFlags::empty();
        let mut rooted = false;
        for aura in auras.values() {
            if let Some(effects) =
                resolve_spell_effects_slice(store, aura.spell_id, aura.difficulty_id, difficulties)
            {
                for eff in effects {
                    if aura.effect_mask & (1u32 << eff.effect_index) == 0 {
                        continue;
                    }
                    let (cc, is_root) = cc_flags_from_aura_type(eff.effect_aura);
                    flags |= cc;
                    rooted |= is_root;
                }
            }
        }
        (flags, rooted)
    };

    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        let unit = player.unit_mut();
        let current = unit.unit_flags_like_cpp();
        let updated = (current & !CC_UNIT_FLAGS_MASK) | desired_cc_flags;
        unit.set_unit_flags_like_cpp(updated);

        let mut mov = unit.movement_flags_like_cpp();
        if desired_rooted {
            mov.insert(MovementFlag::ROOT);
        } else {
            mov.remove(MovementFlag::ROOT);
        }
        unit.set_movement_flags_like_cpp(mov);
    });

    if desired_cc_flags.is_empty() {
        return;
    }

    // Interrupt active preparing cast or channel if blocked by new CC flags.
    let cast_blocked = |host: &H, spell_id: i32, diff: u8| -> bool {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let attrs = hub
            .catalogs
            .spell_store()
            .and_then(|s| s.misc_attributes_for_difficulty_like_cpp(spell_id, diff, difficulties))
            .unwrap_or([0; 15]);
        if desired_cc_flags.contains(UnitFlags::STUNNED)
            && attrs[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_STUNNED == 0
        {
            return true;
        }
        if desired_cc_flags.contains(UnitFlags::CONFUSED)
            && attrs[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_CONFUSED == 0
        {
            return true;
        }
        if desired_cc_flags.contains(UnitFlags::FLEEING)
            && attrs[5] & attributes::SPELL_ATTR5_ALLOW_WHILE_FLEEING == 0
        {
            return true;
        }
        if desired_cc_flags.contains(UnitFlags::SILENCED)
            || desired_cc_flags.contains(UnitFlags::PACIFIED)
        {
            return true;
        }
        false
    };

    let active_cast_spell = host
        .mutate_cast_execution_like_cpp(|state| {
            state.active.as_ref().map(|c| {
                (
                    c.spell_id,
                    c.metadata
                        .actual_spell_difficulty_id_like_cpp
                        .unwrap_or(difficulty_id),
                )
            })
        })
        .flatten();
    if let Some((spell_id, diff)) = active_cast_spell
        && cast_blocked(host, spell_id, diff)
        && let Some(cast) = host
            .mutate_cast_execution_like_cpp(|state| state.take_interrupted_cast(None))
            .flatten()
    {
        let (spell_state, mut hub) = host.split_spell_state_mut();
        spell_state.publish_player_cast_interruption_like_cpp(&mut hub, cast);
    }

    let active_channel_spell = host
        .mutate_cast_execution_like_cpp(|state| {
            state.active_channel.as_ref().map(|ch| {
                (
                    ch.spell_id,
                    ch.metadata
                        .actual_spell_difficulty_id_like_cpp
                        .unwrap_or(difficulty_id),
                )
            })
        })
        .flatten();
    if let Some((spell_id, diff)) = active_channel_spell
        && cast_blocked(host, spell_id, diff)
    {
        let _ = crate::finish_or_cancel_active_channel_like_cpp(host, None);
    }
}

/// Recompute canonical creature `UnitFlags` (`STUNNED`, `CONFUSED`, `FLEEING`,
/// `SILENCED`, `PACIFIED`) and `MovementFlag::ROOT` from active creature auras.
pub fn sync_creature_cc_unit_flags_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_guid: ObjectGuid,
) {
    if !creature_guid.is_creature() {
        return;
    }
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return;
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let _ = host
        .core_mut()
        .mutate_canonical_creature_by_guid_like_cpp(creature_guid, |creature| {
            let mut flags = UnitFlags::empty();
            let mut rooted = false;
            for applied in &creature.unit().subsystems().auras.applied_auras {
                let spell_id = applied.spell_id as i32;
                if let Some(effects) = resolve_spell_effects_slice(
                    &spell_store,
                    spell_id,
                    difficulty_id,
                    difficulty_store.as_deref(),
                ) {
                    for eff in effects {
                        if applied.effect_mask & (1u32 << eff.effect_index) == 0 {
                            continue;
                        }
                        let (cc, is_root) = cc_flags_from_aura_type(eff.effect_aura);
                        flags |= cc;
                        rooted |= is_root;
                    }
                }
            }
            let unit = creature.unit_mut();
            let current = unit.unit_flags_like_cpp();
            unit.set_unit_flags_like_cpp((current & !CC_UNIT_FLAGS_MASK) | flags);
            let mut mov = unit.movement_flags_like_cpp();
            if rooted {
                mov.insert(MovementFlag::ROOT);
            } else {
                mov.remove(MovementFlag::ROOT);
            }
            unit.set_movement_flags_like_cpp(mov);
        });
}

/// Clear non-death-persistent auras on player death and resync CC unit flags
/// so a dead player never remains stunned/rooted/silenced (`Unit::RemoveAllAurasOnDeath`).
pub fn clear_non_death_persistent_player_auras_on_death_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
) {
    let slots_to_remove: Vec<u8> = {
        let hub = host.hub_ref();
        let Some(auras) = hub.resolved_player_visible_auras_like_cpp() else {
            return;
        };
        let store = hub.catalogs.spell_store();
        auras
            .values()
            .filter(|aura| {
                // Keep Ghost (8326), Wisp (20584), and spells marked AllowCastWhileDead / DeathPersistent.
                if matches!(aura.spell_id, 8_326 | 20_584) {
                    return false;
                }
                let death_persistent = store.is_some_and(|s| {
                    s.has_attribute0_like_cpp(aura.spell_id, attributes::SPELL_ATTR0_PASSIVE)
                        || s.has_attribute0_like_cpp(
                            aura.spell_id,
                            attributes::SPELL_ATTR0_ALLOW_CAST_WHILE_DEAD,
                        )
                });
                !death_persistent
            })
            .map(|aura| aura.slot)
            .collect()
    };

    for slot in slots_to_remove {
        let _ = host.remove_aura(slot);
    }
    sync_player_cc_unit_flags_like_cpp(host);
}

#[derive(Debug, Clone)]
struct DuePeriodicTick {
    target_guid: ObjectGuid,
    target_is_player: bool,
    caster_guid: ObjectGuid,
    spell_id: i32,
    aura_type: i32,
    base_amount: i32,
    amplitude: f32,
    misc_value_1: i32,
    trigger_spell: i32,
    school_mask: i32,
    stack_count: u8,
    ticks: u32,
}

/// Advance periodic aura timers (`AuraEffect::Update` / `PeriodicTick`,
/// `SpellAuraEffects.cpp:1080-1215`) on the logged-in player and on tracked
/// creatures using the existing session tick `diff_ms` (zero parallel timers).
pub async fn tick_periodic_auras_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    if diff_ms == 0 {
        return;
    }
    let Some(player_guid) = host.player_guid() else {
        return;
    };
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return;
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let mut due_ticks: Vec<DuePeriodicTick> = Vec::new();

    // 1. Advance player periodic auras (lock held only to read/advance timers, dropped before effects).
    let player_snapshots: Vec<(u8, i32, u8, ObjectGuid, i32, u32, u8)> = host
        .hub_ref()
        .resolved_player_visible_auras_like_cpp()
        .map(|auras| {
            auras
                .values()
                .map(|a| {
                    (
                        a.slot,
                        a.spell_id,
                        a.difficulty_id,
                        a.caster_guid,
                        a.duration_total,
                        a.effect_mask,
                        a.stack_count.max(1),
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    if !player_snapshots.is_empty() {
        let mut player_due = Vec::new();
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            if !player.unit().is_alive() {
                return;
            }
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            for &(slot, spell_id, aura_diff, caster_guid, duration_total, effect_mask, stacks) in
                &player_snapshots
            {
                let Some(effects) = resolve_spell_effects_slice(
                    &spell_store,
                    spell_id,
                    aura_diff,
                    difficulty_store.as_deref(),
                ) else {
                    continue;
                };
                let school_mask = i32::from(
                    spell_store
                        .hit_metadata_for_difficulty_like_cpp(
                            spell_id,
                            aura_diff,
                            difficulty_store.as_deref(),
                        )
                        .map_or(1, |m| m.school_mask.max(1)),
                );
                for eff in effects {
                    if effect_mask & (1u32 << eff.effect_index) == 0
                        || !is_periodic_aura_type(eff.effect_aura)
                    {
                        continue;
                    }
                    let period_ms = resolve_effect_period_ms(
                        &spell_store,
                        spell_id,
                        aura_diff,
                        eff,
                        difficulty_store.as_deref(),
                    );
                    if period_ms == 0 {
                        continue;
                    }
                    let ticks = auras.advance_periodic_aura_tick_like_cpp(
                        slot,
                        eff.effect_index,
                        period_ms,
                        duration_total,
                        diff_ms,
                    );
                    if ticks > 0 {
                        player_due.push(DuePeriodicTick {
                            target_guid: player_guid,
                            target_is_player: true,
                            caster_guid,
                            spell_id,
                            aura_type: eff.effect_aura,
                            base_amount: eff.effect_base_points,
                            amplitude: eff.effect_amplitude,
                            misc_value_1: eff.effect_misc_value_1,
                            trigger_spell: eff.effect_trigger_spell,
                            school_mask,
                            stack_count: stacks,
                            ticks,
                        });
                    }
                }
            }
        });
        due_ticks.extend(player_due);
    }

    // 2. Advance tracked creature periodic auras (DoTs/HoTs cast on creatures).
    let creature_auras = host
        .split_world_entities_ref()
        .0
        .active_represented_creature_auras_like_cpp();
    for tracked in creature_auras {
        let Some(effects) = resolve_spell_effects_slice(
            &spell_store,
            tracked.spell_id,
            difficulty_id,
            difficulty_store.as_deref(),
        ) else {
            continue;
        };
        let school_mask = i32::from(
            spell_store
                .hit_metadata_for_difficulty_like_cpp(
                    tracked.spell_id,
                    difficulty_id,
                    difficulty_store.as_deref(),
                )
                .map_or(1, |m| m.school_mask.max(1)),
        );
        let mut creature_due = Vec::new();
        let _ = host.core_mut().mutate_canonical_creature_by_guid_like_cpp(
            tracked.target_guid,
            |creature| {
                if !creature.unit().is_alive() {
                    return;
                }
                let auras = &mut creature.unit_mut().subsystems_mut().auras;
                for eff in effects {
                    if tracked.effect_mask & (1u32 << eff.effect_index) == 0
                        || !is_periodic_aura_type(eff.effect_aura)
                    {
                        continue;
                    }
                    let period_ms = resolve_effect_period_ms(
                        &spell_store,
                        tracked.spell_id,
                        difficulty_id,
                        eff,
                        difficulty_store.as_deref(),
                    );
                    if period_ms == 0 {
                        continue;
                    }
                    let ticks = auras.advance_periodic_aura_tick_like_cpp(
                        tracked.slot,
                        eff.effect_index,
                        period_ms,
                        tracked.duration_ms.min(i32::MAX as u32) as i32,
                        diff_ms,
                    );
                    if ticks > 0 {
                        let creature_stacks = u32::try_from(tracked.spell_id)
                            .ok()
                            .and_then(|id| {
                                auras.loaded_aura_state_like_cpp(wow_entities::AuraRef::new(
                                    id,
                                    tracked.caster_guid,
                                ))
                            })
                            .map_or(1u8, |state| state.stack_amount.max(1));
                        creature_due.push(DuePeriodicTick {
                            target_guid: tracked.target_guid,
                            target_is_player: false,
                            caster_guid: tracked.caster_guid,
                            spell_id: tracked.spell_id,
                            aura_type: eff.effect_aura,
                            base_amount: eff.effect_base_points,
                            amplitude: eff.effect_amplitude,
                            misc_value_1: eff.effect_misc_value_1,
                            trigger_spell: eff.effect_trigger_spell,
                            school_mask,
                            stack_count: creature_stacks,
                            ticks,
                        });
                    }
                }
            },
        );
        due_ticks.extend(creature_due);
    }

    // 3. Execute all due periodic ticks cleanly outside any map/entity lock!
    for tick in due_ticks {
        for _ in 0..tick.ticks {
            execute_single_periodic_tick_like_cpp(
                host,
                &tick,
                item_guid_generator,
                creature_spawn_catalogs,
            )
            .await;
        }
    }
}

async fn dispatch_periodic_proc_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    harmful: bool,
    amount: u32,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    let (type_mask_actor, type_mask_action_target, spell_type_mask, damage_amount, heal_amount) =
        if harmful {
            (
                [wow_data::spell::PROC_FLAG_DEAL_HARMFUL_PERIODIC_LIKE_CPP, 0],
                [
                    wow_data::spell::PROC_FLAG_TAKE_HARMFUL_PERIODIC_LIKE_CPP
                        | wow_data::spell::PROC_FLAG_TAKE_ANY_DAMAGE_LIKE_CPP,
                    0,
                ],
                wow_data::spell::PROC_SPELL_TYPE_DAMAGE_LIKE_CPP,
                amount,
                0,
            )
        } else {
            (
                [wow_data::spell::PROC_FLAG_DEAL_HELPFUL_PERIODIC_LIKE_CPP, 0],
                [wow_data::spell::PROC_FLAG_TAKE_HELPFUL_PERIODIC_LIKE_CPP, 0],
                wow_data::spell::PROC_SPELL_TYPE_HEAL_LIKE_CPP,
                0,
                amount,
            )
        };
    let proc_event = crate::ProcEventRuntimeInfoLikeCpp {
        actor_guid: tick.caster_guid,
        action_target_guid: tick.target_guid,
        type_mask_actor,
        type_mask_action_target,
        spell_type_mask,
        spell_phase_mask: wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask: wow_data::spell::PROC_HIT_NORMAL_LIKE_CPP,
        school_mask: tick.school_mask.clamp(1, i32::from(u8::MAX)) as u8,
        triggering_spell_id: Some(tick.spell_id),
        damage_amount,
        heal_amount,
        ..Default::default()
    };
    let _ = crate::trigger_auras_proc_on_event_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
        &proc_event,
    )
    .await;
}

fn apply_periodic_damage_absorb_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    target_is_player: bool,
    school_mask: u32,
    raw_damage: u32,
) -> (u32, u32) {
    if raw_damage == 0 {
        return (0, 0);
    }
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return (raw_damage, 0);
    };
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    if target_is_player {
        let Some(auras) = host.core().canonical_player_snapshot_like_cpp(|player| {
            player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .clone()
        }) else {
            return (raw_damage, 0);
        };
        let shields = crate::aura_effects::player_absorb_shields_like_cpp(
            &auras,
            spell_store.as_ref(),
            difficulty_id,
            difficulty_store.as_deref(),
            school_mask,
        );
        let absorb =
            crate::melee_rules::represented_melee_absorb_like_cpp(&shields, raw_damage, 0.0);
        if absorb.absorbed == 0 {
            return (absorb.damage, 0);
        }
        for consumption in &absorb.consumed {
            let _ = host.core().with_owned_player_mut_like_cpp(|player| {
                crate::aura_effects::write_absorbed_shield_amount_like_cpp(
                    player,
                    consumption.slot,
                    consumption.effect_index,
                    consumption.remaining,
                );
            });
            if consumption.removed {
                let _ = host.remove_aura(consumption.slot);
            }
        }
        (absorb.damage, absorb.absorbed)
    } else {
        let Some(shields) =
            host.core()
                .with_represented_creature_like_cpp(target_guid, |creature| {
                    crate::aura_effects::creature_absorb_shields_like_cpp(
                        &creature.unit().subsystems().auras,
                        spell_store.as_ref(),
                        difficulty_id,
                        difficulty_store.as_deref(),
                        school_mask,
                    )
                })
        else {
            return (raw_damage, 0);
        };
        let absorb =
            crate::melee_rules::represented_melee_absorb_like_cpp(&shields, raw_damage, 0.0);
        if absorb.absorbed == 0 {
            return (absorb.damage, 0);
        }
        let mut removed_slots = Vec::new();
        for consumption in &absorb.consumed {
            let _ = host.core_mut().mutate_canonical_creature_by_guid_like_cpp(
                target_guid,
                |creature| {
                    crate::aura_effects::write_creature_absorbed_shield_amount_like_cpp(
                        creature,
                        consumption.slot,
                        consumption.effect_index,
                        consumption.remaining,
                        consumption.removed,
                    )
                },
            );
            if consumption.removed {
                removed_slots.push(consumption.slot);
            }
        }
        for slot in removed_slots {
            host.core()
                .send_packet(&wow_packet::packets::misc::AuraUpdate {
                    unit_guid: target_guid,
                    update_all: false,
                    auras: vec![wow_packet::packets::misc::AuraInfoLikeCpp {
                        slot,
                        aura_data: None,
                    }],
                });
        }
        (absorb.damage, absorb.absorbed)
    }
}

fn apply_periodic_heal_absorb_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    target_guid: ObjectGuid,
    target_is_player: bool,
    school_mask: u32,
    raw_heal: u32,
) -> (u32, u32) {
    if raw_heal == 0 {
        return (0, 0);
    }
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return (raw_heal, 0);
    };
    if target_is_player {
        let Some(auras) = host.core().canonical_player_snapshot_like_cpp(|player| {
            player
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .clone()
        }) else {
            return (raw_heal, 0);
        };
        let shields = crate::aura_effects::player_heal_absorb_shields_like_cpp(
            &auras,
            spell_store.as_ref(),
            school_mask,
        );
        let absorb = crate::melee_rules::represented_heal_absorb_like_cpp(&shields, raw_heal);
        if absorb.absorbed == 0 {
            return (absorb.heal, 0);
        }
        for consumption in &absorb.consumed {
            let _ = host.core().with_owned_player_mut_like_cpp(|player| {
                crate::aura_effects::write_absorbed_shield_amount_like_cpp(
                    player,
                    consumption.slot,
                    consumption.effect_index,
                    consumption.remaining,
                );
            });
            if consumption.removed {
                let _ = host.remove_aura(consumption.slot);
            }
        }
        (absorb.heal, absorb.absorbed)
    } else {
        let Some(shields) =
            host.core()
                .with_represented_creature_like_cpp(target_guid, |creature| {
                    crate::aura_effects::creature_heal_absorb_shields_like_cpp(
                        &creature.unit().subsystems().auras,
                        spell_store.as_ref(),
                        school_mask,
                    )
                })
        else {
            return (raw_heal, 0);
        };
        let absorb = crate::melee_rules::represented_heal_absorb_like_cpp(&shields, raw_heal);
        if absorb.absorbed == 0 {
            return (absorb.heal, 0);
        }
        let mut removed_slots = Vec::new();
        for consumption in &absorb.consumed {
            let _ = host.core_mut().mutate_canonical_creature_by_guid_like_cpp(
                target_guid,
                |creature| {
                    crate::aura_effects::write_creature_absorbed_shield_amount_like_cpp(
                        creature,
                        consumption.slot,
                        consumption.effect_index,
                        consumption.remaining,
                        consumption.removed,
                    )
                },
            );
            if consumption.removed {
                removed_slots.push(consumption.slot);
            }
        }
        for slot in removed_slots {
            host.core()
                .send_packet(&wow_packet::packets::misc::AuraUpdate {
                    unit_guid: target_guid,
                    update_all: false,
                    auras: vec![wow_packet::packets::misc::AuraInfoLikeCpp {
                        slot,
                        aura_data: None,
                    }],
                });
        }
        (absorb.heal, absorb.absorbed)
    }
}

async fn execute_single_periodic_tick_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    match tick.aura_type {
        aura_types::SPELL_AURA_PERIODIC_DAMAGE | aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT => {
            let is_pct = tick.aura_type == aura_types::SPELL_AURA_PERIODIC_DAMAGE_PERCENT;
            let raw_opt: Option<u64> = if tick.target_is_player {
                host.core().canonical_player_snapshot_like_cpp(|player| {
                    if !player.unit().is_alive() {
                        return 0;
                    }
                    let max_hp = player.unit().data().max_health;
                    if is_pct {
                        ((max_hp as i128)
                            * i128::from(tick.base_amount.max(0))
                            * i128::from(tick.stack_count)
                            / 100) as u64
                    } else {
                        u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
                    }
                })
            } else {
                host.core()
                    .with_represented_creature_like_cpp(tick.target_guid, |creature| {
                        if !creature.unit().is_alive() {
                            return 0;
                        }
                        let max_hp = creature.unit().data().max_health;
                        if is_pct {
                            ((max_hp as i128)
                                * i128::from(tick.base_amount.max(0))
                                * i128::from(tick.stack_count)
                                / 100) as u64
                        } else {
                            u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count)
                        }
                    })
            };
            let Some(raw) = raw_opt.filter(|v| *v > 0) else {
                return;
            };
            let raw_u32 = raw.min(u32::MAX as u64) as u32;
            let (post_absorb_u32, absorbed_u32) = apply_periodic_damage_absorb_like_cpp(
                host,
                tick.target_guid,
                tick.target_is_player,
                tick.school_mask.max(1) as u32,
                raw_u32,
            );
            let post_absorb = u64::from(post_absorb_u32);
            if tick.target_is_player {
                let outcome = host.core().mutate_canonical_player_like_cpp(|player| {
                    if !player.unit().is_alive() {
                        return None;
                    }
                    let pre_hp = player.unit().data().health;
                    let after_hp = pre_hp.saturating_sub(post_absorb);
                    let overkill = if post_absorb > pre_hp {
                        (post_absorb - pre_hp).min(i32::MAX as u64) as i32
                    } else {
                        0
                    };
                    player.unit_mut().set_health(after_hp);
                    Some((post_absorb.min(i32::MAX as u64) as i32, overkill, after_hp))
                });
                if let Some(Some((dmg, overkill, after_hp))) = outcome {
                    host.core()
                        .send_player_health_update_like_cpp(tick.target_guid, after_hp);
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount: dmg,
                            original_damage: raw.min(i32::MAX as u64) as i32,
                            over_heal_or_kill: overkill,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: absorbed_u32.min(i32::MAX as u32) as i32,
                            resisted: 0,
                            crit: false,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    dispatch_periodic_proc_like_cpp(
                        host,
                        tick,
                        true,
                        dmg.max(0) as u32,
                        item_guid_generator,
                        creature_spawn_catalogs,
                    )
                    .await;
                }
            } else {
                let outcome = host
                    .core_mut()
                    .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                        if !creature.unit().is_alive() {
                            return None;
                        }
                        let pre_hp = creature.unit().data().health;
                        let died = if post_absorb_u32 > 0 {
                            creature.take_damage_before_death_state_like_cpp(post_absorb_u32)
                        } else {
                            false
                        };
                        let after_hp = creature.unit().data().health;
                        let overkill = if post_absorb > pre_hp {
                            (post_absorb - pre_hp).min(i32::MAX as u64) as i32
                        } else {
                            0
                        };
                        if died {
                            creature.unit_mut().set_death_state(DeathState::JustDied);
                        } else if !tick.caster_guid.is_empty() && post_absorb_u32 > 0 {
                            creature
                                .unit_mut()
                                .subsystems_mut()
                                .combat
                                .add_threat(tick.caster_guid, post_absorb_u32 as f32);
                        }
                        Some((post_absorb.min(i32::MAX as u64) as i32, overkill, after_hp))
                    })
                    .flatten();
                if let Some((dmg, overkill, after_hp)) = outcome {
                    host.core()
                        .send_player_health_update_like_cpp(tick.target_guid, after_hp);
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount: dmg,
                            original_damage: raw.min(i32::MAX as u64) as i32,
                            over_heal_or_kill: overkill,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: absorbed_u32.min(i32::MAX as u32) as i32,
                            resisted: 0,
                            crit: false,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    dispatch_periodic_proc_like_cpp(
                        host,
                        tick,
                        true,
                        dmg.max(0) as u32,
                        item_guid_generator,
                        creature_spawn_catalogs,
                    )
                    .await;
                }
            }
        }
        aura_types::SPELL_AURA_PERIODIC_HEAL | aura_types::SPELL_AURA_OBS_MOD_HEALTH => {
            let raw_heal = u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count);
            if raw_heal == 0 {
                return;
            }
            let (post_absorb_u32, absorbed_u32) = apply_periodic_heal_absorb_like_cpp(
                host,
                tick.target_guid,
                tick.target_is_player,
                tick.school_mask.max(1) as u32,
                raw_heal.min(u32::MAX as u64) as u32,
            );
            let heal = u64::from(post_absorb_u32);
            if tick.target_is_player {
                let outcome = host.core().mutate_canonical_player_like_cpp(|player| {
                    if !player.unit().is_alive() {
                        return None;
                    }
                    let pre_hp = player.unit().data().health;
                    let max_hp = player.unit().data().max_health;
                    let after_hp = pre_hp.saturating_add(heal).min(max_hp);
                    let effective = after_hp.saturating_sub(pre_hp);
                    let overheal = heal.saturating_sub(effective);
                    player.unit_mut().set_health(after_hp);
                    Some((
                        heal.min(i32::MAX as u64) as i32,
                        overheal.min(i32::MAX as u64) as i32,
                        after_hp,
                    ))
                });
                if let Some(Some((amount, overheal, after_hp))) = outcome {
                    host.core()
                        .send_player_health_update_like_cpp(tick.target_guid, after_hp);
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount,
                            original_damage: raw_heal.min(i32::MAX as u64) as i32,
                            over_heal_or_kill: overheal,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: absorbed_u32.min(i32::MAX as u32) as i32,
                            resisted: 0,
                            crit: false,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    dispatch_periodic_proc_like_cpp(
                        host,
                        tick,
                        false,
                        amount.max(0) as u32,
                        item_guid_generator,
                        creature_spawn_catalogs,
                    )
                    .await;
                }
            } else {
                let outcome = host
                    .core_mut()
                    .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                        if !creature.unit().is_alive() {
                            return None;
                        }
                        let pre_hp = creature.unit().data().health;
                        let max_hp = creature.unit().data().max_health;
                        let after_hp = pre_hp.saturating_add(heal).min(max_hp);
                        let effective = after_hp.saturating_sub(pre_hp);
                        let overheal = heal.saturating_sub(effective);
                        creature.unit_mut().set_health(after_hp);
                        Some((
                            heal.min(i32::MAX as u64) as i32,
                            overheal.min(i32::MAX as u64) as i32,
                            after_hp,
                        ))
                    })
                    .flatten();
                if let Some((amount, overheal, after_hp)) = outcome {
                    host.core()
                        .send_player_health_update_like_cpp(tick.target_guid, after_hp);
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount,
                            original_damage: raw_heal.min(i32::MAX as u64) as i32,
                            over_heal_or_kill: overheal,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: absorbed_u32.min(i32::MAX as u32) as i32,
                            resisted: 0,
                            crit: false,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                    dispatch_periodic_proc_like_cpp(
                        host,
                        tick,
                        false,
                        amount.max(0) as u32,
                        item_guid_generator,
                        creature_spawn_catalogs,
                    )
                    .await;
                }
            }
        }
        aura_types::SPELL_AURA_PERIODIC_ENERGIZE | aura_types::SPELL_AURA_OBS_MOD_POWER => {
            let gain = tick
                .base_amount
                .max(0)
                .saturating_mul(i32::from(tick.stack_count));
            if gain == 0 || !tick.target_is_player {
                return;
            }
            let power_type = PowerType::from_i8(tick.misc_value_1 as i8).unwrap_or(PowerType::Mana);
            let applied = host
                .core()
                .mutate_canonical_player_like_cpp(|player| {
                    if !player.unit().is_alive() {
                        return false;
                    }
                    let slot = power_type as usize;
                    if slot >= player.unit().data().power.len() {
                        return false;
                    }
                    let current = player.unit().data().power[slot];
                    let max_val = player.unit().data().max_power[slot];
                    let next = current.saturating_add(gain).min(max_val);
                    player.unit_mut().set_power(power_type, next);
                    true
                })
                .unwrap_or(false);
            if applied {
                let pkt = SpellPeriodicAuraLogPkt {
                    target_guid: tick.target_guid,
                    caster_guid: tick.caster_guid,
                    spell_id: tick.spell_id,
                    effects: vec![SpellPeriodicAuraLogEffect {
                        effect: tick.aura_type,
                        amount: gain,
                        original_damage: gain,
                        over_heal_or_kill: 0,
                        school_mask_or_power: tick.misc_value_1,
                        absorbed_or_amplitude: 0,
                        resisted: 0,
                        crit: false,
                    }],
                };
                publish_periodic_aura_log_like_cpp(host, &pkt);
            }
        }
        aura_types::SPELL_AURA_PERIODIC_LEECH => {
            let dmg = u64::from(tick.base_amount.max(0) as u32) * u64::from(tick.stack_count);
            if dmg == 0 {
                return;
            }
            let multiplier = if tick.amplitude > 0.0 {
                tick.amplitude
            } else {
                1.0
            };
            let leech_heal = ((dmg as f32) * multiplier).round().max(0.0) as u64;
            if !tick.target_is_player {
                let outcome = host
                    .core_mut()
                    .mutate_canonical_creature_by_guid_like_cpp(tick.target_guid, |creature| {
                        if !creature.unit().is_alive() {
                            return None;
                        }
                        let pre_hp = creature.unit().data().health;
                        let dmg_u32 = dmg.min(u32::MAX as u64) as u32;
                        let died = creature.take_damage_before_death_state_like_cpp(dmg_u32);
                        let after_hp = creature.unit().data().health;
                        let overkill = if dmg > pre_hp {
                            (dmg - pre_hp).min(i32::MAX as u64) as i32
                        } else {
                            0
                        };
                        if died {
                            creature.unit_mut().set_death_state(DeathState::JustDied);
                        }
                        Some((dmg.min(i32::MAX as u64) as i32, overkill, after_hp))
                    })
                    .flatten();
                if let Some((amount, overkill, target_after_hp)) = outcome {
                    host.core()
                        .send_player_health_update_like_cpp(tick.target_guid, target_after_hp);
                    if leech_heal > 0 && Some(tick.caster_guid) == host.player_guid() {
                        if let Some(caster_after_hp) = host
                            .core()
                            .mutate_canonical_player_like_cpp(|player| {
                                if !player.unit().is_alive() {
                                    return None;
                                }
                                let next = player
                                    .unit()
                                    .data()
                                    .health
                                    .saturating_add(leech_heal)
                                    .min(player.unit().data().max_health);
                                player.unit_mut().set_health(next);
                                Some(next)
                            })
                            .flatten()
                        {
                            host.core().send_player_health_update_like_cpp(
                                tick.caster_guid,
                                caster_after_hp,
                            );
                        }
                    }
                    let pkt = SpellPeriodicAuraLogPkt {
                        target_guid: tick.target_guid,
                        caster_guid: tick.caster_guid,
                        spell_id: tick.spell_id,
                        effects: vec![SpellPeriodicAuraLogEffect {
                            effect: tick.aura_type,
                            amount,
                            original_damage: amount,
                            over_heal_or_kill: overkill,
                            school_mask_or_power: tick.school_mask,
                            absorbed_or_amplitude: 0,
                            resisted: 0,
                            crit: false,
                        }],
                    };
                    publish_periodic_aura_log_like_cpp(host, &pkt);
                }
            }
        }
        aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL
        | aura_types::SPELL_AURA_PERIODIC_TRIGGER_SPELL_WITH_VALUE => {
            if tick.trigger_spell <= 0 {
                return;
            }
            let meta = SpellCastMetadata {
                trigger_cast_flags_like_cpp: TRIGGERED_FULL_MASK_LIKE_CPP,
                caster_guid_override: (!tick.caster_guid.is_empty()).then_some(tick.caster_guid),
                ..Default::default()
            };
            let _ = crate::execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
                host,
                item_guid_generator,
                creature_spawn_catalogs,
                tick.trigger_spell,
                tick.target_guid,
                ObjectGuid::EMPTY,
                SpellCastVisual::default(),
                SpellTargetData::default(),
                meta,
            )
            .await;
        }
        _ => {}
    }
}

/// C++ `Spell::EffectDispel` (`SpellEffects.cpp:2071-2175`):
/// removes up to `max_count` matching dispellable auras on player or creature,
/// emits `AuraUpdate` removal + `SMSG_SPELL_DISPELL_LOG`, and resyncs CC flags.
pub fn apply_dispel_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    dispel_spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    dispel_type: u32,
    max_count: i32,
    difficulty_id: u8,
) -> usize {
    let dispel_mask = dispel_types::dispel_mask_for_type_like_cpp(dispel_type);
    if dispel_mask == 0 {
        return 0;
    }
    let count_limit = usize::try_from(max_count.max(1)).unwrap_or(1);
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return 0;
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let mut dispelled_entries: Vec<SpellDispellData> = Vec::new();

    if Some(target_guid) == host.player_guid() {
        let candidates: Vec<(u8, i32, bool)> = host
            .hub_ref()
            .resolved_player_visible_auras_like_cpp()
            .map(|auras| {
                let mut rows: Vec<(u8, i32, bool)> = auras
                    .values()
                    .filter_map(|aura| {
                        if spell_store.is_passive_like_cpp(aura.spell_id) {
                            return None;
                        }
                        let aura_dispel = spell_store.dispel_type_for_difficulty_like_cpp(
                            aura.spell_id,
                            aura.difficulty_id,
                            difficulty_store.as_deref(),
                        );
                        if aura_dispel == 0 || (dispel_mask & (1u32 << aura_dispel)) == 0 {
                            return None;
                        }
                        let harmful = spell_store.get(aura.spell_id).is_some_and(|info| {
                            !wow_data::represented_spell_is_positive_like_cpp(info)
                        });
                        Some((aura.slot, aura.spell_id, harmful))
                    })
                    .collect();
                rows.sort_by_key(|(slot, _, _)| *slot);
                rows
            })
            .unwrap_or_default();

        for (slot, aura_spell_id, harmful) in candidates.into_iter().take(count_limit) {
            if host.remove_aura(slot).is_ok() {
                dispelled_entries.push(SpellDispellData {
                    spell_id: aura_spell_id,
                    harmful,
                    rolled: None,
                    needed: None,
                });
            }
        }
        if !dispelled_entries.is_empty() {
            sync_player_cc_unit_flags_like_cpp(host);
        }
    } else if target_guid.is_creature() {
        let tracked_for_target: Vec<wow_world_entities::RepresentedCreatureAuraLikeCpp> = host
            .split_world_entities_ref()
            .0
            .active_represented_creature_auras_like_cpp()
            .into_iter()
            .filter(|a| a.target_guid == target_guid)
            .collect();

        let mut removed_slots: Vec<u8> = Vec::new();
        for tracked in tracked_for_target {
            if dispelled_entries.len() >= count_limit {
                break;
            }
            if spell_store.is_passive_like_cpp(tracked.spell_id) {
                continue;
            }
            let aura_dispel = spell_store.dispel_type_for_difficulty_like_cpp(
                tracked.spell_id,
                difficulty_id,
                difficulty_store.as_deref(),
            );
            if aura_dispel == 0 || (dispel_mask & (1u32 << aura_dispel)) == 0 {
                continue;
            }
            let removed = host
                .core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                    let auras = &mut creature.unit_mut().subsystems_mut().auras;
                    let spell_u32 = u32::try_from(tracked.spell_id).unwrap_or(0);
                    let mut did_remove = false;
                    for effect_index in 0..u32::BITS {
                        let bit = 1u32 << effect_index;
                        if tracked.effect_mask & bit == 0 {
                            continue;
                        }
                        let applied = wow_entities::AppliedAuraRef::new(
                            spell_u32,
                            tracked.caster_guid,
                            tracked.slot,
                            bit,
                        );
                        did_remove |= auras.unapply_aura(applied, 0);
                    }
                    let _ = auras.clear_visible(tracked.slot);
                    did_remove
                })
                .unwrap_or(false);
            if removed {
                host.split_world_entities_mut()
                    .0
                    .remove_represented_creature_aura_slot_like_cpp(target_guid, tracked.slot);
                removed_slots.push(tracked.slot);
                let harmful = spell_store
                    .get(tracked.spell_id)
                    .is_some_and(|info| !wow_data::represented_spell_is_positive_like_cpp(info));
                dispelled_entries.push(SpellDispellData {
                    spell_id: tracked.spell_id,
                    harmful,
                    rolled: None,
                    needed: None,
                });
            }
        }
        for slot in removed_slots {
            let aura_pkt = wow_packet::packets::misc::AuraUpdate {
                unit_guid: target_guid,
                update_all: false,
                auras: vec![wow_packet::packets::misc::AuraInfoLikeCpp {
                    slot,
                    aura_data: None,
                }],
            };
            host.send_packet(&aura_pkt);
            host.broadcast_creature_packet_to_visible_set_like_cpp(
                target_guid,
                aura_pkt.to_bytes(),
            );
        }
        if !dispelled_entries.is_empty() {
            sync_creature_cc_unit_flags_like_cpp(host, target_guid);
        }
    }

    if dispelled_entries.is_empty() {
        return 0;
    }

    let count = dispelled_entries.len();
    let pkt = SpellDispellLogPkt {
        is_steal: false,
        is_break: false,
        target_guid,
        caster_guid,
        dispelled_by_spell_id: dispel_spell_id,
        data: dispelled_entries,
    };
    let meta = frame_metadata_with_current_revision(host);
    publish_player_cast_frame_like_cpp(host, meta, pkt.to_bytes());
    count
}
