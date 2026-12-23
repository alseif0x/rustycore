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
use wow_constants::{DeathState, PowerType, UnitFlags, UnitState, movement::MovementFlag};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes, aura_types, dispel_types};
use wow_entities::{CurrentSpellSlot, SpellCastMetadata, TRIGGERED_FULL_MASK_LIKE_CPP};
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

pub(super) fn cc_flags_from_aura_type(aura_type: i32) -> (UnitFlags, bool) {
    match aura_type {
        aura_types::SPELL_AURA_MOD_STUN | aura_types::SPELL_AURA_MOD_STUN_DISABLE_GRAVITY => {
            (UnitFlags::STUNNED, false)
        }
        aura_types::SPELL_AURA_MOD_CONFUSE => (UnitFlags::CONFUSED, false),
        aura_types::SPELL_AURA_MOD_FEAR => (UnitFlags::FLEEING, false),
        aura_types::SPELL_AURA_MOD_SILENCE => (UnitFlags::SILENCED, false),
        aura_types::SPELL_AURA_MOD_PACIFY => (UnitFlags::PACIFIED, false),
        aura_types::SPELL_AURA_MOD_PACIFY_SILENCE => {
            (UnitFlags::PACIFIED | UnitFlags::SILENCED, false)
        }
        aura_types::SPELL_AURA_MOD_ROOT
        | aura_types::SPELL_AURA_MOD_ROOT_2
        | aura_types::SPELL_AURA_MOD_ROOT_DISABLE_GRAVITY => (UnitFlags::empty(), true),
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
    let player_immune_mechanics: u64 = host
        .core()
        .canonical_player_snapshot_like_cpp(|player| {
            let auras = &player.unit().subsystems().auras;
            let mut mask = 0u64;
            for mech in 1..64u32 {
                if auras.is_immuned_to_mechanic_like_cpp(mech) {
                    mask |= 1u64 << mech;
                }
            }
            mask
        })
        .unwrap_or(0);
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
                    if let Ok(mech) = u32::try_from(eff.effect_mechanic)
                        && mech > 0
                        && mech < 64
                        && (player_immune_mechanics & (1u64 << mech)) != 0
                    {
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
        super::damage_break::sync_unit_cc_states_from_flags_like_cpp(
            unit,
            desired_cc_flags,
            desired_rooted,
        );
    });

    super::wotlk_aura_sync::sync_player_wotlk_aura_effects_like_cpp(host);

    let has_no_actions = host
        .core()
        .with_owned_player_like_cpp(|player| {
            player
                .unit()
                .unit_flags2_like_cpp()
                .contains(wow_constants::UnitFlags2::NO_ACTIONS)
        })
        .unwrap_or(false);
    if desired_cc_flags.is_empty() && !has_no_actions {
        return;
    }

    // Interrupt active preparing cast or channel if blocked by new CC flags or
    // `UNIT_FLAG2_NO_ACTIONS` (`SpellAuraEffects.cpp:2440-2450`).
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
        // C++ `AuraEffect::HandleAuraModSilence` (`SpellAuraEffects.cpp:2358-2385`) interrupts
        // ONLY spells with `SPELL_PREVENTION_TYPE_SILENCE`; `HandleAuraModPacify` (`:2387-2403`)
        // does NOT interrupt active casts; `HandleAuraModNoActions` (`:2440-2450`) interrupts
        // spells with `SPELL_PREVENTION_TYPE_NO_ACTIONS`.
        if desired_cc_flags.contains(UnitFlags::SILENCED) || has_no_actions {
            let prevention = hub
                .catalogs
                .spell_store()
                .and_then(|s| {
                    u32::try_from(spell_id)
                        .ok()
                        .and_then(|id| s.prevention_type_at_difficulty_like_cpp(id, diff, difficulties).ok())
                })
                .unwrap_or(0);
            if desired_cc_flags.contains(UnitFlags::SILENCED)
                && prevention & wow_data::spell::cast_prerequisites::SPELL_PREVENTION_TYPE_SILENCE
                    != 0
            {
                return true;
            }
            if has_no_actions
                && prevention
                    & wow_data::spell::cast_prerequisites::SPELL_PREVENTION_TYPE_NO_ACTIONS
                    != 0
            {
                return true;
            }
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
                        if let Ok(mech) = u32::try_from(eff.effect_mechanic)
                            && mech > 0
                            && creature
                                .unit()
                                .subsystems()
                                .auras
                                .is_immuned_to_mechanic_like_cpp(mech)
                        {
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
            super::damage_break::sync_unit_cc_states_from_flags_like_cpp(unit, flags, rooted);
            if flags.intersects(
                UnitFlags::STUNNED | UnitFlags::CONFUSED | UnitFlags::FLEEING | UnitFlags::SILENCED,
            ) {
                unit.subsystems_mut()
                    .spells
                    .clear_current_spell(CurrentSpellSlot::Generic);
                unit.clear_unit_state(UnitState::CASTING.bits());
            }
        });
    super::wotlk_aura_sync::sync_creature_wotlk_aura_effects_like_cpp(host, creature_guid);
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

    // 4. Drain queued `495` expire triggers, `468`/`328`/`396` initial triggers, and
    // recorded `SetHealth`/`SetPower` threshold crossings strictly outside any lock.
    let _ = super::drain_and_execute_aura_trigger_spells_like_cpp(
        host,
        item_guid_generator,
        creature_spawn_catalogs,
    )
    .await;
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
    healer_guid: ObjectGuid,
    spell_id: i32,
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
    let original_heal = i32::try_from(raw_heal).unwrap_or(i32::MAX);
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
            let shield = host
                .core()
                .canonical_player_snapshot_like_cpp(|player| {
                    player
                        .unit()
                        .subsystems()
                        .auras
                        .runtime_application_like_cpp(consumption.slot)
                        .map(|aura| (aura.caster_guid, aura.spell_id))
                })
                .flatten();
            if let Some((absorb_caster, absorb_spell_id)) = shield
                && consumption.consumed > 0
            {
                host.send_packet(&wow_packet::packets::combat::SpellHealAbsorbLog {
                    target: target_guid,
                    absorb_caster,
                    healer: healer_guid,
                    absorb_spell_id,
                    absorbed_spell_id: spell_id,
                    absorbed: consumption.consumed,
                    original_heal,
                });
            }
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
            let shield = host
                .core_mut()
                .mutate_canonical_creature_by_guid_like_cpp(target_guid, |creature| {
                    crate::aura_effects::write_creature_absorbed_shield_amount_like_cpp(
                        creature,
                        consumption.slot,
                        consumption.effect_index,
                        consumption.remaining,
                        consumption.removed,
                    )
                })
                .flatten();
            if let Some((absorb_caster, absorb_spell_id)) = shield
                && consumption.consumed > 0
            {
                host.send_packet(&wow_packet::packets::combat::SpellHealAbsorbLog {
                    target: target_guid,
                    absorb_caster,
                    healer: healer_guid,
                    absorb_spell_id,
                    absorbed_spell_id: spell_id,
                    absorbed: consumption.consumed,
                    original_heal,
                });
            }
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

#[path = "periodic_tick_and_dispel.rs"]
mod tick_and_dispel;
pub use tick_and_dispel::apply_dispel_effect_like_cpp;
use tick_and_dispel::execute_single_periodic_tick_like_cpp;
