// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical Map-backed Vehicle combat, boarding, passenger seat switching,
//! ejection, uninstall, and death/logout cleanup runtime (`Vehicle.cpp`,
//! `VehicleHandler.cpp:27-196`, `Unit.cpp:11983-12165`, `SpellAuraEffects.cpp:3109-3154`).

use wow_constants::movement::MovementFlag;
use wow_constants::{TypeId, UnitFlags, UnitState};
use wow_core::{ObjectGuid, Position};
use wow_data::spell::aura_types;
use wow_data::vehicle::{
    VEHICLE_SEAT_FLAG_B_KEEP_PET, VEHICLE_SEAT_FLAG_CAN_CONTROL,
    VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT, VEHICLE_SEAT_FLAG_CAN_SWITCH,
    VEHICLE_SEAT_FLAG_DISABLE_GRAVITY, VEHICLE_SEAT_FLAG_PASSENGER_NOT_SELECTABLE,
    VehicleSeatStore, VehicleStore,
};
use wow_entities::{
    CharmType, PlayerTransportState, UNIT_MASK_ACCESSORY, Vehicle, VehicleExitParameter,
    VehicleSeatInfo, calculate_passenger_position,
};
use wow_map::ManagedMapInnerLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::BreakTarget;
use wow_packet::packets::vehicle::OnCancelExpectedRideVehicleAura;
use wow_world_core::session::SessionCore;

use crate::charm_possess_runtime::{
    CharmTransitionOutcomeLikeCpp, PendingControlPacketLikeCpp,
    deliver_charm_transition_packets_from_core_like_cpp, remove_charmed_by_on_map_like_cpp,
    set_charmed_by_on_map_like_cpp,
};
use crate::threat_sync::add_threat_with_redirects_on_map_like_cpp;
use crate::vehicle_accessories::{
    apply_vehicle_parachute_on_exit_like_cpp, despawn_vehicle_accessory_if_minion_on_map_like_cpp,
    sync_vehicle_npc_flags_on_map_like_cpp,
};

/// Pack `VehicleSeatInfo` booleans back into the canonical `VehicleSeatFlags` bitmask
/// stored on `Player` (`player_vehicle_seat_state_like_cpp`).
#[must_use]
pub fn pack_vehicle_seat_flags_like_cpp(info: &VehicleSeatInfo) -> i32 {
    let mut flags = 0i32;
    if info.can_enter_or_exit {
        flags |= VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT;
    }
    if info.can_control {
        flags |= VEHICLE_SEAT_FLAG_CAN_CONTROL;
    }
    if info.can_switch_from_seat {
        flags |= VEHICLE_SEAT_FLAG_CAN_SWITCH;
    }
    if info.disables_gravity {
        flags |= VEHICLE_SEAT_FLAG_DISABLE_GRAVITY;
    }
    if info.passenger_not_selectable {
        flags |= VEHICLE_SEAT_FLAG_PASSENGER_NOT_SELECTABLE;
    }
    if info.keep_pet {
        flags |= VEHICLE_SEAT_FLAG_B_KEEP_PET;
    }
    flags
}

/// Ensure a creature on `map` has an installed [`Vehicle`] kit built from DB2
/// `VehicleStore` + `VehicleSeatStore` when `vehicle_id > 0`.
pub fn ensure_creature_vehicle_kit_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    creature_guid: ObjectGuid,
    vehicle_id: u32,
    vehicle_store: Option<&VehicleStore>,
    vehicle_seat_store: Option<&VehicleSeatStore>,
) -> bool {
    if vehicle_id == 0 || !creature_guid.is_creature_or_vehicle() {
        return false;
    }
    let Some(creature) = map.get_typed_creature_mut(creature_guid) else {
        return false;
    };
    if creature
        .unit()
        .subsystems()
        .vehicle
        .kit
        .as_ref()
        .is_some_and(|k| k.vehicle.is_some())
    {
        return true;
    }
    let Some(veh_entry) = vehicle_store.and_then(|s| s.get(vehicle_id)) else {
        return false;
    };
    let seat_defs = vehicle_seat_store
        .map(|s| s.seat_defs_for_vehicle_like_cpp(veh_entry))
        .unwrap_or_default();
    if seat_defs.is_empty() {
        return false;
    }
    let pos = creature.position();
    let entry = creature.entry();
    let veh = &mut creature.unit_mut().subsystems_mut().vehicle;
    let outcome = veh.create_vehicle_kit_like_cpp(
        creature_guid,
        pos,
        Some(vehicle_id),
        entry,
        false,
        Some(seat_defs),
    );
    if !outcome.created {
        return false;
    }
    veh.install_vehicle_kit_like_cpp();
    sync_vehicle_npc_flags_on_map_like_cpp(map, creature_guid);
    true
}

