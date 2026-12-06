// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 channeled spells, missile travel-time (`SPELL_STATE_DELAYED`),
//! cast/channel damage pushback & interruption (`Unit::DealDamage` / `Spell::Delayed`
//! / `Spell::DelayedChannel`), and ground-AOE `DynamicObject` (`Spell::EffectPersistentAA`)
//! for `#35`.
//!
//! C++ anchors:
//! - `Spell.cpp:850-870` (`Spell::CalculateDelayMomentForDst`)
//! - `Spell.cpp:2455-2478` (`Spell::AddUnitTarget` missile `TimeDelay`)
//! - `Spell.cpp:3854-3868`, `3964-3999`, `4031-4130`, `4254-4290` (`cast`, `handle_immediate`, `handle_delayed`, `update`)
//! - `Spell.cpp:4798`, `4854-4858` (`SendSpellGo` `MissileTrajectory.TravelTime`)
//! - `Spell.cpp:5185-5295` (`SendChannelUpdate`, `SendChannelStart`)
//! - `Spell.cpp:7748-7828` (`Spell::Delayed`, `Spell::DelayedChannel`)
//! - `Unit.cpp:1058-1103` (`Unit::DealDamage` pushback/interrupt)
//! - `SpellEffects.cpp:1441-1486` (`Spell::EffectPersistentAA`)
//! - `DynamicObject.cpp:136-192` (`DynamicObject::Update`, `Delay`, `Remove`)

use std::time::{Duration, Instant};

use wow_constants::SpellState;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::{attributes, aura_types, cast_prerequisites, spell_effect_types};
use wow_entities::{
    ActiveAreaSpellLikeCpp, ActiveChannelStateLikeCpp, CurrentSpellRef, CurrentSpellSlot,
    PendingDelayedSpellImpactLikeCpp, SpellCastMetadata,
};
use wow_packet::ServerPacket;
use wow_packet::packets::spell::{
    SpellCastVisual, SpellChannelStartInterruptImmunities, SpellChannelStartPkt,
    SpellChannelUpdatePkt, SpellDelayedPkt, SpellTargetData,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;

use super::SpellExecutionHostLikeCpp;
use super::cast_state::publish_player_cast_frame_like_cpp;

/// Outcome of C++ `Unit::DealDamage` cast/channel pushback & interruption check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamagePushbackOutcomeLikeCpp {
    Noop,
    CastInterrupted,
    CastDelayed {
        actual_delay_ms: u32,
    },
    ChannelDelayed {
        actual_delay_ms: u32,
        new_remaining_ms: u32,
    },
}

fn current_residence_revision_for_frame<H: SpellExecutionHostLikeCpp>(
    host: &H,
    metadata: SpellCastMetadata,
) -> SpellCastMetadata {
    if metadata.prepared_residence_revision.is_some() {
        return metadata;
    }
    let revision = host.core().player_handle_like_cpp.and_then(|handle| {
        let manager = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
        manager
            .player_active_residence_revision_like_cpp(handle)
            .map(|(_, rev)| rev)
    });
    SpellCastMetadata {
        prepared_residence_revision: revision,
        ..metadata
    }
}

