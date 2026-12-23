// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Spell cast/channel damage pushback, interruption, and death/transfer teardown.

use super::*;

/// C++ `Unit::DealDamage` (`Unit.cpp:1058-1103`) -> `Spell::Delayed` (`Spell.cpp:7748`)
/// / `Spell::DelayedChannel` (`Spell.cpp:7784`) / `Unit::InterruptNonMeleeSpells`.
pub fn apply_damage_pushback_and_interrupt_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    attacker_guid: ObjectGuid,
    damage_taken: u32,
    source_spell_id: Option<i32>,
    is_dot_or_nodamage: bool,
) -> DamagePushbackOutcomeLikeCpp {
    if is_dot_or_nodamage {
        return DamagePushbackOutcomeLikeCpp::Noop;
    }
    let Some(player_guid) = host.player_guid() else {
        return DamagePushbackOutcomeLikeCpp::Noop;
    };
    if attacker_guid == player_guid {
        return DamagePushbackOutcomeLikeCpp::Noop;
    }

    let difficulty_id = host.core().current_map_difficulty_id_like_cpp();

    // Check source spell pushback exclusions (`Unit.cpp:1060`).
    if let Some(src_spell_id) = source_spell_id {
        let excluded = {
            let hub = host.hub_ref();
            let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
            hub.catalogs.spell_store().is_some_and(|store| {
                store
                    .misc_attributes_for_difficulty_like_cpp(
                        src_spell_id,
                        difficulty_id,
                        difficulties,
                    )
                    .is_some_and(|attrs| {
                        attrs[6] & attributes::SPELL_ATTR6_NO_PUSHBACK != 0
                            || attrs[7] & attributes::SPELL_ATTR7_DONT_CAUSE_SPELL_PUSHBACK != 0
                            || attrs[3] & attributes::SPELL_ATTR3_TREAT_AS_PERIODIC != 0
                    })
            })
        };
        if excluded {
            return DamagePushbackOutcomeLikeCpp::Noop;
        }
    }

    // Sum `SPELL_AURA_REDUCE_PUSHBACK` (`149`) across active player auras via the shared summary.
    let delay_reduce_pct: i32 =
        crate::WotlkAuraEffectSummaryLikeCpp::compute_for_player_host_like_cpp(host)
            .map_or(0, |summary| summary.pushback_reduction_pct);

    // 1. Active preparing generic cast (`CURRENT_GENERIC_SPELL`, `SPELL_STATE_PREPARING`).
    let active_cast_info = host
        .mutate_cast_execution_like_cpp(|state| {
            state
                .active
                .as_ref()
                .map(|cast| (cast.spell_id, cast.cast_time_ms, cast.metadata))
        })
        .flatten();
    if let Some((cast_spell_id, cast_time_ms, cast_meta)) = active_cast_info
        && cast_time_ms > 0
    {
        let cast_diff = cast_meta
            .actual_spell_difficulty_id_like_cpp
            .unwrap_or(difficulty_id);
        let interrupt_flags = {
            let hub = host.hub_ref();
            let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
            hub.catalogs.spell_store().map_or(0, |store| {
                store.cast_interrupt_flags_for_difficulty_like_cpp(
                    cast_spell_id,
                    cast_diff,
                    difficulties,
                )
            })
        };

        let is_interrupted = if damage_taken == 0 {
            interrupt_flags & cast_prerequisites::SPELL_INTERRUPT_FLAG_ZERO_DAMAGE_CANCELS != 0
        } else {
            interrupt_flags
                & (cast_prerequisites::SPELL_INTERRUPT_FLAG_DAMAGE_CANCELS_PLAYER_ONLY
                    | cast_prerequisites::SPELL_INTERRUPT_FLAG_DAMAGE_CANCELS)
                != 0
        };
        if is_interrupted {
            if let Some(cast) = host
                .mutate_cast_execution_like_cpp(|state| state.take_interrupted_cast(None))
                .flatten()
            {
                let (spell_state, mut hub) = host.split_spell_state_mut();
                spell_state.publish_player_cast_interruption_like_cpp(&mut hub, cast);
                return DamagePushbackOutcomeLikeCpp::CastInterrupted;
            }
        } else if damage_taken > 0
            && (interrupt_flags
                & (cast_prerequisites::SPELL_INTERRUPT_FLAG_DAMAGE_PUSHBACK_PLAYER_ONLY
                    | cast_prerequisites::SPELL_INTERRUPT_FLAG_DAMAGE_PUSHBACK)
                != 0)
        {
            if let Some(actual_delay_ms) = host
                .mutate_cast_execution_like_cpp(|state| {
                    state.delay_active_cast_like_cpp(delay_reduce_pct)
                })
                .flatten()
            {
                let pkt = SpellDelayedPkt {
                    caster: player_guid,
                    actual_delay_ms,
                };
                let frame_meta = current_residence_revision_for_frame(host, cast_meta);
                publish_player_cast_frame_like_cpp(host, frame_meta, pkt.to_bytes());
                return DamagePushbackOutcomeLikeCpp::CastDelayed { actual_delay_ms };
            }
        }
    }

    // 2. Active channeled cast (`CURRENT_CHANNELED_SPELL`, `SPELL_STATE_CASTING`).
    if damage_taken > 0 {
        let channel_eligible = host
            .mutate_cast_execution_like_cpp(|state| {
                state.active_channel.as_ref().map(|ch| {
                    (
                        ch.channel_interrupt_flags[0]
                            & cast_prerequisites::SPELL_AURA_INTERRUPT_FLAG_DAMAGE_CHANNEL_DURATION
                            != 0,
                        ch.metadata,
                    )
                })
            })
            .flatten();
        if let Some((has_channel_damage_flag, channel_meta)) = channel_eligible
            && has_channel_damage_flag
            && let Some((actual_delay_ms, new_remaining_ms, dyn_guid)) = host
                .mutate_cast_execution_like_cpp(|state| {
                    state.delay_active_channel_like_cpp(delay_reduce_pct)
                })
                .flatten()
        {
            if let Some(dyn_guid) = dyn_guid {
                // C++ `Spell::DelayedChannel`: `dynObj->Delay(delaytime)`.
                if let Some(handle) = host.core().player_handle_like_cpp
                    && let Some(mut manager) = host
                        .core()
                        .canonical_map_manager
                        .as_ref()
                        .and_then(|m| m.lock().ok())
                    && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
                        manager.player_residence_like_cpp(handle)
                    && let Some(map) = manager
                        .find_map_mut(key.map_id, key.instance_id)
                        .map(|e| e.map_mut())
                {
                    let _ = map.delay_area_dynamic_object_like_cpp(
                        dyn_guid,
                        actual_delay_ms.min(i32::MAX as u32) as i32,
                    );
                }
                host.mutate_cast_execution_like_cpp(|state| {
                    if let Some(area) = state
                        .active_area_spells
                        .iter_mut()
                        .find(|a| a.dynamic_object_guid == dyn_guid)
                    {
                        let delay = Duration::from_millis(u64::from(actual_delay_ms));
                        area.expires_at = area
                            .expires_at
                            .checked_sub(delay)
                            .unwrap_or_else(Instant::now);
                    }
                });
            }

            let pkt = SpellChannelUpdatePkt {
                caster_guid: player_guid,
                time_remaining_ms: new_remaining_ms.min(i32::MAX as u32) as i32,
            };
            let frame_meta = current_residence_revision_for_frame(host, channel_meta);
            publish_player_cast_frame_like_cpp(host, frame_meta, pkt.to_bytes());

            if new_remaining_ms == 0 {
                let _ = host.mutate_cast_execution_like_cpp(|state| state.active_channel.take());
                let _ = host.core().mutate_canonical_player_like_cpp(|player| {
                    player
                        .unit_mut()
                        .subsystems_mut()
                        .spells
                        .clear_current_spell(CurrentSpellSlot::Channeled);
                });
                if let Some(dyn_guid) = dyn_guid {
                    remove_area_dynamic_object_for_player_like_cpp(host, dyn_guid);
                }
            }
            return DamagePushbackOutcomeLikeCpp::ChannelDelayed {
                actual_delay_ms,
                new_remaining_ms,
            };
        }
    }

    DamagePushbackOutcomeLikeCpp::Noop
}