pub(crate) fn vehicle_kit_ref_on_map<'a>(
    map: &'a ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
) -> Option<&'a Vehicle> {
    if vehicle_guid.is_creature_or_vehicle() {
        map.get_typed_creature(vehicle_guid)?
            .unit()
            .subsystems()
            .vehicle
            .kit
            .as_ref()?
            .vehicle
            .as_ref()
    } else if vehicle_guid.is_player() {
        map.get_typed_player(vehicle_guid)?
            .unit()
            .subsystems()
            .vehicle
            .kit
            .as_ref()?
            .vehicle
            .as_ref()
    } else {
        None
    }
}

pub(crate) fn vehicle_kit_mut_on_map<'a>(
    map: &'a mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
) -> Option<&'a mut Vehicle> {
    if vehicle_guid.is_creature_or_vehicle() {
        map.get_typed_creature_mut(vehicle_guid)?
            .unit_mut()
            .subsystems_mut()
            .vehicle
            .kit
            .as_mut()?
            .vehicle
            .as_mut()
    } else if vehicle_guid.is_player() {
        map.get_typed_player_mut(vehicle_guid)?
            .unit_mut()
            .subsystems_mut()
            .vehicle
            .kit
            .as_mut()?
            .vehicle
            .as_mut()
    } else {
        None
    }
}

fn unit_position_on_map(map: &ManagedMapInnerLikeCpp, guid: ObjectGuid) -> Option<Position> {
    if guid.is_player() {
        map.get_typed_player(guid)
            .map(|p| p.unit().world().position())
    } else if guid.is_creature_or_vehicle() {
        map.get_typed_creature(guid).map(|c| c.position())
    } else if guid.is_pet() {
        map.get_typed_pet(guid).map(|p| p.creature().position())
    } else {
        None
    }
}

fn passenger_current_vehicle_on_map(
    map: &ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
) -> Option<(ObjectGuid, Option<i8>)> {
    if passenger_guid.is_player() {
        let veh = &map
            .get_typed_player(passenger_guid)?
            .unit()
            .subsystems()
            .vehicle;
        Some((veh.vehicle_guid?, veh.seat_id))
    } else if passenger_guid.is_creature_or_vehicle() {
        let veh = &map
            .get_typed_creature(passenger_guid)?
            .unit()
            .subsystems()
            .vehicle;
        Some((veh.vehicle_guid?, veh.seat_id))
    } else if passenger_guid.is_pet() {
        let veh = &map
            .get_typed_pet(passenger_guid)?
            .creature()
            .unit()
            .subsystems()
            .vehicle;
        Some((veh.vehicle_guid?, veh.seat_id))
    } else {
        None
    }
}

/// Transfer all existing threat references held by enemies against `passenger_guid` onto
/// `vehicle_guid` (`Vehicle.cpp` / `ThreatManager.cpp:365-371`).
fn transfer_passenger_threat_to_vehicle_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
) {
    let threatened_owners: Vec<ObjectGuid> = if passenger_guid.is_player() {
        map.get_typed_player(passenger_guid)
            .map_or_else(Vec::new, |p| {
                p.unit().subsystems().combat.threatened_by_me_owner_guids()
            })
    } else if passenger_guid.is_creature_or_vehicle() {
        map.get_typed_creature(passenger_guid)
            .map_or_else(Vec::new, |c| {
                c.unit().subsystems().combat.threatened_by_me_owner_guids()
            })
    } else {
        Vec::new()
    };
    for owner_guid in threatened_owners {
        let old_threat = map
            .get_typed_creature(owner_guid)
            .and_then(|c| c.unit().subsystems().combat.threat_value(passenger_guid))
            .unwrap_or(0.0);
        if old_threat > 0.0 {
            let _ = add_threat_with_redirects_on_map_like_cpp(
                map,
                owner_guid,
                vehicle_guid,
                old_threat,
                true,
            );
            if let Some(owner) = map.get_typed_creature_mut(owner_guid) {
                owner
                    .unit_mut()
                    .subsystems_mut()
                    .combat
                    .scale_threat(passenger_guid, 0.0);
            }
        }
    }
}