/// C++ `Spell::CalculateDelayMomentForDst` (`Spell.cpp:850-870`) and
/// `Spell::AddUnitTarget` (`Spell.cpp:2455-2478`).
pub(super) fn calculate_missile_travel_time_ms_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    difficulty_id: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
) -> u32 {
    let (speed, launch_delay, special_delay_calc) = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let Some(store) = hub.catalogs.spell_store() else {
            return 0;
        };
        let (speed, launch_delay) = store.speed_and_launch_delay_for_difficulty_like_cpp(
            spell_id,
            difficulty_id,
            difficulties,
        );
        let special = store
            .misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
            .is_some_and(|attrs| attrs[9] & attributes::SPELL_ATTR9_SPECIAL_DELAY_CALCULATION != 0);
        (speed, launch_delay, special)
    };

    let has_traj = metadata.request_has_trajectory_like_cpp;
    if !has_traj && speed <= 0.0 && launch_delay <= 0.0 {
        return 0;
    }

    let resolve_positions = || -> Option<(Position, f32, Option<(Position, f32)>)> {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let key = match manager.player_residence_like_cpp(handle)? {
            wow_map::PlayerResidenceLikeCpp::Active(key) => key,
            wow_map::PlayerResidenceLikeCpp::Detached => return None,
        };
        let map = manager.find_map(key.map_id, key.instance_id)?.map();
        let caster_unit = if caster_guid.is_player() {
            map.get_typed_player(caster_guid).map(|p| p.unit())
        } else if caster_guid.is_creature() {
            map.get_typed_creature(caster_guid).map(|c| c.unit())
        } else if caster_guid.is_pet() {
            map.get_typed_pet(caster_guid).map(|p| p.creature().unit())
        } else {
            None
        }?;
        let caster_pos = caster_unit.world().position();
        let caster_radius = caster_unit.data().bounding_radius.max(0.0);

        let target_info = if !target_guid.is_empty() && target_guid != caster_guid {
            let target_unit = if target_guid.is_player() {
                map.get_typed_player(target_guid).map(|p| p.unit())
            } else if target_guid.is_creature() {
                map.get_typed_creature(target_guid).map(|c| c.unit())
            } else if target_guid.is_pet() {
                map.get_typed_pet(target_guid).map(|p| p.creature().unit())
            } else {
                None
            };
            target_unit.map(|u| (u.world().position(), u.data().bounding_radius.max(0.0)))
        } else {
            None
        };
        Some((caster_pos, caster_radius, target_info))
    };

    if let Some(dst_loc) = target_data.dst_location.as_ref() {
        let dst = dst_loc.position;
        if has_traj {
            let speed_xy = metadata.request_trajectory_speed_like_cpp
                * metadata.request_trajectory_pitch_like_cpp.cos();
            if speed_xy > 0.0
                && let Some((caster_pos, _, _)) = resolve_positions()
            {
                let dx = dst.x - caster_pos.x;
                let dy = dst.y - caster_pos.y;
                let dist_2d = (dx * dx + dy * dy).sqrt();
                return ((dist_2d / speed_xy + launch_delay) * 1000.0)
                    .floor()
                    .max(0.0) as u32;
            }
        }
        if special_delay_calc {
            return ((speed + launch_delay) * 1000.0).floor().max(0.0) as u32;
        }
        if speed > 0.0 {
            if let Some((caster_pos, _, _)) = resolve_positions() {
                let dist = caster_pos.distance(&dst);
                return ((dist / speed + launch_delay) * 1000.0).floor().max(0.0) as u32;
            }
        }
        return (launch_delay * 1000.0).floor().max(0.0) as u32;
    }

    if !target_guid.is_empty() && target_guid != caster_guid {
        let mut hit_delay = launch_delay.max(0.0);
        if special_delay_calc {
            hit_delay += speed.max(0.0);
        } else if speed > 0.0 {
            let dist = if let Some((caster_pos, caster_radius, Some((target_pos, target_radius)))) =
                resolve_positions()
            {
                (caster_pos.distance(&target_pos) - caster_radius - target_radius).max(5.0)
            } else {
                5.0
            };
            hit_delay += dist / speed;
        }
        return (hit_delay * 1000.0).floor().max(0.0) as u32;
    }

    (launch_delay * 1000.0).floor().max(0.0) as u32
}

/// Enqueue an in-flight delayed missile impact (`SPELL_STATE_DELAYED`) on the
/// canonical player `CastExecutionStateLikeCpp`.
#[allow(clippy::too_many_arguments)]
pub(super) fn enqueue_delayed_missile_impact_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id: i32,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual: SpellCastVisual,
    target_data: SpellTargetData,
    mut metadata: SpellCastMetadata,
    travel_time_ms: u32,
) -> bool {
    let revision = host.core().player_handle_like_cpp.and_then(|handle| {
        let manager = host.core().canonical_map_manager.as_ref()?.lock().ok()?;
        manager
            .player_active_residence_revision_like_cpp(handle)
            .map(|(_, rev)| rev)
    });
    metadata.delayed_missile_impact_like_cpp = true;
    let impact = PendingDelayedSpellImpactLikeCpp {
        spell_id,
        caster_guid,
        target_guid,
        cast_id,
        spell_visual: crate::spell_cast_adapter::retain_visual(spell_visual),
        target_data: crate::spell_cast_adapter::retain_targets(target_data),
        metadata,
        prepared_residence_revision: revision,
        fire_at: Instant::now() + Duration::from_millis(u64::from(travel_time_ms)),
        travel_time_ms,
    };
    host.mutate_cast_execution_like_cpp(|state| {
        state.delayed_impacts.push(impact);
    })
    .is_some()
}

