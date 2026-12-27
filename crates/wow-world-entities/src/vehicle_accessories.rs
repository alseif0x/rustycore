// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live WotLK 3.4.3 `Vehicle::InstallAllAccessories`, `Vehicle::RelocatePassengers`,
//! `Vehicle::ApplyAllImmunities`, `Vehicle::Reset`, NPC-flag synchronization,
//! flying-exit `VEHICLE_SPELL_PARACHUTE` (`45472`), and `UNIT_MASK_ACCESSORY`
//! minion teardown (`Vehicle.cpp:52-57, 85-97, 138-215, 381-405, 507-578, 825-949`,
//! Wave P2.228 / `#48`).

use std::collections::HashSet;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Instant;

use wow_constants::movement::MovementFlag;
use wow_constants::unit::NPCFlags1;
use wow_constants::vehicle::VehicleSpell;
use wow_constants::{TempSummonType, UnitFlags, UnitState};
use wow_core::{ObjectGuid, Position};
use wow_data::VehicleAccessoryStoreLikeCpp;
use wow_entities::{
    AuraApplicationLikeCpp, Creature, MapObjectRecord, Player, UNIT_MASK_ACCESSORY,
    VehicleAccessory, VehicleImmunityPlan, VehicleStatus, calculate_passenger_position,
    vehicle_accessory_install_plan_like_cpp, vehicle_immunity_plan_like_cpp,
};
use wow_map::ManagedMapInnerLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::misc::{AuraDataInfoLikeCpp, AuraInfoLikeCpp, AuraUpdate};
use wow_world_core::session::SessionCore;

use crate::charm_possess_runtime::{
    CharmTransitionOutcomeLikeCpp, deliver_charm_transition_packets_from_core_like_cpp,
    remove_charmed_by_on_map_like_cpp,
};
use crate::vehicle_runtime::{
    enter_vehicle_on_map_like_cpp, exit_vehicle_on_map_like_cpp,
    uninstall_vehicle_and_eject_all_on_map_like_cpp, vehicle_kit_mut_on_map,
    vehicle_kit_ref_on_map,
};

/// Non-colliding GUID counter range for runtime vehicle accessory summons.
static VEHICLE_ACCESSORY_COUNTER: AtomicI64 = AtomicI64::new(0x4800_0000);

fn next_vehicle_accessory_low_guid() -> i64 {
    VEHICLE_ACCESSORY_COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Outcome of [`install_all_vehicle_accessories_on_map_like_cpp`].
#[derive(Debug, Clone, Default)]
pub struct VehicleAccessoryInstallOutcomeLikeCpp {
    pub spawned_accessories: Vec<(i8, ObjectGuid)>,
    pub transitions: CharmTransitionOutcomeLikeCpp,
}

/// Outcome of [`reset_creature_vehicle_on_map_like_cpp`].
#[derive(Debug, Clone, Default)]
pub struct VehicleResetExecutionOutcomeLikeCpp {
    pub immunity_plan: VehicleImmunityPlan,
    pub accessory_install: VehicleAccessoryInstallOutcomeLikeCpp,
}

/// C++ `Vehicle::Vehicle` (`Vehicle.cpp:52-56`), `Vehicle::RemovePassenger` (`507-508`),
/// and `VehicleJoinEvent::Execute` (`825-836`): toggle `UNIT_NPC_FLAG_PLAYER_VEHICLE`
/// (on players) or `UNIT_NPC_FLAG_SPELLCLICK` (on creatures) from `usable_seat_num`.
pub fn sync_vehicle_npc_flags_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
) {
    let Some(has_usable) =
        vehicle_kit_ref_on_map(map, vehicle_guid).map(|kit| kit.usable_seat_num() > 0)
    else {
        return;
    };
    if vehicle_guid.is_player() {
        if let Some(player) = map.get_typed_player_mut(vehicle_guid) {
            let mut flags = player.unit().npc_flags_like_cpp()[0];
            if has_usable {
                flags |= NPCFlags1::PLAYER_VEHICLE.bits();
            } else {
                flags &= !NPCFlags1::PLAYER_VEHICLE.bits();
            }
            player.unit_mut().set_npc_flags_like_cpp(flags);
        }
    } else if vehicle_guid.is_creature_or_vehicle()
        && let Some(creature) = map.get_typed_creature_mut(vehicle_guid)
    {
        let mut flags = creature.npc_flags();
        if has_usable {
            flags |= NPCFlags1::SPELL_CLICK.bits();
        } else {
            flags &= !NPCFlags1::SPELL_CLICK.bits();
        }
        creature.set_npc_flags_runtime_like_cpp(flags);
    }
}