/// Board `passenger_guid` onto `vehicle_guid` at `seat_id` (`-1` = first empty usable seat),
/// updating `Vehicle` seats, `VehicleSubsystem`, `PlayerTransportState`, seat flags, root/gravity
/// flags, `CharmType::Vehicle` (`ControlUpdate` + `VehicleSpellInitialize`), and
/// `OnCancelExpectedRideVehicleAura` (`0x26E6`).
pub fn enter_vehicle_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
    seat_id: i8,
    spell_store: Option<&wow_data::SpellStore>,
) -> Option<(i8, CharmTransitionOutcomeLikeCpp)> {
    if passenger_guid.is_empty() || vehicle_guid.is_empty() || passenger_guid == vehicle_guid {
        return None;
    }

    let mut outcome = CharmTransitionOutcomeLikeCpp::default();

    // Exit existing vehicle first if boarding a different vehicle (`Vehicle.cpp:512`).
    if let Some((old_veh, _)) = passenger_current_vehicle_on_map(map, passenger_guid) {
        if old_veh == vehicle_guid {
            return None;
        }
        if let Some(exit_out) = exit_vehicle_on_map_like_cpp(map, passenger_guid, None) {
            outcome.extend_from_like_cpp(exit_out);
        }
    }

    let vehicle_pos = unit_position_on_map(map, vehicle_guid)?;
    let (is_accessory, was_uninteractible, was_gravity_disabled) = if passenger_guid.is_player() {
        let p = map.get_typed_player(passenger_guid)?;
        let u = p.unit();
        (
            false,
            u.unit_flags_like_cpp().contains(UnitFlags::UNINTERACTIBLE),
            u.movement_flags_like_cpp()
                .contains(MovementFlag::DISABLE_GRAVITY),
        )
    } else if passenger_guid.is_creature_or_vehicle() {
        let c = map.get_typed_creature(passenger_guid)?;
        let u = c.unit();
        (
            c.has_unit_type_mask_like_cpp(UNIT_MASK_ACCESSORY),
            u.unit_flags_like_cpp().contains(UnitFlags::UNINTERACTIBLE),
            u.movement_flags_like_cpp()
                .contains(MovementFlag::DISABLE_GRAVITY),
        )
    } else {
        (false, false, false)
    };
    // C++ `Vehicle::AddVehiclePassenger` (`Vehicle.cpp:468-473`): eject an existing occupant
    // cleanly before boarding the incoming passenger onto an explicitly requested seat.
    let pre_displaced = if seat_id >= 0 {
        vehicle_kit_ref_on_map(map, vehicle_guid)
            .and_then(|kit| kit.passenger(seat_id))
            .filter(|&occ| occ != passenger_guid)
    } else {
        None
    };
    if let Some(displaced) = pre_displaced
        && let Some(exit_out) = exit_vehicle_on_map_like_cpp(map, displaced, None)
    {
        outcome.extend_from_like_cpp(exit_out);
    }

    let (chosen_seat, seat_info, seat_addon, vehicle_id, base_type_id) = {
        let kit = vehicle_kit_mut_on_map(map, vehicle_guid)?;
        kit.set_base_position(vehicle_pos);
        let plan = kit.add_vehicle_passenger_plan_like_cpp(passenger_guid, seat_id);
        if !plan.accepted {
            return None;
        }
        let chosen = plan.seat_id?;
        let seat_info = kit.seats().get(&chosen)?.seat_info;
        let seat_addon = kit.seats().get(&chosen)?.seat_addon;
        let vehicle_id = kit.vehicle_id();
        let base_type_id = kit.base_type_id();
        let passenger_type = if passenger_guid.is_player() {
            TypeId::Player
        } else {
            TypeId::Unit
        };
        let _exec = kit.vehicle_join_execute_plan_like_cpp(
            passenger_guid,
            chosen,
            true,
            false,
            passenger_type,
            was_uninteractible,
            was_gravity_disabled,
            false,
            is_accessory,
            true,
        )?;
        (chosen, seat_info, seat_addon, vehicle_id, base_type_id)
    };
    sync_vehicle_npc_flags_on_map_like_cpp(map, vehicle_guid);

    let offset = Position::new(
        seat_info.attachment_offset.x,
        seat_info.attachment_offset.y,
        seat_info.attachment_offset.z,
        seat_addon.seat_orientation_offset,
    );
    let world_pos = calculate_passenger_position(offset, vehicle_pos);
    let raw_seat_flags = pack_vehicle_seat_flags_like_cpp(&seat_info);

    if passenger_guid.is_player() {
        let player = map.get_typed_player_mut(passenger_guid)?;
        player.set_vehicle_seat_like_cpp(Some(raw_seat_flags), Some(seat_info.id));
        player.set_transport_like_cpp(Some(PlayerTransportState {
            guid: vehicle_guid,
            x: offset.x,
            y: offset.y,
            z: offset.z,
            orientation: offset.orientation,
            seat: chosen_seat,
            time: 0,
            prev_time: None,
            vehicle_id: Some(vehicle_id as i32),
        }));
        let unit = player.unit_mut();
        unit.world_mut().relocate(world_pos);
        unit.subsystems_mut()
            .vehicle
            .enter_vehicle(vehicle_guid, Some(chosen_seat));
        unit.subsystems_mut().vehicle.base_vehicle_guid = Some(vehicle_guid);
        unit.add_unit_state(UnitState::ROOT.bits());
        let mut mov = unit.movement_flags_like_cpp() | MovementFlag::ROOT;
        if seat_info.disables_gravity {
            mov |= MovementFlag::DISABLE_GRAVITY;
        }
        unit.set_movement_flags_like_cpp(mov);
        if seat_info.passenger_not_selectable {
            let f = unit.unit_flags_like_cpp();
            unit.set_unit_flags_like_cpp(f | UnitFlags::UNINTERACTIBLE);
        }
        outcome.packets.push(PendingControlPacketLikeCpp {
            recipient_guid: passenger_guid,
            realm_connection: false,
            bytes: OnCancelExpectedRideVehicleAura.to_bytes(),
        });
        // C++ `Vehicle.cpp:886`: `Passenger->SendClearTarget()` -> `SMSG_BREAK_TARGET`.
        outcome.packets.push(PendingControlPacketLikeCpp {
            recipient_guid: passenger_guid,
            realm_connection: false,
            bytes: BreakTarget {
                unit_guid: passenger_guid,
            }
            .to_bytes(),
        });
        // C++ `Vehicle.cpp:850-851`: drop carried BG flag when a player boards a vehicle.
        outcome.bg_flag_drop_players.push(passenger_guid);
    } else if passenger_guid.is_creature_or_vehicle() {
        let creature = map.get_typed_creature_mut(passenger_guid)?;
        let unit = creature.unit_mut();
        unit.world_mut().relocate(world_pos);
        unit.subsystems_mut()
            .vehicle
            .enter_vehicle(vehicle_guid, Some(chosen_seat));
        unit.subsystems_mut().vehicle.base_vehicle_guid = Some(vehicle_guid);
        unit.add_unit_state(UnitState::ROOT.bits());
        if seat_info.passenger_not_selectable {
            let f = unit.unit_flags_like_cpp();
            unit.set_unit_flags_like_cpp(f | UnitFlags::UNINTERACTIBLE);
        }
    }

    // C++ `Vehicle.cpp:856-857`: temporarily unsummon pet unless seat has `KEEP_PET`.
    if passenger_guid.is_player() && !seat_info.keep_pet {
        crate::pet_temporary_lifecycle::apply_vehicle_temporary_pet_transition_on_locked_map_like_cpp(
            map, passenger_guid, true, &mut outcome.packets,
        );
    }

    // Controllable creature vehicle -> set `CharmType::Vehicle` (`Vehicle.cpp:542`, `Unit.cpp:11117`).
    if base_type_id == TypeId::Unit
        && passenger_guid.is_player()
        && seat_info.can_control
        && let Some(charm_out) = set_charmed_by_on_map_like_cpp(
            map,
            vehicle_guid,
            passenger_guid,
            CharmType::Vehicle,
            spell_store,
        )
    {
        outcome.extend_from_like_cpp(charm_out);
    }

    transfer_passenger_threat_to_vehicle_on_map_like_cpp(map, passenger_guid, vehicle_guid);
    if base_type_id == TypeId::Unit {
        outcome
            .passenger_boarded_events
            .push((vehicle_guid, passenger_guid, chosen_seat, true));
    }
    Some((chosen_seat, outcome))
}