/// Check if a delayed missile's unit target is still alive & in world on arrival
/// (`Spell.cpp:2752`).
pub(super) fn delayed_missile_target_still_valid_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &H,
    spell_id: i32,
    difficulty_id: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
) -> bool {
    if target_guid.is_empty() || target_guid == caster_guid {
        return true;
    }
    let allow_dead_target = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        hub.catalogs.spell_store().is_some_and(|store| {
            store
                .misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
                .is_some_and(|attrs| attrs[2] & attributes::SPELL_ATTR2_ALLOW_DEAD_TARGET != 0)
        })
    };
    let core = host.core();
    let Some(handle) = core.player_handle_like_cpp else {
        return true;
    };
    let Some(manager) = core
        .canonical_map_manager
        .as_ref()
        .and_then(|m| m.lock().ok())
    else {
        return false;
    };
    let Some(wow_map::PlayerResidenceLikeCpp::Active(key)) =
        manager.player_residence_like_cpp(handle)
    else {
        return false;
    };
    let Some(map) = manager
        .find_map(key.map_id, key.instance_id)
        .map(|entry| entry.map())
    else {
        return false;
    };
    let target_unit = if target_guid.is_player() {
        map.get_typed_player(target_guid).map(|p| p.unit())
    } else if target_guid.is_creature() {
        map.get_typed_creature(target_guid).map(|c| c.unit())
    } else if target_guid.is_pet() {
        map.get_typed_pet(target_guid).map(|p| p.creature().unit())
    } else {
        None
    };
    let Some(unit) = target_unit else {
        return false;
    };
    if !unit.world().object().is_in_world() {
        return false;
    }
    allow_dead_target || unit.is_alive()
}