/// C++ `Vehicle::ApplyAllImmunities` (`Vehicle.cpp:161-215`): apply knockback,
/// non-boss mechanical heal/dispel/shield/stat, stationary BG cannon root/slow
/// (`160, 244, 452, 510, 543`), and salvaged Ulduar vehicle (`335, 336, 338`)
/// immunities onto `vehicle_guid`.
pub fn apply_vehicle_immunities_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
    is_mechanical_creature: bool,
    is_world_boss: bool,
) -> Option<VehicleImmunityPlan> {
    let vehicle_id = vehicle_kit_ref_on_map(map, vehicle_guid)?.vehicle_id();
    let plan = vehicle_immunity_plan_like_cpp(vehicle_id, is_mechanical_creature, is_world_boss);
    if vehicle_guid.is_creature_or_vehicle() {
        let creature = map.get_typed_creature_mut(vehicle_guid)?;
        let unit = creature.unit_mut();
        unit.subsystems_mut()
            .vehicle
            .apply_vehicle_immunity_plan_like_cpp(&plan);
        if plan.root {
            unit.add_unit_state(UnitState::ROOT.bits());
            let mov = unit.movement_flags_like_cpp() | MovementFlag::ROOT;
            unit.set_movement_flags_like_cpp(mov);
            creature.set_movement_flags_runtime_like_cpp(mov);
        }
    } else if vehicle_guid.is_player() {
        let player = map.get_typed_player_mut(vehicle_guid)?;
        let unit = player.unit_mut();
        unit.subsystems_mut()
            .vehicle
            .apply_vehicle_immunity_plan_like_cpp(&plan);
        if plan.root {
            unit.add_unit_state(UnitState::ROOT.bits());
            let mov = unit.movement_flags_like_cpp() | MovementFlag::ROOT;
            unit.set_movement_flags_like_cpp(mov);
        }
    } else {
        return None;
    }
    Some(plan)
}

/// C++ `Vehicle.cpp:948-949` / minion accessory teardown: if `passenger_guid` is a
/// creature carrying `UNIT_MASK_ACCESSORY`, remove it from `map`.
pub fn despawn_vehicle_accessory_if_minion_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
) -> bool {
    if !passenger_guid.is_creature_or_vehicle() {
        return false;
    }
    let is_accessory = map
        .get_typed_creature(passenger_guid)
        .is_some_and(|c| c.has_unit_type_mask_like_cpp(UNIT_MASK_ACCESSORY));
    if !is_accessory {
        return false;
    }
    map.remove_from_map_like_cpp(passenger_guid, true).is_ok()
}

/// C++ `Vehicle::RemovePassenger` (`Vehicle.cpp:532-533`): when a flying passenger
/// exits a vehicle, cast `VEHICLE_SPELL_PARACHUTE` (`45472`), applying a visible
/// slow-fall aura and returning serialized `SMSG_AURA_UPDATE` bytes.
pub fn apply_vehicle_parachute_on_exit_like_cpp(
    player: &mut Player,
    vehicle_guid: ObjectGuid,
) -> Option<Vec<u8>> {
    const PARACHUTE_DURATION_MS: i32 = 20_000;
    const PARACHUTE_AURA_FLAGS: u16 = 0x001D; // POSITIVE | EFF_INDEX_0 | DURATION | SCALABLE

    let parachute_id = VehicleSpell::Parachute as i32;
    let player_guid = player.unit().world().object().guid();
    {
        let unit = player.unit_mut();
        let mov = unit.movement_flags_like_cpp() | MovementFlag::FALLING_SLOW;
        unit.set_movement_flags_like_cpp(mov);
    }

    let slot = {
        let apps = player
            .unit()
            .subsystems()
            .auras
            .runtime_applications_like_cpp();
        apps.iter()
            .find_map(|(&s, a)| (a.spell_id == parachute_id).then_some(s))
            .or_else(|| (0u8..255).find(|s| !apps.contains_key(s)))?
    };
    player.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
        spell_id: parachute_id,
        difficulty_id: 0,
        caster_guid: vehicle_guid,
        slot,
        duration_total: PARACHUTE_DURATION_MS,
        duration_remaining: PARACHUTE_DURATION_MS,
        stack_count: 1,
        aura_flags: u32::from(PARACHUTE_AURA_FLAGS),
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    });

    let pkt = AuraUpdate {
        unit_guid: player_guid,
        update_all: false,
        auras: vec![AuraInfoLikeCpp {
            slot,
            aura_data: Some(AuraDataInfoLikeCpp {
                cast_id: ObjectGuid::EMPTY,
                spell_id: parachute_id,
                spell_visual_id: 0,
                flags: PARACHUTE_AURA_FLAGS,
                active_flags: 1,
                caster_guid: vehicle_guid,
                cast_level: 1,
                applications: 1,
                duration_ms: Some(PARACHUTE_DURATION_MS),
                remaining_ms: Some(PARACHUTE_DURATION_MS),
                points: vec![],
            }),
        }],
    };
    Some(pkt.to_bytes())
}