/// Remove `passenger_guid` from its current vehicle (`Unit::ExitVehicle` / `_ExitVehicle`,
/// `Unit.cpp:12069-12165`), releasing `CharmType::Vehicle`, restoring root/gravity/selectable
/// flags, clearing transport & seat state, and relocating to the seat exit position.
pub fn exit_vehicle_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    explicit_exit_pos: Option<Position>,
) -> Option<CharmTransitionOutcomeLikeCpp> {
    let (vehicle_guid, _) = passenger_current_vehicle_on_map(map, passenger_guid)?;
    let mut outcome = CharmTransitionOutcomeLikeCpp::default();

    let vehicle_pos = unit_position_on_map(map, vehicle_guid).unwrap_or(Position::ZERO);
    let (seat_id_removed, seat_info, seat_addon, prior_flags, base_type_id, had_vehicle_charm) = {
        let info_and_addon = vehicle_kit_mut_on_map(map, vehicle_guid).and_then(|kit| {
            let (sid, info) = kit.seat_id_and_info_for_passenger_like_cpp(passenger_guid)?;
            let addon = kit.seat_addon_for_passenger_like_cpp(passenger_guid)?;
            let prior = kit
                .seat_passenger_prior_flags_like_cpp(passenger_guid)
                .unwrap_or((false, false));
            let base_ty = kit.base_type_id();
            let _ = kit.remove_passenger(passenger_guid);
            Some((sid, info, addon, prior, base_ty))
        });
        let charmed = map
            .get_typed_creature(vehicle_guid)
            .is_some_and(|c| c.unit().subsystems().control.charmer_guid == Some(passenger_guid));
        match info_and_addon {
            Some((sid, info, addon, prior, base_ty)) => (
                Some(sid),
                Some(info),
                Some(addon),
                prior,
                Some(base_ty),
                charmed,
            ),
            None => (None, None, None, (false, false), None, charmed),
        }
    };
    sync_vehicle_npc_flags_on_map_like_cpp(map, vehicle_guid);

    if had_vehicle_charm
        && let Some(charm_out) =
            remove_charmed_by_on_map_like_cpp(map, vehicle_guid, Some(passenger_guid))
    {
        outcome.extend_from_like_cpp(charm_out);
    }

    // Remove any `SPELL_AURA_CONTROL_VEHICLE` aura cast by `passenger_guid` on `vehicle_guid`.
    if vehicle_guid.is_creature_or_vehicle()
        && let Some(veh) = map.get_typed_creature_mut(vehicle_guid)
    {
        let auras = &mut veh.unit_mut().subsystems_mut().auras;
        let matching_slots: Vec<u8> = auras
            .applied_aura_types
            .get(&aura_types::SPELL_AURA_CONTROL_VEHICLE)
            .map(|refs| {
                refs.iter()
                    .filter(|r| r.caster_guid == passenger_guid)
                    .map(|r| r.slot)
                    .collect()
            })
            .unwrap_or_default();
        for slot in matching_slots {
            if let Some(app) = auras.remove_runtime_application_like_cpp(slot) {
                auras.remove_auras_due_to_spell_like_cpp(
                    app.spell_id as u32,
                    app.caster_guid,
                    app.effect_mask,
                );
                auras.clear_visible(slot);
            }
        }
    }

    let exit_pos = explicit_exit_pos.unwrap_or_else(|| {
        let mut pos = vehicle_pos;
        if let Some(addon) = seat_addon {
            match addon.exit_parameter {
                VehicleExitParameter::Offset => {
                    let off = Position::new(
                        addon.exit_parameter_x,
                        addon.exit_parameter_y,
                        addon.exit_parameter_z,
                        addon.exit_parameter_o,
                    );
                    pos = calculate_passenger_position(off, vehicle_pos);
                }
                VehicleExitParameter::Destination => {
                    pos = Position::new(
                        addon.exit_parameter_x,
                        addon.exit_parameter_y,
                        addon.exit_parameter_z,
                        addon.exit_parameter_o,
                    );
                }
                VehicleExitParameter::None | VehicleExitParameter::Max => {}
            }
        }
        pos
    });

    if passenger_guid.is_player() {
        if let Some(player) = map.get_typed_player_mut(passenger_guid) {
            let was_flying = player
                .unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::FLYING);
            player.set_vehicle_seat_like_cpp(None, None);
            player.set_transport_like_cpp(None);
            let unit = player.unit_mut();
            unit.subsystems_mut().vehicle.exit_vehicle();
            unit.subsystems_mut().vehicle.base_vehicle_guid = None;
            unit.clear_unit_state(UnitState::ROOT.bits());
            let mut mov = unit.movement_flags_like_cpp();
            mov.remove(MovementFlag::ROOT);
            // C++ `Vehicle.cpp:510-516`: only clear flags not already set prior to boarding.
            if seat_info.is_some_and(|i| i.disables_gravity) && !prior_flags.0 {
                mov.remove(MovementFlag::DISABLE_GRAVITY);
            }
            unit.set_movement_flags_like_cpp(mov);
            if seat_info.is_some_and(|i| i.passenger_not_selectable) && !prior_flags.1 {
                let f = unit.unit_flags_like_cpp();
                unit.set_unit_flags_like_cpp(f & !UnitFlags::UNINTERACTIBLE);
            }
            unit.world_mut().relocate(exit_pos);
            // C++ `Vehicle.cpp:532-533`: cast VEHICLE_SPELL_PARACHUTE (45472) on flying exit.
            if was_flying
                && let Some(parachute_bytes) =
                    apply_vehicle_parachute_on_exit_like_cpp(player, vehicle_guid)
            {
                outcome.packets.push(PendingControlPacketLikeCpp {
                    recipient_guid: passenger_guid,
                    realm_connection: false,
                    bytes: parachute_bytes,
                });
            }
        }
        // C++ `Unit.cpp:12153-12154`: resummon temporarily unsummoned pet after vehicle exit.
        crate::pet_temporary_lifecycle::apply_vehicle_temporary_pet_transition_on_locked_map_like_cpp(
            map, passenger_guid, false, &mut outcome.packets,
        );
    } else if passenger_guid.is_creature_or_vehicle() {
        if let Some(creature) = map.get_typed_creature_mut(passenger_guid) {
            let unit = creature.unit_mut();
            unit.subsystems_mut().vehicle.exit_vehicle();
            unit.subsystems_mut().vehicle.base_vehicle_guid = None;
            unit.clear_unit_state(UnitState::ROOT.bits());
            if seat_info.is_some_and(|i| i.passenger_not_selectable) && !prior_flags.1 {
                let f = unit.unit_flags_like_cpp();
                unit.set_unit_flags_like_cpp(f & !UnitFlags::UNINTERACTIBLE);
            }
            unit.world_mut().relocate(exit_pos);
        }
        let _ = despawn_vehicle_accessory_if_minion_on_map_like_cpp(map, passenger_guid);
    }

    if base_type_id == Some(TypeId::Unit)
        && let Some(sid) = seat_id_removed
    {
        outcome
            .passenger_boarded_events
            .push((vehicle_guid, passenger_guid, sid, false));
    }

    Some(outcome)
}

