// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI visual, environment, phase, movement-state, respawn, and equipment
//! action executors split from `smart_script_go_and_world_actions.rs` (`L7` / `#48`).

use wow_ai::{SmartActionOutput, SmartTargetSpec, SmartTargetType};
use wow_core::{ObjectGuid, Position};
use wow_data::{CreatureEquipmentInfoLikeCpp, CreatureEquipmentStoreLikeCpp};
use wow_entities::{BASE_MOVE_SPEED, MovementGeneratorType, MovementSlot, VisibleItemValues};
use wow_map::{MapManager, SpawnObjectType};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{OverrideLight, TriggerCinematic, TriggerMovie, Weather};
use wow_packet::packets::spell::PlaySpellVisualKit;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_actions::broadcast_creature_packet_to_nearby_recipients;
use crate::smart_script_go_and_world_actions::{
    resolve_gameobject_targets_like_cpp, resolve_unit_targets_like_cpp,
};
use crate::smart_script_runtime::SmartScriptTickSummaryLikeCpp;
use crate::smart_script_world_actions::{push_packet_to_player, resolve_player_targets};

#[allow(clippy::too_many_arguments)]
pub(crate) fn execute_world_effects_smart_action_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    action: SmartActionOutput,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    broadcast_range: f32,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> Option<SmartActionOutput> {
    match action {
        SmartActionOutput::PlayMovie { movie_id, target } => {
            if movie_id != 0 {
                let bytes = TriggerMovie { movie_id }.to_bytes();
                for player_guid in
                    resolve_player_targets(&target, map_id, instance_id, false, recipients)
                {
                    push_packet_to_player(player_guid, bytes.clone(), recipients, deliveries);
                }
            }
            None
        }
        SmartActionOutput::PlaySpellVisualKit {
            kit_id,
            kit_type,
            duration,
            target,
        } => {
            if kit_id != 0
                && let Some(map_entry) = map_guard.find_map(u32::from(map_id), instance_id)
            {
                for unit_guid in
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                {
                    let pos = if unit_guid.is_creature() {
                        map_entry.map().get_typed_creature(unit_guid).map(|c| c.position())
                    } else if unit_guid.is_player() {
                        map_entry
                            .map()
                            .get_typed_player(unit_guid)
                            .map(|p| p.unit().world().position())
                    } else {
                        None
                    };
                    if let Some(pos) = pos {
                        let bytes = PlaySpellVisualKit {
                            unit: unit_guid,
                            kit_record_id: kit_id,
                            kit_type,
                            duration,
                            mounted_visual: false,
                        }
                        .to_bytes();
                        broadcast_creature_packet_to_nearby_recipients(
                            pos,
                            map_id,
                            instance_id,
                            broadcast_range,
                            bytes,
                            recipients,
                            deliveries,
                        );
                    }
                }
            }
            None
        }
        SmartActionOutput::OverrideWeather {
            zone_id,
            weather_id,
            intensity,
        } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                map_entry
                    .map_mut()
                    .set_zone_weather_like_cpp(zone_id, weather_id, intensity);
                summary.state_mutations += 1;
                let bytes = Weather::new(weather_id, intensity, false).to_bytes();
                for r in recipients {
                    if r.is_in_world
                        && r.map_id == map_id
                        && r.instance_id == instance_id
                        && r.zone_id == zone_id
                    {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            registration: r.registration,
                            recipient_guid: r.guid,
                            packet_bytes: bytes.clone(),
                        });
                    }
                }
            }
            None
        }
        SmartActionOutput::SetMovementSpeed {
            move_type,
            speed,
            target,
        } => {
            let idx = move_type as usize;
            if let Some(&base_speed) = BASE_MOVE_SPEED.get(idx)
                && base_speed > 0.0
                && let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
            {
                let rate = (speed / base_speed).max(0.01_f32);
                for unit_guid in
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                {
                    if unit_guid.is_creature()
                        && map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(unit_guid, |c| {
                                c.unit_mut().set_speed_rate_at_like_cpp(idx, rate)
                            })
                            .unwrap_or(false)
                    {
                        summary.state_mutations += 1;
                    }
                }
            }
            None
        }
        SmartActionOutput::SetIngamePhaseId {
            phase_id,
            apply,
            target,
        } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                let mut mutated = false;
                let targets = if matches!(
                    target.target_type,
                    SmartTargetType::ClosestGameObject
                        | SmartTargetType::GameObjectGuid
                        | SmartTargetType::GameObjectRange
                ) {
                    let source_pos = map_entry
                        .map()
                        .get_typed_creature(guid)
                        .map_or(Position::new(0.0, 0.0, 0.0, 0.0), |c| c.position());
                    resolve_gameobject_targets_like_cpp(map_entry.map(), source_pos, &target)
                } else {
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                };
                for target_guid in targets {
                    let update_ps = |ps: &mut wow_entities::PhaseShift| -> bool {
                        if apply {
                            ps.insert(phase_id);
                            true
                        } else {
                            ps.remove_phase_like_cpp(phase_id)
                        }
                    };
                    if target_guid.is_creature() {
                        if map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(target_guid, |c| {
                                update_ps(c.unit_mut().world_mut().phase_shift_mut())
                            })
                            .unwrap_or(false)
                        {
                            mutated = true;
                        }
                    } else if target_guid.is_game_object() {
                        if let Some(go) = map_entry.map_mut().get_typed_game_object_mut(target_guid)
                            && update_ps(go.world_mut().phase_shift_mut())
                        {
                            mutated = true;
                        }
                    } else if target_guid.is_player()
                        && let Some(p) = map_entry.map_mut().get_typed_player_mut(target_guid)
                        && update_ps(p.unit_mut().world_mut().phase_shift_mut())
                    {
                        mutated = true;
                    }
                }
                if mutated {
                    summary.state_mutations += 1;
                }
            }
            None
        }
        SmartActionOutput::SetHealthRegen { enabled, target } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                for unit_guid in
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                {
                    if unit_guid.is_creature()
                        && map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(unit_guid, |c| {
                                c.set_regenerate_health(enabled);
                                true
                            })
                            .unwrap_or(false)
                    {
                        summary.state_mutations += 1;
                    }
                }
            }
            None
        }
        SmartActionOutput::RespawnBySpawnId {
            spawn_type,
            spawn_id,
        } => {
            if let Some(object_type) = u8::try_from(spawn_type)
                .ok()
                .and_then(SpawnObjectType::from_raw)
                && let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
                && map_entry
                    .map_mut()
                    .respawn_store_like_cpp_mut()
                    .respawn_by_spawn_id_like_cpp(object_type, u64::from(spawn_id), unix_now())
            {
                summary.state_mutations += 1;
            }
            None
        }
        SmartActionOutput::PlayCinematic {
            cinematic_id,
            target,
        } => {
            if cinematic_id != 0 {
                let bytes = TriggerCinematic {
                    cinematic_id,
                    conversation_guid: ObjectGuid::EMPTY,
                }
                .to_bytes();
                for player_guid in
                    resolve_player_targets(&target, map_id, instance_id, false, recipients)
                {
                    push_packet_to_player(player_guid, bytes.clone(), recipients, deliveries);
                }
            }
            None
        }
        SmartActionOutput::OverrideLight {
            zone_id,
            area_light_id,
            override_light_id,
            transition_ms,
        } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                map_entry.map_mut().set_zone_override_light_like_cpp(
                    zone_id,
                    area_light_id,
                    override_light_id,
                    transition_ms,
                );
                summary.state_mutations += 1;
                let bytes = OverrideLight {
                    area_light_id: area_light_id as i32,
                    override_light_id: override_light_id as i32,
                    transition_milliseconds: transition_ms as i32,
                }
                .to_bytes();
                for r in recipients {
                    if r.is_in_world
                        && r.map_id == map_id
                        && r.instance_id == instance_id
                        && r.zone_id == zone_id
                    {
                        deliveries.push(CreatureTextDeliveryLikeCpp {
                            registration: r.registration,
                            recipient_guid: r.guid,
                            packet_bytes: bytes.clone(),
                        });
                    }
                }
            }
            None
        }
        SmartActionOutput::RandomMove { distance, target } => {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                let mut found_target = false;
                let mut apply_random = |target_guid: ObjectGuid| {
                    if map_entry
                        .map_mut()
                        .with_creature_mut_like_cpp(target_guid, |creature| {
                            creature.runtime_like_cpp_mut().active_random_generator = None;
                            if distance != 0 {
                                creature.ai_ownership_mut().wander_radius = distance as f32;
                                creature.set_default_movement_type_runtime_like_cpp(
                                    MovementGeneratorType::Random,
                                );
                            } else {
                                creature.set_default_movement_type_runtime_like_cpp(
                                    MovementGeneratorType::Idle,
                                );
                                creature.unit_mut().subsystems_mut().motion.move_idle();
                            }
                            creature.sync_runtime_motion_master_like_cpp();
                            true
                        })
                        .unwrap_or(false)
                    {
                        summary.state_mutations += 1;
                    }
                };
                for target_guid in
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                {
                    if target_guid.is_creature() {
                        found_target = true;
                        apply_random(target_guid);
                    }
                }
                // C++ SmartScript.cpp:1791: falls back to `me` when no creature target resolved.
                if !found_target && guid.is_creature() {
                    apply_random(guid);
                }
            }
            None
        }
        SmartActionOutput::PauseMovement {
            movement_slot,
            pause_timer_ms,
            force,
            target,
        } => {
            let slot = match movement_slot {
                0 => Some(MovementSlot::Default),
                1 => Some(MovementSlot::Active),
                _ => None,
            };
            if let Some(slot) = slot
                && let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id)
            {
                for target_guid in
                    resolve_unit_targets_like_cpp(guid, map_id, instance_id, &target, recipients)
                {
                    let paused = if target_guid.is_creature() {
                        map_entry
                            .map_mut()
                            .with_creature_mut_like_cpp(target_guid, |c| {
                                c.unit_mut()
                                    .subsystems_mut()
                                    .motion
                                    .pause_current_movement_like_cpp(pause_timer_ms, slot, force)
                            })
                            .unwrap_or(false)
                    } else if target_guid.is_player() {
                        map_entry
                            .map_mut()
                            .get_typed_player_mut(target_guid)
                            .is_some_and(|p| {
                                p.unit_mut()
                                    .subsystems_mut()
                                    .motion
                                    .pause_current_movement_like_cpp(pause_timer_ms, slot, force)
                            })
                    } else {
                        false
                    };
                    if paused {
                        summary.state_mutations += 1;
                    }
                }
            }
            None
        }
        other => Some(other),
    }
}