/// C++ `Vehicle::InstallAllAccessories(bool evading)` + `Vehicle::InstallAccessory`
/// (`Vehicle.cpp:85-97, 381-405`): summons each configured accessory creature on `map`,
/// marks `UNIT_MASK_ACCESSORY` when `is_minion`, and boards it onto `accessory.seat_id`.
/// On boarding failure (`VehicleJoinEvent::Abort`, `Vehicle.cpp:948-949`), despawns the
/// newly summoned minion creature.
#[allow(clippy::too_many_arguments)]
pub fn install_all_vehicle_accessories_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
    evading: bool,
    accessories: &[VehicleAccessory],
    realm_id: u16,
    map_id: u16,
    instance_id: u32,
    spell_store: Option<&wow_data::SpellStore>,
) -> VehicleAccessoryInstallOutcomeLikeCpp {
    let mut out = VehicleAccessoryInstallOutcomeLikeCpp::default();
    let Some((base_type_id, status)) =
        vehicle_kit_ref_on_map(map, vehicle_guid).map(|kit| (kit.base_type_id(), kit.status()))
    else {
        return out;
    };
    if status == VehicleStatus::Uninstalling {
        return out;
    }

    let plan = vehicle_accessory_install_plan_like_cpp(base_type_id, evading, accessories);
    if plan.remove_all_passengers {
        let existing: Vec<ObjectGuid> = vehicle_kit_ref_on_map(map, vehicle_guid)
            .map(|kit| {
                kit.seats()
                    .values()
                    .filter_map(|s| (!s.passenger.guid.is_empty()).then_some(s.passenger.guid))
                    .collect()
            })
            .unwrap_or_default();
        for passenger in existing {
            if let Some(exit_out) = exit_vehicle_on_map_like_cpp(map, passenger, None) {
                out.transitions.extend_from_like_cpp(exit_out);
            }
        }
    }

    let (base_pos, base_faction) = if vehicle_guid.is_player() {
        let Some(p) = map.get_typed_player(vehicle_guid) else {
            return out;
        };
        (
            p.unit().world().position(),
            p.unit().data().faction_template.max(0) as u32,
        )
    } else if vehicle_guid.is_creature_or_vehicle() {
        let Some(c) = map.get_typed_creature(vehicle_guid) else {
            return out;
        };
        (c.position(), c.faction())
    } else {
        return out;
    };

    for acc in plan.accessories {
        // When evading (`Reset(true)`), skip reinstalling a seat that already holds a live
        // accessory of the exact same entry (makes periodic/evade reset idempotent).
        if evading {
            let already_seated = vehicle_kit_ref_on_map(map, vehicle_guid)
                .and_then(|kit| kit.passenger(acc.seat_id))
                .and_then(|p_guid| map.get_typed_creature(p_guid))
                .is_some_and(|c| c.is_alive() && c.entry() == acc.accessory_entry);
            if already_seated {
                continue;
            }
        }

        let low = next_vehicle_accessory_low_guid();
        let acc_guid =
            ObjectGuid::create_creature_like_cpp(realm_id, map_id, acc.accessory_entry, low);
        let mut creature = Creature::new(false);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(acc_guid);
        creature
            .unit_mut()
            .world_mut()
            .object_mut()
            .set_entry(acc.accessory_entry);
        if creature
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .is_err()
        {
            continue;
        }
        creature.unit_mut().world_mut().relocate(base_pos);
        creature.set_ai_home_position(base_pos);
        if base_faction != 0 {
            creature.set_faction(base_faction);
        }
        creature.unit_mut().set_max_health(1_000);
        creature.unit_mut().set_health(1_000);
        if acc.is_minion {
            creature.add_unit_type_mask_like_cpp(UNIT_MASK_ACCESSORY);
        }
        let summon_type = match acc.summoned_type {
            1 => TempSummonType::TimedOrDeadDespawn,
            2 => TempSummonType::TimedOrCorpseDespawn,
            3 => TempSummonType::TimedDespawn,
            4 => TempSummonType::TimedDespawnOutOfCombat,
            5 => TempSummonType::CorpseDespawn,
            7 => TempSummonType::DeadDespawn,
            8 => TempSummonType::ManualDespawn,
            _ => TempSummonType::CorpseTimedDespawn,
        };
        creature.init_temp_summon_like_cpp(summon_type, acc.summon_time_ms, vehicle_guid);
        let Ok(record) = MapObjectRecord::new_creature(creature) else {
            continue;
        };
        if map.add_map_object_record_to_map_like_cpp(record).is_err() {
            continue;
        }

        if let Some((seat, join_out)) =
            enter_vehicle_on_map_like_cpp(map, acc_guid, vehicle_guid, acc.seat_id, spell_store)
        {
            out.spawned_accessories.push((seat, acc_guid));
            out.transitions.extend_from_like_cpp(join_out);
        } else {
            // C++ `VehicleJoinEvent::Abort` (`Vehicle.cpp:948-949`): unsummon failed minion.
            let _ = map.remove_from_map_like_cpp(acc_guid, true);
        }
    }

    sync_vehicle_npc_flags_on_map_like_cpp(map, vehicle_guid);
    out
}