/// Start a channeled spell after `SMSG_SPELL_GO` (`Spell::handle_immediate` ->
/// `Spell::SendChannelStart`, `Spell.cpp:3967-3999`, `5205-5295`).
#[allow(clippy::too_many_arguments)]
pub(super) fn start_channeled_spell_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    spell_id: i32,
    difficulty_id: u8,
    caster_guid: ObjectGuid,
    target_guid: ObjectGuid,
    cast_id: ObjectGuid,
    spell_visual: &SpellCastVisual,
    target_data: &SpellTargetData,
    metadata: SpellCastMetadata,
) -> Option<u32> {
    let (is_channeled, is_self_channeled, base_duration_ms, channel_interrupt_flags) = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let store = hub.catalogs.spell_store()?;
        if !store.is_channeled_like_cpp(spell_id) {
            return None;
        }
        let attrs = store
            .misc_attributes_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
            .unwrap_or([0; 15]);
        let is_self_channeled = attrs[1] & attributes::SPELL_ATTR1_IS_SELF_CHANNELLED != 0;
        let duration_index = store
            .duration_index_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
            .unwrap_or(0);
        let db2_duration_ms = wow_data::spell_duration_ms_like_cpp(
            u32::from(duration_index),
            hub.catalogs.spell_catalogs.spell_duration_store.as_deref(),
        );
        let base_duration_ms = if db2_duration_ms > 0 {
            db2_duration_ms as u32
        } else {
            spell_info.cast_time_ms
        };
        let channel_interrupt_flags = store
            .channel_interrupt_flags_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
            .unwrap_or([0; 2]);
        (
            true,
            is_self_channeled,
            base_duration_ms,
            channel_interrupt_flags,
        )
    };
    if !is_channeled || base_duration_ms == 0 {
        return None;
    }

    // Apply caster haste (`ModCastingSpeed`) as C++ `ModSpellDurationTime` does.
    // Note: never nest `resolved_player_visible_auras_like_cpp` inside
    // `with_owned_player_like_cpp` — both acquire `canonical_map_manager`.
    let haste_mult = {
        let (_, hub) = host.split_spell_state_ref();
        let mut multiplier = 1.0_f32;
        if let Some(auras) = hub.resolved_player_visible_auras_like_cpp() {
            for aura in auras.values() {
                if let Some(store) = hub.catalogs.spell_store()
                    && let Some(effects) = store
                        .effects_for_difficulty_like_cpp(
                            aura.spell_id,
                            difficulty_id,
                            hub.catalogs.difficulty_store().map(AsRef::as_ref),
                        )
                        .or_else(|| store.get(aura.spell_id).map(wow_data::SpellInfo::effects))
                {
                    for eff in effects {
                        if eff.effect_aura == aura_types::SPELL_AURA_MOD_CASTING_SPEED_NOT_STACK
                            || eff.effect_aura == aura_types::SPELL_AURA_HASTE_SPELLS
                        {
                            let pct = eff.effect_base_points as f32;
                            let factor = (100.0 + pct) / 100.0;
                            if factor > 0.0 {
                                multiplier /= factor;
                            }
                        }
                    }
                }
            }
        }
        multiplier
    };
    let duration_ms = ((base_duration_ms as f32) * haste_mult).round().max(1.0) as u32;

    let mut channel_objects = Vec::new();
    let has_dst = target_data.dst_location.is_some();
    if !has_dst && !target_guid.is_empty() && target_guid != caster_guid {
        channel_objects.push(target_guid);
    } else if is_self_channeled {
        channel_objects.push(caster_guid);
    }
    let requires_alive_unit_target =
        !has_dst && !target_guid.is_empty() && target_guid != caster_guid && !is_self_channeled;

    let channel_state = ActiveChannelStateLikeCpp {
        spell_id,
        cast_id,
        target_guid,
        target_data: crate::spell_cast_adapter::retain_targets(target_data.clone()),
        spell_visual: crate::spell_cast_adapter::retain_visual(spell_visual.clone()),
        metadata,
        started_at: Instant::now(),
        total_duration_ms: duration_ms,
        effective_duration_ms: duration_ms,
        delay_at_damage_count: 0,
        channel_interrupt_flags,
        channel_objects,
        dynamic_object_guid: None,
        requires_alive_unit_target,
    };

    // Cancel any previous channel cleanly first.
    if host
        .mutate_cast_execution_like_cpp(|state| state.active_channel.is_some())
        .unwrap_or(false)
    {
        let _ = finish_or_cancel_active_channel_like_cpp(host, None);
    }

    host.mutate_cast_execution_like_cpp(|state| {
        state.active_channel = Some(channel_state);
    });
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        player.unit_mut().subsystems_mut().spells.set_current_spell(
            CurrentSpellSlot::Channeled,
            CurrentSpellRef::new(spell_id as u32, Some(caster_guid), Some(cast_id))
                .with_cast_time_ms(duration_ms)
                .with_state(SpellState::Casting),
        );
    });

    let school_immunities = {
        let (spell_state, hub) = host.split_spell_state_ref();
        spell_state.represented_school_immunity_mask_like_cpp(hub) as i32
    };
    let interrupt_immunities =
        (school_immunities != 0).then_some(SpellChannelStartInterruptImmunities {
            school_immunities,
            immunities: 0,
        });
    let pkt = SpellChannelStartPkt {
        caster_guid,
        spell_id,
        visual: spell_visual.clone(),
        channel_duration_ms: duration_ms,
        interrupt_immunities,
        heal_prediction: None,
    };
    let frame_meta = current_residence_revision_for_frame(host, metadata);
    publish_player_cast_frame_like_cpp(host, frame_meta, pkt.to_bytes());
    Some(duration_ms)
}