fn lookup_equipment_like_cpp(
    store: Option<&CreatureEquipmentStoreLikeCpp>,
    npc_entry: u32,
    target_guid: ObjectGuid,
    equip_id: &mut i8,
) -> Option<CreatureEquipmentInfoLikeCpp> {
    store?
        .get_equipment_info_like_cpp(npc_entry, equip_id, |lo, hi| {
            let span = hi.saturating_sub(lo).saturating_add(1);
            if span == 0 {
                lo
            } else {
                let mix = (unix_now() as u64)
                    ^ (target_guid.counter() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    ^ u64::from(npc_entry);
                lo + (mix % u64::from(span)) as u32
            }
        })
        .copied()
}

/// C++ `SMART_ACTION_EQUIP` (`SmartScript.cpp:1523-1556`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_equip_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    entry: i8,
    mask: u32,
    slots: [u32; 3],
    target: &SmartTargetSpec,
    equipment_store: Option<&CreatureEquipmentStoreLikeCpp>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    for target_guid in resolve_unit_targets_like_cpp(guid, map_id, instance_id, target, recipients)
    {
        if !target_guid.is_creature() {
            continue;
        }
        let outcome = map_entry.map_mut().with_creature_mut_like_cpp(target_guid, |npc| {
            let mut items = [VisibleItemValues::default(); 3];
            let mut equip_id = entry;
            if equip_id != 0 {
                let Some(info) =
                    lookup_equipment_like_cpp(equipment_store, npc.entry(), target_guid, &mut equip_id)
                else {
                    // C++ SmartScript.cpp:1536 breaks the outer target loop on missing equipment.
                    return Err(());
                };
                npc.set_equipment_id_like_cpp(equip_id as u8);
                for i in 0..3 {
                    items[i] = VisibleItemValues {
                        item_id: info.items[i].item_id as i32,
                        item_appearance_mod_id: info.items[i].appearance_mod_id,
                        item_visual: info.items[i].item_visual,
                    };
                }
            } else {
                for i in 0..3 {
                    items[i].item_id = slots[i] as i32;
                }
            }
            for (i, item) in items.into_iter().enumerate() {
                if mask == 0 || (mask & (1 << i)) != 0 {
                    npc.unit_mut().set_virtual_item(i, Some(item));
                }
            }
            Ok(())
        });
        match outcome {
            Some(Ok(())) => summary.state_mutations += 1,
            Some(Err(())) => break,
            None => {}
        }
    }
}