/// C++ `Vehicle::Reset(bool evading)` (`Vehicle.cpp:138-150`): applies all vehicle
/// immunities and, when the creature is alive, installs accessories (`!evading || is_minion`).
#[allow(clippy::too_many_arguments)]
pub fn reset_creature_vehicle_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
    evading: bool,
    realm_id: u16,
    map_id: u16,
    instance_id: u32,
    spell_store: Option<&wow_data::SpellStore>,
) -> Option<VehicleResetExecutionOutcomeLikeCpp> {
    if !vehicle_guid.is_creature_or_vehicle() {
        return None;
    }
    let (is_alive, is_mechanical, is_world_boss, accessories) = {
        let creature = map.get_typed_creature(vehicle_guid)?;
        if creature
            .unit()
            .subsystems()
            .vehicle
            .kit
            .as_ref()
            .and_then(|k| k.vehicle.as_ref())
            .is_none()
        {
            return None;
        }
        let ctx = creature.add_to_world_vehicle_reset_context_like_cpp();
        (
            creature.is_alive(),
            ctx.is_some_and(|c| c.is_mechanical_creature),
            ctx.is_some_and(|c| c.is_world_boss),
            ctx.map(|c| c.accessories.clone()).unwrap_or_default(),
        )
    };
    let immunity_plan =
        apply_vehicle_immunities_on_map_like_cpp(map, vehicle_guid, is_mechanical, is_world_boss)?;
    sync_vehicle_npc_flags_on_map_like_cpp(map, vehicle_guid);
    let accessory_install = if is_alive {
        install_all_vehicle_accessories_on_map_like_cpp(
            map,
            vehicle_guid,
            evading,
            &accessories,
            realm_id,
            map_id,
            instance_id,
            spell_store,
        )
    } else {
        VehicleAccessoryInstallOutcomeLikeCpp::default()
    };
    Some(VehicleResetExecutionOutcomeLikeCpp {
        immunity_plan,
        accessory_install,
    })
}