/// Move `passenger_guid` to another seat on its current vehicle (`Unit::ChangeSeat`,
/// `Unit.cpp:12037-12067`). Updates `CharmType::Vehicle` when transitioning into or out of
/// a controlling seat.
pub fn change_vehicle_seat_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    requested_seat_id: i8,
    next: bool,
    spell_store: Option<&wow_data::SpellStore>,
) -> Option<(i8, CharmTransitionOutcomeLikeCpp)> {
    let (vehicle_guid, _) = passenger_current_vehicle_on_map(map, passenger_guid)?;
    let vehicle_pos = unit_position_on_map(map, vehicle_guid)?;

    let (
        old_seat_id,
        old_info,
        new_seat_id,
        new_info,
        new_addon,
        prior_flags,
        vehicle_id,
        base_type_id,
    ) = {
        let kit = vehicle_kit_mut_on_map(map, vehicle_guid)?;
        let (cur_seat, cur_info) = kit.seat_id_and_info_for_passenger_like_cpp(passenger_guid)?;
        if !cur_info.can_switch_from_seat {
            return None;
        }
        if requested_seat_id == cur_seat {
            return None;
        }
        let target_seat = if requested_seat_id < 0 {
            kit.next_empty_seat_like_cpp(cur_seat, next)?
        } else if kit.has_empty_seat(requested_seat_id) {
            requested_seat_id
        } else {
            return None;
        };
        let target_info = kit.seats().get(&target_seat)?.seat_info;
        let target_addon = kit.seats().get(&target_seat)?.seat_addon;
        let prior_flags = kit
            .seat_passenger_prior_flags_like_cpp(passenger_guid)
            .unwrap_or((false, false));
        let _ = kit.remove_passenger(passenger_guid);
        if !kit.add_vehicle_passenger(passenger_guid, target_seat) {
            let _ = kit.add_vehicle_passenger(passenger_guid, cur_seat);
            return None;
        }
        kit.set_seat_passenger_prior_flags_like_cpp(target_seat, prior_flags.0, prior_flags.1);
        (
            cur_seat,
            cur_info,
            target_seat,
            target_info,
            target_addon,
            prior_flags,
            kit.vehicle_id(),
            kit.base_type_id(),
        )
    };
    sync_vehicle_npc_flags_on_map_like_cpp(map, vehicle_guid);
    let _ = old_seat_id;

    let mut outcome = CharmTransitionOutcomeLikeCpp::default();
    if old_info.can_control && !new_info.can_control {
        if let Some(out) =
            remove_charmed_by_on_map_like_cpp(map, vehicle_guid, Some(passenger_guid))
        {
            outcome.extend_from_like_cpp(out);
        }
    } else if !old_info.can_control
        && new_info.can_control
        && base_type_id == TypeId::Unit
        && passenger_guid.is_player()
        && let Some(out) = set_charmed_by_on_map_like_cpp(
            map,
            vehicle_guid,
            passenger_guid,
            CharmType::Vehicle,
            spell_store,
        )
    {
        outcome.extend_from_like_cpp(out);
    }

    let offset = Position::new(
        new_info.attachment_offset.x,
        new_info.attachment_offset.y,
        new_info.attachment_offset.z,
        new_addon.seat_orientation_offset,
    );
    let world_pos = calculate_passenger_position(offset, vehicle_pos);
    let raw_seat_flags = pack_vehicle_seat_flags_like_cpp(&new_info);

    if passenger_guid.is_player()
        && let Some(player) = map.get_typed_player_mut(passenger_guid)
    {
        player.set_vehicle_seat_like_cpp(Some(raw_seat_flags), Some(new_info.id));
        player.set_transport_like_cpp(Some(PlayerTransportState {
            guid: vehicle_guid,
            x: offset.x,
            y: offset.y,
            z: offset.z,
            orientation: offset.orientation,
            seat: new_seat_id,
            time: 0,
            prev_time: None,
            vehicle_id: Some(vehicle_id as i32),
        }));
        let unit = player.unit_mut();
        unit.subsystems_mut()
            .vehicle
            .enter_vehicle(vehicle_guid, Some(new_seat_id));
        // Reconcile `DISABLE_GRAVITY` and `UNINTERACTIBLE` across seat switch (`Vehicle.cpp:510-516, 860`).
        let mut mov = unit.movement_flags_like_cpp();
        if new_info.disables_gravity {
            mov |= MovementFlag::DISABLE_GRAVITY;
        } else if old_info.disables_gravity && !prior_flags.0 {
            mov.remove(MovementFlag::DISABLE_GRAVITY);
        }
        unit.set_movement_flags_like_cpp(mov);
        let mut uf = unit.unit_flags_like_cpp();
        if new_info.passenger_not_selectable {
            uf |= UnitFlags::UNINTERACTIBLE;
        } else if old_info.passenger_not_selectable && !prior_flags.1 {
            uf &= !UnitFlags::UNINTERACTIBLE;
        }
        unit.set_unit_flags_like_cpp(uf);
        unit.world_mut().relocate(world_pos);
        outcome.packets.push(PendingControlPacketLikeCpp {
            recipient_guid: passenger_guid,
            realm_connection: false,
            bytes: BreakTarget {
                unit_guid: passenger_guid,
            }
            .to_bytes(),
        });
    } else if passenger_guid.is_creature_or_vehicle()
        && let Some(creature) = map.get_typed_creature_mut(passenger_guid)
    {
        let unit = creature.unit_mut();
        unit.subsystems_mut()
            .vehicle
            .enter_vehicle(vehicle_guid, Some(new_seat_id));
        let mut uf = unit.unit_flags_like_cpp();
        if new_info.passenger_not_selectable {
            uf |= UnitFlags::UNINTERACTIBLE;
        } else if old_info.passenger_not_selectable && !prior_flags.1 {
            uf &= !UnitFlags::UNINTERACTIBLE;
        }
        unit.set_unit_flags_like_cpp(uf);
        unit.world_mut().relocate(world_pos);
    }

    Some((new_seat_id, outcome))
}

