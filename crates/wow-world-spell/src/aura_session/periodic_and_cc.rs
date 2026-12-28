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

use wow_constants::{DeathState, UnitFlags, UnitState, movement::MovementFlag};
use wow_core::ObjectGuid;
use wow_data::spell::{attributes, aura_types};
use wow_entities::{CurrentSpellSlot, SpellCastMetadata};
use wow_packet::ServerPacket;
use wow_packet::packets::spell::{SpellPeriodicAuraLogEffect, SpellPeriodicAuraLogPkt};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use crate::SpellExecutionHostLikeCpp;
use crate::execution_session::publish_player_cast_frame_like_cpp;

use super::periodic_math::{
    PeriodicCreatureKillLikeCpp, calculate_effective_period_ms_like_cpp,
    is_periodic_aura_type_like_cpp,
};

const CC_UNIT_FLAGS_MASK: UnitFlags = UnitFlags::STUNNED
    .union(UnitFlags::CONFUSED)
    .union(UnitFlags::FLEEING)
    .union(UnitFlags::SILENCED)
    .union(UnitFlags::PACIFIED);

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

pub(super) fn frame_metadata_with_current_revision<H: SpellExecutionHostLikeCpp>(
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

pub(super) fn publish_periodic_aura_log_like_cpp<H: SpellExecutionHostLikeCpp>(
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
                    u32::try_from(spell_id).ok().and_then(|id| {
                        s.prevention_type_at_difficulty_like_cpp(id, diff, difficulties)
                            .ok()
                    })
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
    if !creature_guid.is_creature_or_vehicle() {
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
pub(super) struct DuePeriodicTick {
    pub(super) target_guid: ObjectGuid,
    pub(super) target_is_player: bool,
    pub(super) caster_guid: ObjectGuid,
    pub(super) spell_id: i32,
    pub(super) effect_index: u32,
    pub(super) effect_type: u32,
    pub(super) aura_type: i32,
    pub(super) base_amount: i32,
    pub(super) bonus_coefficient: f32,
    pub(super) bonus_coefficient_from_ap: f32,
    pub(super) amplitude: f32,
    pub(super) misc_value_1: i32,
    pub(super) trigger_spell: i32,
    pub(super) school_mask: i32,
    pub(super) stack_count: u8,
    pub(super) is_permanent: bool,
    pub(super) ticks: u32,
}

/// Advance periodic aura timers (`AuraEffect::Update` / `PeriodicTick`,
/// `SpellAuraEffects.cpp:1080-1215`) on the logged-in player and on tracked
/// creatures using the existing session tick `diff_ms` (zero parallel timers).
///
/// For production callers with loot/XP/reputation access, prefer
/// `wow_world_application::tick_periodic_auras_and_finalize_kills_like_cpp`
/// which runs the full `finalize_creature_spell_kill_like_cpp` cascade on any
/// lethal periodic creature kills.
pub async fn tick_periodic_auras_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    let kills = tick_periodic_auras_collecting_kills_like_cpp(
        host,
        diff_ms,
        item_guid_generator,
        creature_spawn_catalogs,
    )
    .await;
    let player_guid = host.player_guid();
    for kill in kills {
        if let Some(bytes) = kill.move_stop {
            let _ = host.core().send_tx().send(bytes);
        }
        if Some(kill.caster_guid) == player_guid {
            host.on_creature_killed_with_generator_like_cpp(
                item_guid_generator,
                kill.creature_entry,
                kill.creature_guid,
            )
            .await;
        }
    }
}

/// Same as [`tick_periodic_auras_like_cpp`], returning any lethal periodic
/// creature kills so the application layer can run full XP, loot, reputation,
/// quest credit, achievement criteria, and `DeathState::Corpse` finalization.
pub async fn tick_periodic_auras_collecting_kills_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    diff_ms: u32,
    item_guid_generator: &wow_core::ObjectGuidGenerator,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) -> Vec<PeriodicCreatureKillLikeCpp> {
    if diff_ms == 0 {
        return Vec::new();
    }
    let Some(player_guid) = host.player_guid() else {
        return Vec::new();
    };
    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();
    let Some(spell_store) = host.hub_ref().catalogs.spell_store().cloned() else {
        return Vec::new();
    };
    let difficulty_store = host.hub_ref().catalogs.difficulty_store().cloned();

    let mut due_ticks: Vec<DuePeriodicTick> = Vec::new();

    // 1. Pre-resolve effective hasted periods OUTSIDE any entity mutation lock, then advance player timers.
    let player_plans: Vec<(
        u8,
        i32,
        ObjectGuid,
        i32,
        u8,
        i32,
        bool,
        Vec<(wow_data::SpellEffectInfo, u32, f32)>,
    )> = host
        .hub_ref()
        .resolved_player_visible_auras_like_cpp()
        .map(|auras| auras.values().cloned().collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|a| {
            let effects = resolve_spell_effects_slice(
                &spell_store,
                a.spell_id,
                a.difficulty_id,
                difficulty_store.as_deref(),
            )?;
            let attrs = spell_store
                .misc_attributes_for_difficulty_like_cpp(
                    a.spell_id,
                    a.difficulty_id,
                    difficulty_store.as_deref(),
                )
                .unwrap_or([0; 15]);
            let extra_initial = (attrs[5] & attributes::SPELL_ATTR5_EXTRA_INITIAL_PERIOD) != 0;
            let school_mask = i32::from(
                spell_store
                    .hit_metadata_for_difficulty_like_cpp(
                        a.spell_id,
                        a.difficulty_id,
                        difficulty_store.as_deref(),
                    )
                    .map_or(1, |m| m.school_mask.max(1)),
            );
            let mut periodic_effects = Vec::new();
            for eff in effects {
                if a.effect_mask & (1u32 << eff.effect_index) == 0
                    || !is_periodic_aura_type_like_cpp(eff.effect_aura)
                {
                    continue;
                }
                let base_period = resolve_effect_period_ms(
                    &spell_store,
                    a.spell_id,
                    a.difficulty_id,
                    eff,
                    difficulty_store.as_deref(),
                );
                let period_ms = calculate_effective_period_ms_like_cpp(
                    host,
                    a.spell_id,
                    a.caster_guid,
                    base_period,
                    &attrs,
                );
                let (is_periodic, period_ms) =
                    crate::spell_scripts::run_session_aura_calc_periodic_hook_like_cpp(
                        host.core(),
                        host.hub_ref()
                            .catalogs
                            .spell_catalogs
                            .spell_script_names_store_like_cpp()
                            .map(AsRef::as_ref),
                        a.spell_id,
                        eff.effect_index.min(u32::from(u8::MAX)) as u8,
                        a.caster_guid,
                        player_guid,
                        period_ms > 0,
                        period_ms,
                    );
                if is_periodic && period_ms > 0 {
                    let bonus_coeff = spell_store.effect_bonus_coefficient_like_cpp(
                        a.spell_id,
                        a.difficulty_id,
                        eff.effect_index,
                    );
                    periodic_effects.push((eff.clone(), period_ms, bonus_coeff));
                }
            }
            (!periodic_effects.is_empty()).then_some((
                a.slot,
                a.spell_id,
                a.caster_guid,
                a.duration_total,
                a.stack_count.max(1),
                school_mask,
                extra_initial,
                periodic_effects,
            ))
        })
        .collect();

    if !player_plans.is_empty() {
        let mut player_due = Vec::new();
        let _ = host.core().mutate_canonical_player_like_cpp(|player| {
            if !player.unit().is_alive() {
                return;
            }
            let auras = &mut player.unit_mut().subsystems_mut().auras;
            for (
                slot,
                spell_id,
                caster_guid,
                duration_total,
                stacks,
                school_mask,
                extra_initial,
                effects,
            ) in &player_plans
            {
                for (eff, period_ms, bonus_coeff) in effects {
                    let (ticks, _) = auras.advance_periodic_aura_tick_with_options_like_cpp(
                        *slot,
                        eff.effect_index,
                        *period_ms,
                        *duration_total,
                        *extra_initial,
                        diff_ms,
                    );
                    if ticks > 0 {
                        let base_amount = auras
                            .runtime_applications_like_cpp()
                            .get(slot)
                            .and_then(|app| {
                                app.represented_effect_amounts
                                    .iter()
                                    .find(|e| u32::from(e.effect_index) == eff.effect_index)
                                    .map(|e| e.amount)
                            })
                            .unwrap_or(eff.effect_base_points);
                        player_due.push(DuePeriodicTick {
                            target_guid: player_guid,
                            target_is_player: true,
                            caster_guid: *caster_guid,
                            spell_id: *spell_id,
                            effect_index: eff.effect_index,
                            effect_type: eff.effect,
                            aura_type: eff.effect_aura,
                            base_amount,
                            bonus_coefficient: *bonus_coeff,
                            bonus_coefficient_from_ap: eff.effect_bonus_coefficient_from_ap,
                            amplitude: eff.effect_amplitude,
                            misc_value_1: eff.effect_misc_value_1,
                            trigger_spell: eff.effect_trigger_spell,
                            school_mask: *school_mask,
                            stack_count: *stacks,
                            is_permanent: *duration_total <= 0,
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
        let attrs = spell_store
            .misc_attributes_for_difficulty_like_cpp(
                tracked.spell_id,
                difficulty_id,
                difficulty_store.as_deref(),
            )
            .unwrap_or([0; 15]);
        let extra_initial = (attrs[5] & attributes::SPELL_ATTR5_EXTRA_INITIAL_PERIOD) != 0;
        let school_mask = i32::from(
            spell_store
                .hit_metadata_for_difficulty_like_cpp(
                    tracked.spell_id,
                    difficulty_id,
                    difficulty_store.as_deref(),
                )
                .map_or(1, |m| m.school_mask.max(1)),
        );
        let planned_effects: Vec<(&wow_data::SpellEffectInfo, u32, f32)> = effects
            .iter()
            .filter_map(|eff| {
                if tracked.effect_mask & (1u32 << eff.effect_index) == 0
                    || !is_periodic_aura_type_like_cpp(eff.effect_aura)
                {
                    return None;
                }
                let base_period = resolve_effect_period_ms(
                    &spell_store,
                    tracked.spell_id,
                    difficulty_id,
                    eff,
                    difficulty_store.as_deref(),
                );
                let period_ms = calculate_effective_period_ms_like_cpp(
                    host,
                    tracked.spell_id,
                    tracked.caster_guid,
                    base_period,
                    &attrs,
                );
                let (is_periodic, period_ms) =
                    crate::spell_scripts::run_session_aura_calc_periodic_hook_like_cpp(
                        host.core(),
                        host.hub_ref()
                            .catalogs
                            .spell_catalogs
                            .spell_script_names_store_like_cpp()
                            .map(AsRef::as_ref),
                        tracked.spell_id,
                        eff.effect_index.min(u32::from(u8::MAX)) as u8,
                        tracked.caster_guid,
                        tracked.target_guid,
                        period_ms > 0,
                        period_ms,
                    );
                let bonus_coeff = spell_store.effect_bonus_coefficient_like_cpp(
                    tracked.spell_id,
                    difficulty_id,
                    eff.effect_index,
                );
                (is_periodic && period_ms > 0).then_some((eff, period_ms, bonus_coeff))
            })
            .collect();
        if planned_effects.is_empty() {
            continue;
        }
        let mut creature_due = Vec::new();
        let duration_i32 = tracked.duration_ms.min(i32::MAX as u32) as i32;
        let _ = host.core_mut().mutate_canonical_creature_by_guid_like_cpp(
            tracked.target_guid,
            |creature| {
                if !creature.unit().is_alive() {
                    return;
                }
                let auras = &mut creature.unit_mut().subsystems_mut().auras;
                for &(eff, period_ms, bonus_coeff) in &planned_effects {
                    let (ticks, _) = auras.advance_periodic_aura_tick_with_options_like_cpp(
                        tracked.slot,
                        eff.effect_index,
                        period_ms,
                        duration_i32,
                        extra_initial,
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
                        let base_amount = auras
                            .visible_aura_applications_like_cpp
                            .get(&tracked.slot)
                            .and_then(|vis| {
                                vis.effect_amounts
                                    .iter()
                                    .find(|e| u32::from(e.effect_index) == eff.effect_index)
                                    .map(|e| e.amount / i32::from(creature_stacks.max(1)))
                            })
                            .unwrap_or(eff.effect_base_points);
                        creature_due.push(DuePeriodicTick {
                            target_guid: tracked.target_guid,
                            target_is_player: false,
                            caster_guid: tracked.caster_guid,
                            spell_id: tracked.spell_id,
                            effect_index: eff.effect_index,
                            effect_type: eff.effect,
                            aura_type: eff.effect_aura,
                            base_amount,
                            bonus_coefficient: bonus_coeff,
                            bonus_coefficient_from_ap: eff.effect_bonus_coefficient_from_ap,
                            amplitude: eff.effect_amplitude,
                            misc_value_1: eff.effect_misc_value_1,
                            trigger_spell: eff.effect_trigger_spell,
                            school_mask,
                            stack_count: creature_stacks,
                            is_permanent: duration_i32 <= 0,
                            ticks,
                        });
                    }
                }
            },
        );
        due_ticks.extend(creature_due);
    }

    // 3. Execute all due periodic ticks cleanly outside any map/entity lock!
    let mut kills = Vec::new();
    for tick in due_ticks {
        for _ in 0..tick.ticks {
            execute_single_periodic_tick_like_cpp(
                host,
                &tick,
                item_guid_generator,
                creature_spawn_catalogs,
                &mut kills,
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
    let _ = crate::spell_scripts::drain_and_execute_delayed_script_events_for_host_like_cpp(
        host,
        player_guid,
        diff_ms,
        item_guid_generator,
        creature_spawn_catalogs,
    )
    .await;

    kills
}

pub(super) async fn dispatch_periodic_proc_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    tick: &DuePeriodicTick,
    harmful: bool,
    amount: u32,
    is_crit: bool,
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
    let hit_mask = if is_crit {
        wow_data::spell::PROC_HIT_CRITICAL_LIKE_CPP
    } else {
        wow_data::spell::PROC_HIT_NORMAL_LIKE_CPP
    };
    let proc_event = crate::ProcEventRuntimeInfoLikeCpp {
        actor_guid: tick.caster_guid,
        action_target_guid: tick.target_guid,
        type_mask_actor,
        type_mask_action_target,
        spell_type_mask,
        spell_phase_mask: wow_data::spell::PROC_SPELL_PHASE_HIT_LIKE_CPP,
        hit_mask,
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

#[path = "periodic_tick_and_dispel.rs"]
mod tick_and_dispel;
pub(super) use tick_and_dispel::apply_periodic_damage_taken_like_cpp;
use tick_and_dispel::execute_single_periodic_tick_like_cpp;