/// Finish or cancel the active channeled spell (`Spell::SendChannelUpdate(0)`,
/// clears `CurrentSpellSlot::Channeled`, and removes any channel-bound area
/// `DynamicObject`). Returns `true` if a channel was active and closed.
pub fn finish_or_cancel_active_channel_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_id_filter: Option<i32>,
) -> bool {
    let Some(channel) = host
        .mutate_cast_execution_like_cpp(|state| state.take_interrupted_channel(spell_id_filter))
        .flatten()
    else {
        return false;
    };
    let _ = host.core().mutate_canonical_player_like_cpp(|player| {
        player
            .unit_mut()
            .subsystems_mut()
            .spells
            .clear_current_spell(CurrentSpellSlot::Channeled);
    });

    if let Some(dyn_guid) = channel.dynamic_object_guid {
        remove_area_dynamic_object_for_player_like_cpp(host, dyn_guid);
    }

    if let Some(caster_guid) = host.player_guid() {
        let pkt = SpellChannelUpdatePkt {
            caster_guid,
            time_remaining_ms: 0,
        };
        let frame_meta = current_residence_revision_for_frame(host, channel.metadata);
        publish_player_cast_frame_like_cpp(host, frame_meta, pkt.to_bytes());
    }
    true
}

fn remove_area_dynamic_object_for_player_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    dyn_guid: ObjectGuid,
) -> bool {
    let removed_from_map = (|| {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let key = match manager.player_residence_like_cpp(handle)? {
            wow_map::PlayerResidenceLikeCpp::Active(key) => key,
            wow_map::PlayerResidenceLikeCpp::Detached => return None,
        };
        let map = manager.find_map_mut(key.map_id, key.instance_id)?.map_mut();
        Some(map.remove_area_dynamic_object_like_cpp(dyn_guid))
    })()
    .unwrap_or(false);
    host.mutate_cast_execution_like_cpp(|state| {
        state
            .active_area_spells
            .retain(|area| area.dynamic_object_guid != dyn_guid);
    });
    removed_from_map
}

/// C++ `Spell::EffectPersistentAA` (`SpellEffects.cpp:1441-1486`):
/// spawns an `AreaSpell` `DynamicObject` at the resolved destination, records
/// initial targets inside radius, and binds it to any matching active channel.
/// Returns `true` if a `DynamicObject` was added to the map (visibility should refresh).
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_persistent_area_aura_effect_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    spell_info: &wow_data::SpellInfo,
    effect_index: u32,
    spell_id: i32,
    cast_id: ObjectGuid,
    caster_guid: ObjectGuid,
    spell_visual_id: u32,
    effect_target_data: &SpellTargetData,
    fallback_target_data: &SpellTargetData,
    difficulty_id: u8,
) -> bool {
    // C++ `SpellEffects.cpp:1451-1453`: only handle at the last PERSISTENT_AREA_AURA effect.
    let has_later_paa = spell_info.effects().iter().any(|effect| {
        effect.effect_index > effect_index
            && effect.effect == spell_effect_types::SPELL_EFFECT_PERSISTENT_AREA_AURA
    });
    if has_later_paa {
        return false;
    }

    let radius_index = spell_info
        .effects()
        .iter()
        .find(|e| e.effect_index == effect_index)
        .map_or(0, |e| e.effect_radius_index_1);
    let radius = {
        let hub = host.hub_ref();
        let resolved = wow_data::spell_effect_radius_like_cpp(
            radius_index,
            hub.catalogs.spell_catalogs.spell_radius_store.as_deref(),
        );
        if resolved > 0.0 { resolved } else { 5.0 }
    };

    let active_channel_remaining_ms = host
        .mutate_cast_execution_like_cpp(|state| {
            state
                .active_channel
                .as_ref()
                .filter(|ch| ch.spell_id == spell_id)
                .map(ActiveChannelStateLikeCpp::remaining_ms)
        })
        .flatten();
    let duration_ms: u32 = if let Some(rem) = active_channel_remaining_ms.filter(|r| *r > 0) {
        rem
    } else {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let duration_index = hub
            .catalogs
            .spell_store()
            .and_then(|s| {
                s.duration_index_for_difficulty_like_cpp(spell_id, difficulty_id, difficulties)
            })
            .unwrap_or(0);
        let db2_ms = wow_data::spell_duration_ms_like_cpp(
            u32::from(duration_index),
            hub.catalogs.spell_catalogs.spell_duration_store.as_deref(),
        );
        if db2_ms > 0 { db2_ms as u32 } else { 8_000 }
    };

    let realm_id = host.core().realm_id;
    let server_id = caster_guid.server_id();
    let cast_time_ms = u64::from(wow_world_core::session::game_time_ms_like_cpp());

    let created = (|| -> Option<(ObjectGuid, Position, Vec<ObjectGuid>)> {
        let core = host.core();
        let handle = core.player_handle_like_cpp?;
        let mut manager = core.canonical_map_manager.as_ref()?.lock().ok()?;
        let key = match manager.player_residence_like_cpp(handle)? {
            wow_map::PlayerResidenceLikeCpp::Active(key) => key,
            wow_map::PlayerResidenceLikeCpp::Detached => return None,
        };
        let map = manager.find_map_mut(key.map_id, key.instance_id)?.map_mut();
        let dest = effect_target_data
            .dst_location
            .as_ref()
            .or(fallback_target_data.dst_location.as_ref())
            .map(|loc| loc.position)
            .or_else(|| {
                map.get_typed_player(caster_guid)
                    .map(|player| player.unit().world().position())
            })?;
        let dyn_guid = map
            .create_area_spell_dynamic_object_like_cpp(
                caster_guid,
                spell_id as u32,
                spell_visual_id.min(i32::MAX as u32) as i32,
                dest,
                radius,
                duration_ms.min(i32::MAX as u32) as i32,
                cast_time_ms,
                realm_id,
                server_id,
            )
            .ok()?;
        let inside_targets = map.collect_alive_units_in_radius_like_cpp(dest, radius);
        Some((dyn_guid, dest, inside_targets))
    })();

    let Some((dyn_guid, center, inside_targets)) = created else {
        return false;
    };

    let area = ActiveAreaSpellLikeCpp {
        dynamic_object_guid: dyn_guid,
        spell_id,
        cast_id,
        caster_guid,
        center,
        radius,
        expires_at: Instant::now() + Duration::from_millis(u64::from(duration_ms)),
        inside_targets,
    };
    host.mutate_cast_execution_like_cpp(|state| {
        if let Some(channel) = state.active_channel.as_mut()
            && channel.spell_id == spell_id
        {
            channel.dynamic_object_guid = Some(dyn_guid);
        }
        state.active_area_spells.push(area);
    });
    true
}