/// Teardown active cast, active channel, in-flight delayed missiles, and
/// caster-owned area `DynamicObject`s when the player dies, disconnects, or
/// leaves the map.
pub fn teardown_player_spells_on_death_or_transfer_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
) {
    if let Some(cast) = host
        .mutate_cast_execution_like_cpp(|state| state.take_interrupted_cast(None))
        .flatten()
    {
        let (spell_state, mut hub) = host.split_spell_state_mut();
        spell_state.publish_player_cast_interruption_like_cpp(&mut hub, cast);
    }
    let _ = finish_or_cancel_active_channel_like_cpp(host, None);
    let _ = crate::cancel_auto_repeat_spell_like_cpp(host, None);
    let _ = host.mutate_cast_execution_like_cpp(|state| {
        state.pending_melee_spell = None;
    });
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        player
            .unit_mut()
            .subsystems_mut()
            .spells
            .clear_current_spell(CurrentSpellSlot::Melee);
    });

    let area_strips: Vec<(i32, ObjectGuid, Vec<ObjectGuid>)> = host
        .mutate_cast_execution_like_cpp(|state| {
            state.delayed_impacts.clear();
            state
                .active_area_spells
                .drain(..)
                .filter(|a| !a.applied_targets.is_empty())
                .map(|a| (a.spell_id, a.caster_guid, a.applied_targets))
                .collect()
        })
        .unwrap_or_default();
    for (spell_id, caster_guid, applied) in area_strips {
        super::super::area_aura_tick::strip_area_spell_auras_from_targets_like_cpp(
            host,
            spell_id,
            caster_guid,
            &applied,
        );
    }
    let player_is_dead = host
        .core()
        .with_owned_player_like_cpp(|p| !p.unit().is_alive())
        .unwrap_or(false);
    super::super::unit_area_aura_tick::teardown_player_owned_unit_area_auras_like_cpp(
        host,
        player_is_dead,
    );

    if let (Some(player_guid), Some(handle)) =
        (host.player_guid(), host.core().player_handle_like_cpp)
        && let Some(mut manager) = host
            .core()
            .canonical_map_manager
            .as_ref()
            .and_then(|m| m.lock().ok())
        && let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
            manager.player_residence_like_cpp(handle)
        && let Some(map) = manager
            .find_map_mut(key.map_id, key.instance_id)
            .map(|e| e.map_mut())
    {
        let _ = map.remove_all_dynamic_objects_for_caster_like_cpp(player_guid);
    }
}