/// C++ `WorldSession::HandleEjectPassenger` (`VehicleHandler.cpp:142-175`):
/// validates `driver_guid` owns or controls the vehicle containing `passenger_guid` in an
/// ejectable seat, and exits `passenger_guid`.
pub fn eject_passenger_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    driver_guid: ObjectGuid,
    passenger_guid: ObjectGuid,
) -> Option<CharmTransitionOutcomeLikeCpp> {
    if !passenger_guid.is_unit() {
        return None;
    }
    let vehicle_guid = if vehicle_kit_ref_on_map(map, driver_guid).is_some() {
        driver_guid
    } else {
        let charmed = map
            .get_typed_player(driver_guid)?
            .unit()
            .subsystems()
            .control
            .charmed_guid?;
        vehicle_kit_ref_on_map(map, charmed)?;
        charmed
    };
    let (_, seat_info) = vehicle_kit_ref_on_map(map, vehicle_guid)?
        .seat_id_and_info_for_passenger_like_cpp(passenger_guid)?;
    if !seat_info.ejectable {
        return None;
    }
    exit_vehicle_on_map_like_cpp(map, passenger_guid, None)
}

/// Uninstall `vehicle_guid`'s vehicle kit and cleanly eject all passengers (called on
/// vehicle creature death/despawn or mount owner death/logout).
pub fn uninstall_vehicle_and_eject_all_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
) -> CharmTransitionOutcomeLikeCpp {
    let mut combined = CharmTransitionOutcomeLikeCpp::default();
    let passengers: Vec<ObjectGuid> = vehicle_kit_ref_on_map(map, vehicle_guid)
        .map(|kit| {
            kit.seats()
                .values()
                .filter_map(|s| (!s.passenger.guid.is_empty()).then_some(s.passenger.guid))
                .collect()
        })
        .unwrap_or_default();
    for passenger in passengers {
        if let Some(out) = exit_vehicle_on_map_like_cpp(map, passenger, None) {
            combined.extend_from_like_cpp(out);
        }
    }
    if vehicle_guid.is_creature_or_vehicle() {
        if let Some(c) = map.get_typed_creature_mut(vehicle_guid) {
            c.unit_mut()
                .subsystems_mut()
                .vehicle
                .remove_vehicle_kit_like_cpp(false);
            let f = c.npc_flags() & !wow_constants::unit::NPCFlags1::SPELL_CLICK.bits();
            c.set_npc_flags_runtime_like_cpp(f);
        }
    } else if vehicle_guid.is_player()
        && let Some(p) = map.get_typed_player_mut(vehicle_guid)
    {
        p.unit_mut()
            .subsystems_mut()
            .vehicle
            .remove_vehicle_kit_like_cpp(false);
        let f = p.unit().npc_flags_like_cpp()[0]
            & !wow_constants::unit::NPCFlags1::PLAYER_VEHICLE.bits();
        p.unit_mut().set_npc_flags_like_cpp(f);
    }
    combined
}