/// Drive active channel expiry/target-validity and ground-AOE `DynamicObject`
/// lifetime + target enter/leave tracking from the existing session cast tick.
pub async fn tick_active_channel_and_area_spells_like_cpp<H: SpellExecutionHostLikeCpp>(
    host: &mut H,
    creature_spawn_catalogs: &CreatureSpawnCatalogsLikeCpp,
) {
    let mut visibility_dirty = false;

    // 1. Active channel expiry / caster death / target-loss check (C++ Spell::update SPELL_STATE_CASTING).
    let channel_check = host
        .mutate_cast_execution_like_cpp(|state| {
            state.active_channel.as_ref().map(|ch| {
                (
                    ch.is_expired(),
                    ch.requires_alive_unit_target,
                    ch.target_guid,
                    ch.dynamic_object_guid.is_some(),
                    ch.metadata.prepared_residence_revision,
                )
            })
        })
        .flatten();

    if let Some((expired, requires_alive_target, target_guid, had_dyn_obj, expected_revision)) =
        channel_check
    {
        let should_stop = if expired {
            true
        } else {
            let residence_or_unit_broken = (|| -> bool {
                let core = host.core();
                let Some(handle) = core.player_handle_like_cpp else {
                    return false;
                };
                let Some(manager) = core
                    .canonical_map_manager
                    .as_ref()
                    .and_then(|m| m.lock().ok())
                else {
                    return true;
                };
                let Some((key, rev)) = manager.player_active_residence_revision_like_cpp(handle)
                else {
                    return true;
                };
                if expected_revision.is_some() && expected_revision != Some(rev) {
                    return true;
                }
                let Some(map) = manager
                    .find_map(key.map_id, key.instance_id)
                    .map(|e| e.map())
                else {
                    return true;
                };
                if map
                    .get_typed_player(handle.guid())
                    .is_none_or(|player| !player.unit().is_alive())
                {
                    return true;
                }
                if requires_alive_target {
                    let target_alive = if target_guid.is_player() {
                        map.get_typed_player(target_guid).is_some_and(|p| {
                            p.unit().is_alive() && p.unit().world().object().is_in_world()
                        })
                    } else if target_guid.is_creature() {
                        map.get_typed_creature(target_guid).is_some_and(|c| {
                            c.unit().is_alive() && c.unit().world().object().is_in_world()
                        })
                    } else if target_guid.is_pet() {
                        map.get_typed_pet(target_guid).is_some_and(|p| {
                            p.creature().unit().is_alive()
                                && p.creature().unit().world().object().is_in_world()
                        })
                    } else {
                        false
                    };
                    if !target_alive {
                        return true;
                    }
                }
                false
            })();
            residence_or_unit_broken
        };

        if should_stop && finish_or_cancel_active_channel_like_cpp(host, None) && had_dyn_obj {
            visibility_dirty = true;
        }
    }

    // 2. Ground-AOE DynamicObject expiry & target enter/leave refresh.
    let area_snapshots: Vec<(ObjectGuid, Position, f32, bool)> = host
        .mutate_cast_execution_like_cpp(|state| {
            let now = Instant::now();
            state
                .active_area_spells
                .iter()
                .map(|area| {
                    (
                        area.dynamic_object_guid,
                        area.center,
                        area.radius,
                        now >= area.expires_at,
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    if !area_snapshots.is_empty() {
        let mut expired_guids = Vec::new();
        let mut updated_targets: Vec<(ObjectGuid, Vec<ObjectGuid>)> = Vec::new();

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
            for (dyn_guid, center, radius, expired) in area_snapshots {
                if expired || map.get_typed_dynamic_object(dyn_guid).is_none() {
                    if map.remove_area_dynamic_object_like_cpp(dyn_guid) {
                        visibility_dirty = true;
                    }
                    expired_guids.push(dyn_guid);
                } else {
                    let inside = map.collect_alive_units_in_radius_like_cpp(center, radius);
                    updated_targets.push((dyn_guid, inside));
                }
            }
        }

        if !expired_guids.is_empty() || !updated_targets.is_empty() {
            host.mutate_cast_execution_like_cpp(|state| {
                if !expired_guids.is_empty() {
                    state
                        .active_area_spells
                        .retain(|area| !expired_guids.contains(&area.dynamic_object_guid));
                }
                for (dyn_guid, inside) in updated_targets {
                    if let Some(area) = state
                        .active_area_spells
                        .iter_mut()
                        .find(|a| a.dynamic_object_guid == dyn_guid)
                    {
                        area.inside_targets = inside;
                    }
                }
            });
        }
    }

    if visibility_dirty {
        host.force_update_visibility_with_catalogs_like_cpp(creature_spawn_catalogs)
            .await;
    }
}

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

    // Sum `SPELL_AURA_REDUCE_PUSHBACK` (`149`) across active player auras.
    let delay_reduce_pct: i32 = {
        let hub = host.hub_ref();
        let difficulties = hub.catalogs.difficulty_store().map(AsRef::as_ref);
        let mut total = 0_i32;
        if let (Some(auras), Some(store)) = (
            hub.resolved_player_visible_auras_like_cpp(),
            hub.catalogs.spell_store(),
        ) {
            for aura in auras.values() {
                if let Some(effects) = store
                    .effects_for_difficulty_like_cpp(aura.spell_id, difficulty_id, difficulties)
                    .or_else(|| store.get(aura.spell_id).map(wow_data::SpellInfo::effects))
                {
                    for eff in effects {
                        if eff.effect_aura == aura_types::SPELL_AURA_REDUCE_PUSHBACK {
                            total = total.saturating_add(eff.effect_base_points);
                        }
                    }
                }
            }
        }
        total
    };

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

    host.mutate_cast_execution_like_cpp(|state| {
        state.delayed_impacts.clear();
        state.active_area_spells.clear();
    });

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
    crate::clear_non_death_persistent_player_auras_on_death_like_cpp(host);
}