/// C++ `SMART_ACTION_LOAD_EQUIPMENT` (`SmartScript.cpp:2227-2233`, `Creature::LoadEquipment`,
/// `Creature.cpp:1931-1952`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_load_equipment_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    id: i8,
    force: bool,
    target: &SmartTargetSpec,
    equipment_store: Option<&CreatureEquipmentStoreLikeCpp>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    for target_guid in resolve_unit_targets_like_cpp(guid, map_id, instance_id, target, recipients)
    {
        if !target_guid.is_creature() {
            continue;
        }
        let mutated = map_entry
            .map_mut()
            .with_creature_mut_like_cpp(target_guid, |npc| {
                let mut equip_id = id;
                if equip_id == 0 {
                    if !force {
                        return false;
                    }
                    for i in 0..3 {
                        npc.unit_mut().set_virtual_item(i, None);
                    }
                    npc.set_equipment_id_like_cpp(0);
                    return true;
                }
                let Some(info) = lookup_equipment_like_cpp(
                    equipment_store,
                    npc.entry(),
                    target_guid,
                    &mut equip_id,
                ) else {
                    return false;
                };
                npc.set_equipment_id_like_cpp(equip_id as u8);
                for (i, src) in info.items.into_iter().enumerate() {
                    npc.unit_mut().set_virtual_item(
                        i,
                        Some(VisibleItemValues {
                            item_id: src.item_id as i32,
                            item_appearance_mod_id: src.appearance_mod_id,
                            item_visual: src.item_visual,
                        }),
                    );
                }
                true
            })
            .unwrap_or(false);
        if mutated {
            summary.state_mutations += 1;
        }
    }
}