// ── SessionCore entry points (strictly lock-before-deliver) ──────────────────

pub fn enter_vehicle_from_core_like_cpp(
    core: &SessionCore,
    spell_store: Option<&wow_data::SpellStore>,
    vehicle_store: Option<&VehicleStore>,
    vehicle_seat_store: Option<&VehicleSeatStore>,
    passenger_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
    seat_id: i8,
) -> Option<i8> {
    if passenger_guid.is_player() {
        let _ =
            crate::stop_casting_bind_sight_from_core_like_cpp(core, passenger_guid, spell_store);
    }
    let map_key = core.current_canonical_player_map_key_like_cpp()?;
    let manager = core.canonical_map_manager.as_ref().cloned()?;
    let (chosen_seat, outcome) = {
        let Ok(mut guard) = manager.lock() else {
            return None;
        };
        let managed = guard.find_map_mut(map_key.map_id, map_key.instance_id)?;
        let map = managed.map_mut();
        if vehicle_guid.is_creature_or_vehicle()
            && let Some(vid) = map
                .get_typed_creature(vehicle_guid)
                .and_then(|c| c.lifecycle_metadata().vehicle_id)
            && vid > 0
        {
            let _ = ensure_creature_vehicle_kit_on_map_like_cpp(
                map,
                vehicle_guid,
                vid,
                vehicle_store,
                vehicle_seat_store,
            );
        }
        enter_vehicle_on_map_like_cpp(map, passenger_guid, vehicle_guid, seat_id, spell_store)?
    };
    deliver_charm_transition_packets_from_core_like_cpp(core, &outcome);
    Some(chosen_seat)
}