/// Install accessories onto a player's multi-passenger mount vehicle kit right after
/// `CreateVehicleKit` (`SpellAuraEffects.cpp`, `Vehicle.cpp:85-97`).
pub fn install_player_mount_accessories_from_core_like_cpp(
    core: &SessionCore,
    spell_store: Option<&wow_data::SpellStore>,
    vehicle_accessory_store: Option<&VehicleAccessoryStoreLikeCpp>,
    creature_entry: u32,
) -> Vec<(i8, ObjectGuid)> {
    let Some(player_guid) = core.player_guid() else {
        return Vec::new();
    };
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return Vec::new();
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return Vec::new();
    };
    let accessories = vehicle_accessory_store
        .and_then(|s| s.accessories_for_vehicle_like_cpp(None, creature_entry))
        .map(<[VehicleAccessory]>::to_vec)
        .unwrap_or_default();
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return Vec::new();
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return Vec::new();
        };
        let map = managed.map_mut();
        sync_vehicle_npc_flags_on_map_like_cpp(map, player_guid);
        let _ = apply_vehicle_immunities_on_map_like_cpp(map, player_guid, false, false);
        if accessories.is_empty() {
            return Vec::new();
        }
        install_all_vehicle_accessories_on_map_like_cpp(
            map,
            player_guid,
            false,
            &accessories,
            player_guid.realm_id(),
            map_key.map_id as u16,
            map_key.instance_id,
            spell_store,
        )
    };
    deliver_charm_transition_packets_from_core_like_cpp(core, &outcome.transitions);
    outcome.spawned_accessories
}

/// C++ `Vehicle::RelocatePassengers()` (`Vehicle.cpp:554-578`): computes each seated
/// passenger's new world position from `new_vehicle_pos` + its transport offset, relocates
/// every seated `Player`/`Creature`/`Pet` on `map`, and recurses for nested vehicles.
pub fn relocate_vehicle_passengers_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
    new_vehicle_pos: Position,
) -> Vec<(ObjectGuid, Position)> {
    let mut visited = HashSet::new();
    let mut relocated = Vec::new();
    relocate_vehicle_passengers_recursive(
        map,
        vehicle_guid,
        new_vehicle_pos,
        &mut visited,
        &mut relocated,
    );
    relocated
}

fn relocate_vehicle_passengers_recursive(
    map: &mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
    new_vehicle_pos: Position,
    visited: &mut HashSet<ObjectGuid>,
    relocated: &mut Vec<(ObjectGuid, Position)>,
) {
    if !visited.insert(vehicle_guid) {
        return;
    }
    let seat_entries: Vec<(ObjectGuid, Position)> = {
        let Some(kit) = vehicle_kit_mut_on_map(map, vehicle_guid) else {
            return;
        };
        kit.set_base_position(new_vehicle_pos);
        kit.seats()
            .values()
            .filter_map(|seat| {
                let p_guid = seat.passenger.guid;
                if p_guid.is_empty() {
                    return None;
                }
                let default_offset = Position::new(
                    seat.seat_info.attachment_offset.x,
                    seat.seat_info.attachment_offset.y,
                    seat.seat_info.attachment_offset.z,
                    seat.seat_addon.seat_orientation_offset,
                );
                Some((p_guid, default_offset))
            })
            .collect()
    };
    if seat_entries.is_empty() {
        return;
    }

    let mut offsets = Vec::with_capacity(seat_entries.len());
    for (p_guid, default_offset) in seat_entries {
        let transport_offset = if p_guid.is_player() {
            map.get_typed_player(p_guid)
                .and_then(|p| p.gameplay_state().transport.as_ref())
                .map(|t| Position::new(t.x, t.y, t.z, t.orientation))
                .unwrap_or(default_offset)
        } else {
            default_offset
        };
        offsets.push((
            p_guid,
            calculate_passenger_position(transport_offset, new_vehicle_pos),
        ));
    }

    for (p_guid, target_pos) in offsets {
        if p_guid.is_player() {
            if let Some(player) = map.get_typed_player_mut(p_guid) {
                player.unit_mut().world_mut().relocate(target_pos);
                relocated.push((p_guid, target_pos));
            }
        } else if p_guid.is_creature_or_vehicle() {
            if let Some(creature) = map.get_typed_creature_mut(p_guid) {
                creature.set_ai_position(target_pos);
                relocated.push((p_guid, target_pos));
            }
        } else if p_guid.is_pet()
            && let Some(pet) = map.get_typed_pet_mut(p_guid)
        {
            pet.creature_mut().set_ai_position(target_pos);
            relocated.push((p_guid, target_pos));
        }
        if vehicle_kit_ref_on_map(map, p_guid).is_some() {
            relocate_vehicle_passengers_recursive(map, p_guid, target_pos, visited, relocated);
        }
    }
}

