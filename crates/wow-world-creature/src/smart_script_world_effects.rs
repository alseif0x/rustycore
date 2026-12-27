// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SmartAI visual, environment, phase, movement-state, respawn, and equipment
//! action executors split from `smart_script_go_and_world_actions.rs` (`L7` / `#48`).

use std::collections::BTreeMap;
use std::sync::OnceLock;

use wow_ai::{SmartActionOutput, SmartTargetSpec};
use wow_core::ObjectGuid;
use wow_data::{
    CreatureEquipmentInfoLikeCpp, CreatureEquipmentStoreLikeCpp, PhaseGroupStore, PhaseStore,
};
use wow_entities::{
    BASE_MOVE_SPEED, CreatureAiState, MovementGeneratorType, MovementSlot, VisibleItemValues,
};
use wow_map::{MapManager, SpawnObjectType};
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{OverrideLight, TriggerCinematic, TriggerMovie, Weather};
use wow_packet::packets::spell::PlaySpellVisualKit;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::PlayerCreatureTextRecipientLikeCpp;

use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_actions::broadcast_creature_packet_to_nearby_recipients;
use crate::smart_script_go_and_world_actions::{
    resolve_unit_targets_like_cpp, resolve_world_object_targets_like_cpp,
};
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptPendingCastLikeCpp,
    SmartScriptTickSummaryLikeCpp, SmartScriptTriggeredGameEventLikeCpp,
};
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
                        map_entry
                            .map()
                            .get_typed_creature(unit_guid)
                            .map(|c| c.position())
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
                            realm: false,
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
            apply_smart_phase_id_like_cpp(
                map_guard,
                map_id,
                instance_id,
                guid,
                phase_id,
                apply,
                &target,
                None,
                recipients,
                deliveries,
                summary,
            );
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
                            realm: false,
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
        SmartActionOutput::GameEventControl { start, event_id } => {
            if let Ok(id) = u16::try_from(event_id)
                && id != 0
            {
                summary.pending_game_event_controls.push((start, id));
                summary.state_mutations += 1;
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
    let targets = resolve_world_object_targets_like_cpp(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    );
    for target_guid in targets {
        if !target_guid.is_creature() {
            continue;
        }
        let outcome = map_entry
            .map_mut()
            .with_creature_mut_like_cpp(target_guid, |npc| {
                let mut items = [VisibleItemValues::default(); 3];
                let mut equip_id = entry;
                if equip_id != 0 {
                    let Some(info) = lookup_equipment_like_cpp(
                        equipment_store,
                        npc.entry(),
                        target_guid,
                        &mut equip_id,
                    ) else {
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
    let targets = resolve_world_object_targets_like_cpp(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    );
    for target_guid in targets {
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

/// C++ `SmartScriptMgr.h:1612, 1617`.
const SMARTCAST_INTERRUPT_PREVIOUS_LIKE_CPP: u32 = 0x01;
const SMARTCAST_AURA_NOT_PRESENT_LIKE_CPP: u32 = 0x20;

fn push_player_phase_shift_change_like_cpp(
    player_guid: ObjectGuid,
    phase_shift: &wow_entities::PhaseShift,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) {
    // C++ `PhasingHandler::UpdateVisibilityIfNeeded` (`PhasingHandler.cpp:686-701`) and
    // `Opcodes.cpp:1876`: send `SMSG_PHASE_SHIFT_CHANGE` (`0x2578`, `CONNECTION_TYPE_INSTANCE`)
    // only to the mutated player when its phase shift actually changed.
    if let Ok(pkt) =
        wow_world_core::phasing::phase_shift_change_for_player_like_cpp(player_guid, phase_shift)
    {
        push_packet_to_player(player_guid, pkt.to_bytes(), recipients, deliveries);
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_phase_mutation_to_targets_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    target: &SmartTargetSpec,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
    apply_to_obj: impl Fn(&mut wow_entities::WorldObject) -> bool,
) {
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let targets = resolve_world_object_targets_like_cpp(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    );
    let mut mutated = false;
    for target_guid in targets {
        let changed = if target_guid.is_creature() {
            map_entry
                .map_mut()
                .with_creature_mut_like_cpp(target_guid, |c| apply_to_obj(c.unit_mut().world_mut()))
                .unwrap_or(false)
        } else if target_guid.is_game_object() {
            map_entry
                .map_mut()
                .get_typed_game_object_mut(target_guid)
                .is_some_and(|go| apply_to_obj(go.world_mut()))
        } else if target_guid.is_player()
            && let Some(p) = map_entry.map_mut().get_typed_player_mut(target_guid)
        {
            let changed = apply_to_obj(p.unit_mut().world_mut());
            if changed {
                push_player_phase_shift_change_like_cpp(
                    target_guid,
                    p.unit().world().phase_shift(),
                    recipients,
                    deliveries,
                );
            }
            changed
        } else {
            false
        };
        mutated |= changed;
    }
    if mutated {
        summary.state_mutations += 1;
        summary.mark_visibility_dirty_like_cpp(map_id, instance_id);
    }
}

/// C++ `SMART_ACTION_SET_INGAME_PHASE_ID` (`44`, `SmartScript.cpp:1092-1102`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_phase_id_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    phase_id: u32,
    apply: bool,
    target: &SmartTargetSpec,
    phase_store: Option<&PhaseStore>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    static EMPTY_PHASE_STORE: OnceLock<PhaseStore> = OnceLock::new();
    let store = phase_store
        .unwrap_or_else(|| EMPTY_PHASE_STORE.get_or_init(|| PhaseStore::from_entries([])));
    apply_phase_mutation_to_targets_like_cpp(
        map_guard,
        map_id,
        instance_id,
        guid,
        target,
        recipients,
        deliveries,
        summary,
        |obj| {
            if apply {
                wow_world_core::phasing::add_object_phase_like_cpp(obj, store, phase_id, true)
                    .changed
            } else {
                wow_world_core::phasing::remove_phase_like_cpp(obj, phase_id, true).changed
            }
        },
    );
}

/// C++ `SMART_ACTION_SET_INGAME_PHASE_GROUP` (`16`, `SmartScript.cpp:1103-1113`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_phase_group_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    phase_group_id: u32,
    apply: bool,
    target: &SmartTargetSpec,
    phase_store: Option<&PhaseStore>,
    phase_group_store: Option<&PhaseGroupStore>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(group_store) = phase_group_store else {
        return;
    };
    if phase_group_id == 0 || (apply && phase_store.is_none()) {
        return;
    }
    apply_phase_mutation_to_targets_like_cpp(
        map_guard,
        map_id,
        instance_id,
        guid,
        target,
        recipients,
        deliveries,
        summary,
        |obj| {
            if apply {
                let Some(p_store) = phase_store else {
                    return false;
                };
                wow_world_core::phasing::add_object_phase_group_like_cpp(
                    obj,
                    p_store,
                    group_store,
                    phase_group_id,
                    true,
                )
                .is_some_and(|u| u.changed)
            } else {
                wow_world_core::phasing::remove_phase_group_like_cpp(
                    obj,
                    group_store,
                    phase_group_id,
                    true,
                )
                .is_some_and(|u| u.changed)
            }
        },
    );
}

/// C++ `SMART_ACTION_START_CLOSEST_WAYPOINT` (`113`, `SmartScript.cpp:2051-2090`).
/// Preserves C++'s outer `distanceToClosest`/`closest` accumulator across `targets`,
/// 3D `GetDistance` (`(exact_dist - combat_reach).max(0.0)`), and strict `<` tie-breaking.
/// Matches `SmartAI::StartPath` (`SmartAI.cpp:48-75`), which starts `MovePath(path, true)`
/// without forwarding `nodeId` to `WaypointMovementGenerator`.
#[allow(clippy::too_many_arguments)]
/// C++ `Map::ScriptsProcess` `SCRIPT_COMMAND_LOAD_PATH` (`MapScripts.cpp:748-757`):
/// validates `path_id` against `catalogs.waypoint_paths` and initializes the creature's
/// `WaypointMovementGenerator` (`is_repeatable` from `LoadPath.IsRepeatable`).
pub fn load_creature_waypoint_path_like_cpp(
    catalogs: &crate::CreatureTextCatalogsLikeCpp,
    creature: &mut wow_entities::Creature,
    path_id: u32,
    repeatable: bool,
) -> bool {
    let Some(path) = catalogs
        .waypoint_paths
        .as_deref()
        .and_then(|paths| paths.get(&path_id))
    else {
        return false;
    };
    let mut generator =
        wow_movement::WaypointMovementGenerator::from_db_path_id(path_id, repeatable);
    let action = generator.initialize_like_cpp(true, path_id, Some(path.clone()));
    if action == wow_movement::WaypointMovementAction::StopMoving {
        creature.unit_mut().subsystems_mut().motion.stop_moving();
        creature.set_ai_state(CreatureAiState::WalkingWaypoint);
    }
    creature.load_path_like_cpp(path_id);
    creature.set_default_movement_type_runtime_like_cpp(MovementGeneratorType::Waypoint);
    creature.runtime_like_cpp_mut().active_waypoint_generator = Some(generator);
    creature.sync_runtime_motion_master_like_cpp();
    true
}

pub(crate) fn apply_smart_start_closest_waypoint_like_cpp(
    map_guard: &mut MapManager,
    state: &CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    path_ids: [u32; 7],
    target: &SmartTargetSpec,
    waypoint_paths: Option<&BTreeMap<u32, wow_movement::WaypointPath>>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    let Some(paths) = waypoint_paths else {
        return;
    };
    let candidates: Vec<u32> = path_ids.into_iter().filter(|&id| id != 0).collect();
    if candidates.is_empty() {
        return;
    }
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let mut distance_to_closest = f32::MAX;
    let mut closest: Option<(u32, u32)> = None;
    for target_guid in resolve_world_object_targets_like_cpp(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    ) {
        if !target_guid.is_creature() || state.get(map_id, instance_id, target_guid).is_none() {
            continue;
        }
        let Some((pos, reach)) = map_entry
            .map()
            .get_typed_creature(target_guid)
            .map(|c| (c.position(), c.unit().data().combat_reach))
        else {
            continue;
        };
        for &path_id in &candidates {
            let Some(path) = paths.get(&path_id) else {
                continue;
            };
            for node in &path.nodes {
                let dx = pos.x - node.position.x;
                let dy = pos.y - node.position.y;
                let dz = pos.z - node.position.z;
                let dist = ((dx * dx + dy * dy + dz * dz).sqrt() - reach).max(0.0);
                if dist < distance_to_closest {
                    distance_to_closest = dist;
                    closest = Some((path_id, node.id));
                }
            }
        }
        if let Some((path_id, _node_id)) = closest
            && map_entry
                .map_mut()
                .with_creature_mut_like_cpp(target_guid, |c| {
                    c.load_path_like_cpp(path_id);
                    c.set_default_movement_type_runtime_like_cpp(MovementGeneratorType::Waypoint);
                    c.runtime_like_cpp_mut().active_waypoint_generator = None;
                    if c.state() == CreatureAiState::WalkingWaypoint {
                        c.set_ai_state(CreatureAiState::Idle);
                    }
                    c.sync_runtime_motion_master_like_cpp();
                    true
                })
                .unwrap_or(false)
        {
            summary.state_mutations += 1;
        }
    }
}

fn unit_has_aura_spell_like_cpp(unit: &wow_entities::Unit, spell_id: u32) -> bool {
    let auras = &unit.subsystems().auras;
    auras.has_aura_spell_like_cpp(spell_id)
        || auras
            .runtime_applications_like_cpp()
            .values()
            .any(|a| a.spell_id == spell_id as i32)
}

/// C++ `SMART_ACTION_CROSS_CAST` (`86`, `SmartScript.cpp:1671-1705`).
/// Boundary: `execute_smart_pending_casts_like_cpp` currently resolves creature casters only.
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_cross_cast_like_cpp(
    map_guard: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    spell_id: u32,
    cast_flags: u32,
    caster_target: &SmartTargetSpec,
    target: &SmartTargetSpec,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    if spell_id == 0 {
        return;
    }
    let targets = resolve_unit_targets_like_cpp(guid, map_id, instance_id, target, recipients);
    if targets.is_empty() {
        return;
    }
    let casters =
        resolve_unit_targets_like_cpp(guid, map_id, instance_id, caster_target, recipients);
    let Some(map_entry) = map_guard.find_map_mut(u32::from(map_id), instance_id) else {
        return;
    };
    let require_absent = (cast_flags & SMARTCAST_AURA_NOT_PRESENT_LIKE_CPP) != 0;
    let interrupt_prev = (cast_flags & SMARTCAST_INTERRUPT_PREVIOUS_LIKE_CPP) != 0;
    for caster_guid in casters {
        let valid_unit_caster = (caster_guid.is_creature()
            && map_entry.map().get_typed_creature(caster_guid).is_some())
            || (caster_guid.is_player() && map_entry.map().get_typed_player(caster_guid).is_some());
        if !valid_unit_caster {
            continue;
        }
        let mut interrupted = false;
        for &target_guid in &targets {
            if require_absent {
                let already_has = if target_guid.is_creature() {
                    map_entry
                        .map()
                        .get_typed_creature(target_guid)
                        .is_some_and(|c| unit_has_aura_spell_like_cpp(c.unit(), spell_id))
                } else if target_guid.is_player() {
                    map_entry
                        .map()
                        .get_typed_player(target_guid)
                        .is_some_and(|p| unit_has_aura_spell_like_cpp(p.unit(), spell_id))
                } else {
                    false
                };
                if already_has {
                    continue;
                }
            }
            if interrupt_prev && !interrupted {
                if caster_guid.is_creature() {
                    let _ = map_entry
                        .map_mut()
                        .with_creature_mut_like_cpp(caster_guid, |c| {
                            c.unit_mut().interrupt_non_melee_spells(None, false, false);
                        });
                } else if caster_guid.is_player()
                    && let Some(p) = map_entry.map_mut().get_typed_player_mut(caster_guid)
                {
                    p.unit_mut().interrupt_non_melee_spells(None, false, false);
                }
                interrupted = true;
            }
            summary.pending_casts.push(SmartScriptPendingCastLikeCpp {
                map_id,
                instance_id,
                caster_guid,
                spell_id,
                cast_flags,
                self_cast: caster_guid == target_guid,
                invoker_cast: caster_guid != target_guid,
                invoker_guid: Some(target_guid),
            });
            summary.state_mutations += 1;
        }
    }
}

/// C++ `SMART_ACTION_TRIGGER_GAME_EVENT` (`150`, `SmartScript.cpp:2497-2509`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_smart_trigger_game_event_like_cpp(
    map_guard: &MapManager,
    map_id: u16,
    instance_id: u32,
    guid: ObjectGuid,
    event_id: u32,
    use_sai_target_as_source: bool,
    target: &SmartTargetSpec,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    summary: &mut SmartScriptTickSummaryLikeCpp,
) {
    if event_id == 0 {
        return;
    }
    let Some(map_entry) = map_guard.find_map(u32::from(map_id), instance_id) else {
        return;
    };
    let targets = resolve_world_object_targets_like_cpp(
        map_entry.map(),
        guid,
        map_id,
        instance_id,
        target,
        recipients,
    );
    for target_guid in targets {
        let (source_guid, target_guid) = if use_sai_target_as_source {
            (Some(target_guid), Some(guid))
        } else {
            (Some(guid), Some(target_guid))
        };
        summary
            .triggered_game_events
            .push(SmartScriptTriggeredGameEventLikeCpp {
                map_id,
                instance_id,
                event_id,
                source_guid,
                target_guid,
            });
        summary.state_mutations += 1;
    }
}