pub fn exit_vehicle_from_core_like_cpp(
    core: &SessionCore,
    passenger_guid: ObjectGuid,
    require_can_enter_or_exit: bool,
    explicit_exit_pos: Option<Position>,
) -> bool {
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return false;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return false;
    };
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return false;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return false;
        };
        let map = managed.map_mut();
        if require_can_enter_or_exit {
            // C++ `VehicleHandler.cpp:184`: `if (itr->second.SeatInfo->CanEnterOrExit())`
            let allowed = passenger_current_vehicle_on_map(map, passenger_guid)
                .and_then(|(vg, _)| {
                    vehicle_kit_ref_on_map(map, vg)?
                        .seat_info_for_passenger_like_cpp(passenger_guid)
                })
                .is_some_and(|info| info.can_enter_or_exit);
            if !allowed {
                return false;
            }
        }
        exit_vehicle_on_map_like_cpp(map, passenger_guid, explicit_exit_pos)
    };
    let Some(outcome) = outcome else {
        return false;
    };
    deliver_charm_transition_packets_from_core_like_cpp(core, &outcome);
    true
}

pub fn change_vehicle_seat_from_core_like_cpp(
    core: &SessionCore,
    spell_store: Option<&wow_data::SpellStore>,
    passenger_guid: ObjectGuid,
    requested_seat_id: i8,
    next: bool,
) -> Option<i8> {
    let map_key = core.current_canonical_player_map_key_like_cpp()?;
    let manager = core.canonical_map_manager.as_ref().cloned()?;
    let (new_seat, outcome) = {
        let Ok(mut guard) = manager.lock() else {
            return None;
        };
        let managed = guard.find_map_mut(map_key.map_id, map_key.instance_id)?;
        change_vehicle_seat_on_map_like_cpp(
            managed.map_mut(),
            passenger_guid,
            requested_seat_id,
            next,
            spell_store,
        )?
    };
    deliver_charm_transition_packets_from_core_like_cpp(core, &outcome);
    Some(new_seat)
}

pub fn eject_passenger_from_core_like_cpp(
    core: &SessionCore,
    driver_guid: ObjectGuid,
    passenger_guid: ObjectGuid,
) -> bool {
    let Some(map_key) = core.current_canonical_player_map_key_like_cpp() else {
        return false;
    };
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return false;
    };
    let outcome = {
        let Ok(mut guard) = manager.lock() else {
            return false;
        };
        let Some(managed) = guard.find_map_mut(map_key.map_id, map_key.instance_id) else {
            return false;
        };
        eject_passenger_on_map_like_cpp(managed.map_mut(), driver_guid, passenger_guid)
    };
    let Some(outcome) = outcome else {
        return false;
    };
    deliver_charm_transition_packets_from_core_like_cpp(core, &outcome);
    true
}

pub use crate::vehicle_accessories::{
    cleanup_player_vehicles_and_charms_from_core_like_cpp,
    uninstall_vehicle_and_eject_all_from_core_like_cpp,
};