/// Lock-scoped `Vehicle::RelocatePassengers()` wrapper callable from player/mover movement
/// handlers: relocates seated passengers on the canonical map and returns the relocated
/// `(passenger_guid, new_position)` pairs so callers can sync `PlayerRegistry` strictly
/// outside the `MapManager` lock.
pub fn relocate_vehicle_passengers_from_core_like_cpp(
    core: &SessionCore,
    vehicle_guid: ObjectGuid,
    new_vehicle_pos: Position,
) -> Vec<(ObjectGuid, Position)> {
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return Vec::new();
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return Vec::new();
    };
    let Ok(mut guard) = manager.lock() else {
        return Vec::new();
    };
    let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
        return Vec::new();
    };
    relocate_vehicle_passengers_on_map_like_cpp(managed.map_mut(), vehicle_guid, new_vehicle_pos)
}

/// C++ `VehicleHandler.cpp:92`: copy validated `vehicle_base->m_movementInfo = status` onto
/// the canonical vehicle base unit and relocate all seated passengers.
pub fn update_vehicle_base_movement_and_relocate_from_core_like_cpp(
    core: &SessionCore,
    vehicle_base_guid: ObjectGuid,
    position: Position,
    movement_flags: MovementFlag,
    movement_time: u32,
) -> Option<Vec<(ObjectGuid, Position)>> {
    let map_key = core.current_canonical_player_map_key_like_cpp()?;
    let manager = core.canonical_map_manager.as_ref().cloned()?;
    let Ok(mut guard) = manager.lock() else {
        return None;
    };
    let managed = guard.find_map_mut(map_key.map_id, map_key.instance_id)?;
    let map = managed.map_mut();
    if vehicle_base_guid.is_creature_or_vehicle() {
        let c = map.get_typed_creature_mut(vehicle_base_guid)?;
        c.set_ai_position(position);
        c.unit_mut().set_movement_time_like_cpp(movement_time);
        c.unit_mut().set_movement_flags_like_cpp(movement_flags);
        c.set_movement_flags_runtime_like_cpp(movement_flags);
    } else if vehicle_base_guid.is_player() {
        let p = map.get_typed_player_mut(vehicle_base_guid)?;
        p.unit_mut().world_mut().relocate(position);
        p.unit_mut().set_movement_time_like_cpp(movement_time);
        p.unit_mut().set_movement_flags_like_cpp(movement_flags);
    } else {
        return None;
    }
    Some(relocate_vehicle_passengers_on_map_like_cpp(
        map,
        vehicle_base_guid,
        position,
    ))
}

/// Eject all seated passengers (despawning `UNIT_MASK_ACCESSORY` minions) and uninstall
/// `vehicle_guid`'s kit (e.g. on vehicle creature death/despawn or mount dismount).
pub fn uninstall_vehicle_and_eject_all_from_core_like_cpp(
    core: &SessionCore,
    vehicle_guid: ObjectGuid,
) {
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return;
    };
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return;
        };
        uninstall_vehicle_and_eject_all_on_map_like_cpp(managed.map_mut(), vehicle_guid)
    };
    deliver_charm_transition_packets_from_core_like_cpp(core, &outcome);
}

/// Single canonical cleanup for a player's active vehicle ride, owned multi-passenger
/// mount kit, outgoing charm/possess, and incoming charm/possess — called on player
/// native death (`player_death.rs`) and player logout (`session_lifecycle/cleanup.rs`).
pub fn cleanup_player_vehicles_and_charms_from_core_like_cpp(core: &SessionCore) {
    let Some(player_guid) = core.player_guid() else {
        return;
    };
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return;
    };
    let combined = {
        let Ok(mut guard) = manager.lock() else {
            return;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return;
        };
        let map = managed.map_mut();
        let mut combined = CharmTransitionOutcomeLikeCpp::default();

        // 1. Exit any ridden vehicle (also releases `CharmType::Vehicle`).
        if let Some(out) = exit_vehicle_on_map_like_cpp(map, player_guid, None) {
            combined.extend_from_like_cpp(out);
        }

        // 2. Uninstall player's own multi-passenger mount vehicle kit, ejecting all passengers.
        let has_own_kit = map
            .get_typed_player(player_guid)
            .is_some_and(|p| p.unit().subsystems().vehicle.kit.is_some());
        if has_own_kit {
            let out = uninstall_vehicle_and_eject_all_on_map_like_cpp(map, player_guid);
            combined.extend_from_like_cpp(out);
        }

        // 3. Release any unit charmed/possessed by this player (excluding own permanent pet).
        let (charmed_guid, charmer_guid) =
            map.get_typed_player(player_guid).map_or((None, None), |p| {
                let ctrl = &p.unit().subsystems().control;
                (ctrl.charmed_guid, ctrl.charmer_guid)
            });
        if let Some(charmed) = charmed_guid
            && let Some(out) = remove_charmed_by_on_map_like_cpp(map, charmed, Some(player_guid))
        {
            combined.extend_from_like_cpp(out);
        }
        if let Some(p) = map.get_typed_player_mut(player_guid) {
            let ctrl = &mut p.unit_mut().subsystems_mut().control;
            ctrl.charmed_guid = None;
            if let Some(charmed) = charmed_guid {
                ctrl.controlled_guids.remove(&charmed);
            }
            let f = p.unit().unit_flags_like_cpp();
            p.unit_mut()
                .set_unit_flags_like_cpp(f & !UnitFlags::REMOVE_CLIENT_CONTROL);
        }

        // 4. Release any incoming charm/possess on this player.
        if charmer_guid.is_some()
            && let Some(out) = remove_charmed_by_on_map_like_cpp(map, player_guid, None)
        {
            combined.extend_from_like_cpp(out);
        }

        combined
    };

    deliver_charm_transition_packets_from_core_like_cpp(core, &combined);
}

/// C++ `Player::VehicleSpellInitialize` (`Player.cpp:21286-21307`): filter vehicle
/// creature spells through `CONDITION_SOURCE_TYPE_VEHICLE_SPELL` and self-apply any
/// passing passive spells onto `vehicle_guid`.
pub(crate) fn filter_and_apply_vehicle_spells_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    player_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
    creature_spells: [u32; 8],
    spell_store: Option<&wow_data::SpellStore>,
) -> [u32; 8] {
    let mut filtered = creature_spells;
    let mut passive_to_apply: Vec<u32> = Vec::new();
    if vehicle_guid.is_creature_or_vehicle()
        && let (Some(player), Some(vehicle)) = (
            map.get_typed_player(player_guid),
            map.get_typed_creature(vehicle_guid),
        )
    {
        let veh_entry = vehicle.entry();
        let cond_ctx = wow_world_core::session::FullPlayerConditionContextLikeCpp::default();
        for spell_slot in &mut filtered {
            let sid = *spell_slot;
            if sid == 0 {
                continue;
            }
            if !wow_world_core::session::evaluate_vehicle_spell_conditions_for_player_like_cpp(
                None, veh_entry, sid, player, vehicle, &cond_ctx,
            ) {
                *spell_slot = 0;
                continue;
            }
            if spell_store.is_some_and(|s| s.is_passive_like_cpp(sid as i32)) {
                passive_to_apply.push(sid);
            }
        }
    }
    if !passive_to_apply.is_empty()
        && let Some(veh_creature) = map.get_typed_creature_mut(vehicle_guid)
    {
        let auras = &mut veh_creature.unit_mut().subsystems_mut().auras;
        for sid in passive_to_apply {
            if !auras.applied_auras.iter().any(|a| a.spell_id == sid) {
                let slot = auras.applied_auras.len().min(usize::from(u8::MAX)) as u8;
                auras.applied_auras.push(wow_entities::AppliedAuraRef {
                    spell_id: sid,
                    caster_guid: vehicle_guid,
                    effect_mask: 1,
                    slot,
                });
            }
        }
    }
    filtered
}
