// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Client wire-packet builders and nearby-player broadcast helpers for vehicle
//! boarding, exiting, and seat switching (`Vehicle.cpp:492-543, 855-900`,
//! `Unit.cpp:10781-10955, 12085-12155`, `MovementPackets.cpp:297-362`).

use std::sync::atomic::{AtomicU32, Ordering};

use wow_constants::ServerOpcodes;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::aura_types;
use wow_entities::VISIBILITY_RADIUS_LIKE_CPP;
use wow_map::ManagedMapInnerLikeCpp;
use wow_movement::MoveSplineFlag;
use wow_packet::ServerPacket;
use wow_packet::packets::combat::BreakTarget;
use wow_packet::packets::misc::{AuraInfoLikeCpp, AuraUpdate};
use wow_packet::packets::movement::{
    MonsterMove, MonsterMoveFace, MoveSetFlag, MovementMonsterSpline, MovementSpline,
};
use wow_packet::packets::update::{UnitDataValuesDeltaUpdate, UpdateObject};
use wow_packet::packets::vehicle::OnCancelExpectedRideVehicleAura;

use crate::charm_possess_runtime::PendingControlPacketLikeCpp;

static NEXT_VEHICLE_SPLINE_ID: AtomicU32 = AtomicU32::new(1);

fn next_vehicle_spline_id_like_cpp() -> u32 {
    loop {
        let id = NEXT_VEHICLE_SPLINE_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

fn next_player_movement_counter_on_map(
    map: &mut ManagedMapInnerLikeCpp,
    player_guid: ObjectGuid,
) -> Option<u32> {
    if !player_guid.is_player() {
        return None;
    }
    Some(
        map.get_typed_player_mut(player_guid)?
            .unit_mut()
            .next_movement_counter_like_cpp(),
    )
}

fn resolve_map_id_for_vehicle_units_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
) -> u16 {
    let lookup = |guid: ObjectGuid| -> Option<u16> {
        if guid.is_player() {
            map.get_typed_player(guid)
                .map(|p| p.unit().world().map_id() as u16)
        } else if guid.is_creature_or_vehicle() {
            map.get_typed_creature(guid)
                .map(|c| c.unit().world().map_id() as u16)
        } else {
            None
        }
    };
    lookup(passenger_guid)
        .or_else(|| lookup(vehicle_guid))
        .unwrap_or(0)
}

fn vehicle_collision_height_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
) -> f32 {
    let height = if vehicle_guid.is_creature_or_vehicle() {
        map.get_typed_creature(vehicle_guid)
            .map_or(0.0, |c| c.unit().collision_height_like_cpp())
    } else if vehicle_guid.is_player() {
        map.get_typed_player(vehicle_guid)
            .map_or(0.0, |p| p.unit().collision_height_like_cpp())
    } else {
        0.0
    };
    if height.is_finite() && height > 0.0 {
        height
    } else {
        0.0
    }
}

pub(crate) fn build_move_set_flag_bytes_like_cpp(
    opcode: ServerOpcodes,
    mover_guid: ObjectGuid,
    sequence_index: u32,
) -> Vec<u8> {
    MoveSetFlag {
        opcode,
        mover_guid,
        sequence_index,
    }
    .to_bytes()
}

/// Build C++ `VehicleJoinEvent::Execute` (`Vehicle.cpp:876-898`) /
/// `MoveSplineInit::Launch` (`MoveSplineInit.cpp:137-147`) `SMSG_ON_MONSTER_MOVE`
/// carrying `MoveSplineFlag::TRANSPORT_ENTER` (`0x0000_8000`), `transport_guid`,
/// `vehicle_seat`, `FacingAngle(offset.orientation)`, and seat attachment offset.
#[must_use]
pub(crate) fn build_vehicle_enter_monster_move_like_cpp(
    passenger_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
    seat_id: i8,
    offset: Position,
) -> Vec<u8> {
    MonsterMove {
        mover_guid: passenger_guid,
        current_pos: offset,
        spline: MovementMonsterSpline {
            id: next_vehicle_spline_id_like_cpp(),
            destination: Position::ZERO,
            movement: MovementSpline {
                flags: MoveSplineFlag::TRANSPORT_ENTER.bits(),
                face: MonsterMoveFace::FacingAngle(offset.orientation),
                move_time: 1,
                transport_guid: vehicle_guid,
                vehicle_seat: seat_id,
                points: vec![Position::new(offset.x, offset.y, offset.z, 0.0)],
                ..MovementSpline::default()
            },
            ..MovementMonsterSpline::default()
        },
    }
    .to_bytes()
}

/// Build C++ `Unit::_ExitVehicle` (`Unit.cpp:12139-12151`) `SMSG_ON_MONSTER_MOVE`
/// carrying `MoveSplineFlag::TRANSPORT_EXIT` (`0x0001_0000`), empty `transport_guid`,
/// `vehicle_seat = -1`, `FacingAngle(exit_pos.orientation)`, and exit world point.
#[must_use]
pub(crate) fn build_vehicle_exit_monster_move_like_cpp(
    passenger_guid: ObjectGuid,
    vehicle_pos: Position,
    exit_pos: Position,
    collision_height: f32,
    voluntary: bool,
) -> Vec<u8> {
    let exit_point = Position::new(
        exit_pos.x,
        exit_pos.y,
        exit_pos.z + collision_height.max(0.0),
        0.0,
    );
    let dist = vehicle_pos.distance(&exit_point);
    let move_time = if dist.is_finite() && dist > 0.01 {
        ((dist / 7.0) * 1000.0).round().clamp(1.0, 60_000.0) as u32
    } else {
        1
    };
    MonsterMove {
        mover_guid: passenger_guid,
        current_pos: vehicle_pos,
        spline: MovementMonsterSpline {
            id: next_vehicle_spline_id_like_cpp(),
            destination: Position::ZERO,
            movement: MovementSpline {
                flags: MoveSplineFlag::TRANSPORT_EXIT.bits(),
                face: MonsterMoveFace::FacingAngle(exit_pos.orientation),
                move_time,
                vehicle_exit_voluntary: voluntary,
                transport_guid: ObjectGuid::EMPTY,
                vehicle_seat: -1,
                points: vec![exit_point],
                ..MovementSpline::default()
            },
            ..MovementMonsterSpline::default()
        },
    }
    .to_bytes()
}

/// Build a `VALUES` `SMSG_UPDATE_OBJECT` delta carrying the `UnitData` fields
/// mutated by vehicle boarding/exiting (`Charm`/`CharmedBy`, `FactionTemplate`,
/// `Flags`, `NpcFlags`).
fn build_vehicle_unit_values_update_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    unit_guid: ObjectGuid,
    map_id: u16,
    is_vehicle_unit: bool,
) -> Option<Vec<u8>> {
    let unit = if unit_guid.is_creature_or_vehicle() {
        map.get_typed_creature(unit_guid)?.unit()
    } else if unit_guid.is_player() {
        map.get_typed_player(unit_guid)?.unit()
    } else {
        return None;
    };
    let mut data = UnitDataValuesDeltaUpdate::default();
    if is_vehicle_unit {
        // Block 0 bit 14 (`charmed_by`), Block 1 bits 40 (`faction_template`) & 41 (`flags`),
        // Block 3 bits 113 (`npc_flags` block), 114 (`npc_flags[0]`), 115 (`npc_flags[1]`).
        data.unit_data_mask[0] |= (1 << 0) | (1 << 14);
        data.unit_data_mask[1] |= (1 << 0) | (1 << 8) | (1 << 9);
        data.unit_data_mask[3] |= (1 << 17) | (1 << 18) | (1 << 19);
        data.charmed_by = unit
            .subsystems()
            .control
            .charmer_guid
            .unwrap_or(ObjectGuid::EMPTY);
        data.faction_template = unit.data().faction_template;
        data.flags = unit.unit_flags_like_cpp().bits();
        data.npc_flags = unit.npc_flags_like_cpp();
    } else {
        // Block 0 bit 11 (`charm`), Block 1 bit 41 (`flags`).
        data.unit_data_mask[0] |= (1 << 0) | (1 << 11);
        data.unit_data_mask[1] |= (1 << 0) | (1 << 9);
        data.charm = unit
            .subsystems()
            .control
            .charmed_guid
            .unwrap_or(ObjectGuid::EMPTY);
        data.flags = unit.unit_flags_like_cpp().bits();
    }
    Some(UpdateObject::unit_values_update(unit_guid, map_id, data).to_bytes())
}

/// Remove any `SPELL_AURA_CONTROL_VEHICLE` aura cast by `passenger_guid` on
/// `vehicle_guid` and return the cleared visible aura slots for wire publication.
pub(crate) fn clear_control_vehicle_aura_slots_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    vehicle_guid: ObjectGuid,
    passenger_guid: ObjectGuid,
) -> Vec<u8> {
    let mut cleared = Vec::new();
    if vehicle_guid.is_creature_or_vehicle()
        && let Some(veh) = map.get_typed_creature_mut(vehicle_guid)
    {
        let auras = &mut veh.unit_mut().subsystems_mut().auras;
        let matching: Vec<(u8, u32, ObjectGuid, u32)> = auras
            .applied_aura_types
            .get(&aura_types::SPELL_AURA_CONTROL_VEHICLE)
            .map(|refs| {
                refs.iter()
                    .filter(|r| r.caster_guid == passenger_guid)
                    .map(|r| (r.slot, r.spell_id, r.caster_guid, r.effect_mask))
                    .collect()
            })
            .unwrap_or_default();
        for (slot, spell_id, caster_guid, effect_mask) in matching {
            let _ = auras.remove_runtime_application_like_cpp(slot);
            let _ = auras.remove_auras_due_to_spell_like_cpp(spell_id, caster_guid, effect_mask);
            let _ = auras.clear_visible(slot);
            if !cleared.contains(&slot) {
                cleared.push(slot);
            }
        }
    }
    cleared
}

pub(crate) fn build_vehicle_aura_clear_packet_like_cpp(
    vehicle_guid: ObjectGuid,
    cleared_slots: &[u8],
) -> Option<Vec<u8>> {
    if cleared_slots.is_empty() {
        return None;
    }
    Some(
        AuraUpdate {
            unit_guid: vehicle_guid,
            update_all: false,
            auras: cleared_slots
                .iter()
                .map(|&slot| AuraInfoLikeCpp {
                    slot,
                    aura_data: None,
                })
                .collect(),
        }
        .to_bytes(),
    )
}

/// Queue an INSTANCE-connection packet for `primary_player_guid` (if a player,
/// unconditionally so dying/exiting players always receive it) plus all other
/// alive nearby players within [`VISIBILITY_RADIUS_LIKE_CPP`] of `center`.
fn push_vehicle_broadcast_pkt_on_map_like_cpp(
    map: &ManagedMapInnerLikeCpp,
    center: Position,
    primary_player_guid: ObjectGuid,
    bytes: Vec<u8>,
    out: &mut Vec<PendingControlPacketLikeCpp>,
) {
    let mut recipients = Vec::new();
    if primary_player_guid.is_player() {
        recipients.push(primary_player_guid);
    }
    for guid in map.collect_alive_units_in_radius_like_cpp(center, VISIBILITY_RADIUS_LIKE_CPP) {
        if guid.is_player() && guid != primary_player_guid {
            recipients.push(guid);
        }
    }
    if let Some((&last, rest)) = recipients.split_last() {
        for &recipient_guid in rest {
            out.push(PendingControlPacketLikeCpp {
                recipient_guid,
                realm_connection: false,
                bytes: bytes.clone(),
            });
        }
        out.push(PendingControlPacketLikeCpp {
            recipient_guid: last,
            realm_connection: false,
            bytes,
        });
    }
}

fn push_player_instance_bytes(
    out: &mut Vec<PendingControlPacketLikeCpp>,
    recipient_guid: ObjectGuid,
    bytes: Vec<u8>,
) {
    if recipient_guid.is_player() {
        out.push(PendingControlPacketLikeCpp {
            recipient_guid,
            realm_connection: false,
            bytes,
        });
    }
}

/// Pre-charm boarding packets (`Vehicle.cpp:855-865`):
/// `SMSG_ON_CANCEL_EXPECTED_RIDE_VEHICLE_AURA` (`0x26E6`) and optional
/// `SMSG_MOVE_DISABLE_GRAVITY` (`0x2E0D`).
pub(crate) fn emit_vehicle_enter_pre_charm_packets_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    disables_gravity: bool,
    out: &mut Vec<PendingControlPacketLikeCpp>,
) {
    if !passenger_guid.is_player() {
        return;
    }
    push_player_instance_bytes(
        out,
        passenger_guid,
        OnCancelExpectedRideVehicleAura.to_bytes(),
    );
    if disables_gravity && let Some(seq) = next_player_movement_counter_on_map(map, passenger_guid)
    {
        push_player_instance_bytes(
            out,
            passenger_guid,
            build_move_set_flag_bytes_like_cpp(
                ServerOpcodes::MoveDisableGravity,
                passenger_guid,
                seq,
            ),
        );
    }
}

/// Post-charm boarding packets (`Vehicle.cpp:866-898`):
/// `UpdateObject` VALUES for vehicle & passenger, `SMSG_BREAK_TARGET`,
/// `SMSG_MOVE_ROOT` (`0x2DF9`), and `SMSG_ON_MONSTER_MOVE` (`TransportEnter`).
pub(crate) fn emit_vehicle_enter_post_charm_packets_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
    chosen_seat: i8,
    offset: Position,
    vehicle_pos: Position,
    out: &mut Vec<PendingControlPacketLikeCpp>,
) {
    let map_id = resolve_map_id_for_vehicle_units_like_cpp(map, passenger_guid, vehicle_guid);
    if let Some(bytes) = build_vehicle_unit_values_update_like_cpp(map, vehicle_guid, map_id, true)
    {
        push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, bytes, out);
    }
    if let Some(bytes) =
        build_vehicle_unit_values_update_like_cpp(map, passenger_guid, map_id, false)
    {
        push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, bytes, out);
    }
    if passenger_guid.is_player() {
        push_player_instance_bytes(
            out,
            passenger_guid,
            BreakTarget {
                unit_guid: passenger_guid,
            }
            .to_bytes(),
        );
        if let Some(seq) = next_player_movement_counter_on_map(map, passenger_guid) {
            push_player_instance_bytes(
                out,
                passenger_guid,
                build_move_set_flag_bytes_like_cpp(ServerOpcodes::MoveRoot, passenger_guid, seq),
            );
        }
    }
    let spline_bytes = build_vehicle_enter_monster_move_like_cpp(
        passenger_guid,
        vehicle_guid,
        chosen_seat,
        offset,
    );
    push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, spline_bytes, out);
}

/// Exit wire packets (`Unit.cpp:12088-12155` & `Vehicle.cpp:492-543`):
/// optional `SMSG_MOVE_ENABLE_GRAVITY` (`0x2E0E`), `UpdateObject` VALUES for
/// vehicle & passenger, `SMSG_AURA_UPDATE` clearing `SPELL_AURA_CONTROL_VEHICLE`,
/// `SMSG_MOVE_UNROOT` (`0x2DFA`), and `SMSG_ON_MONSTER_MOVE` (`TransportExit`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_vehicle_exit_packets_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
    vehicle_pos: Position,
    exit_pos: Position,
    voluntary: bool,
    cleared_aura_slots: &[u8],
    reenable_gravity: bool,
    out: &mut Vec<PendingControlPacketLikeCpp>,
) {
    let map_id = resolve_map_id_for_vehicle_units_like_cpp(map, passenger_guid, vehicle_guid);
    if reenable_gravity && let Some(seq) = next_player_movement_counter_on_map(map, passenger_guid)
    {
        push_player_instance_bytes(
            out,
            passenger_guid,
            build_move_set_flag_bytes_like_cpp(
                ServerOpcodes::MoveEnableGravity,
                passenger_guid,
                seq,
            ),
        );
    }
    if let Some(bytes) = build_vehicle_unit_values_update_like_cpp(map, vehicle_guid, map_id, true)
    {
        push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, bytes, out);
    }
    if let Some(bytes) =
        build_vehicle_unit_values_update_like_cpp(map, passenger_guid, map_id, false)
    {
        push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, bytes, out);
    }
    if let Some(bytes) = build_vehicle_aura_clear_packet_like_cpp(vehicle_guid, cleared_aura_slots)
    {
        push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, bytes, out);
    }
    if let Some(seq) = next_player_movement_counter_on_map(map, passenger_guid) {
        push_player_instance_bytes(
            out,
            passenger_guid,
            build_move_set_flag_bytes_like_cpp(ServerOpcodes::MoveUnroot, passenger_guid, seq),
        );
    }
    let collision_height = vehicle_collision_height_on_map_like_cpp(map, vehicle_guid);
    let spline_bytes = build_vehicle_exit_monster_move_like_cpp(
        passenger_guid,
        vehicle_pos,
        exit_pos,
        collision_height,
        voluntary,
    );
    push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, spline_bytes, out);
}

/// Seat-switch wire packets (`Unit.cpp:12037-12067`):
/// optional gravity toggle, `UpdateObject` VALUES for vehicle & passenger,
/// `SMSG_BREAK_TARGET`, and `SMSG_ON_MONSTER_MOVE` (`TransportEnter` for new seat).
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_vehicle_seat_switch_packets_on_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    passenger_guid: ObjectGuid,
    vehicle_guid: ObjectGuid,
    new_seat_id: i8,
    offset: Position,
    vehicle_pos: Position,
    old_disables_gravity: bool,
    new_disables_gravity: bool,
    had_prior_gravity_disabled: bool,
    out: &mut Vec<PendingControlPacketLikeCpp>,
) {
    let gravity_opcode = if new_disables_gravity && !old_disables_gravity {
        Some(ServerOpcodes::MoveDisableGravity)
    } else if !new_disables_gravity && old_disables_gravity && !had_prior_gravity_disabled {
        Some(ServerOpcodes::MoveEnableGravity)
    } else {
        None
    };
    if let Some(op) = gravity_opcode
        && let Some(seq) = next_player_movement_counter_on_map(map, passenger_guid)
    {
        push_player_instance_bytes(
            out,
            passenger_guid,
            build_move_set_flag_bytes_like_cpp(op, passenger_guid, seq),
        );
    }
    let map_id = resolve_map_id_for_vehicle_units_like_cpp(map, passenger_guid, vehicle_guid);
    if let Some(bytes) = build_vehicle_unit_values_update_like_cpp(map, vehicle_guid, map_id, true)
    {
        push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, bytes, out);
    }
    if let Some(bytes) =
        build_vehicle_unit_values_update_like_cpp(map, passenger_guid, map_id, false)
    {
        push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, bytes, out);
    }
    if passenger_guid.is_player() {
        push_player_instance_bytes(
            out,
            passenger_guid,
            BreakTarget {
                unit_guid: passenger_guid,
            }
            .to_bytes(),
        );
    }
    let spline_bytes = build_vehicle_enter_monster_move_like_cpp(
        passenger_guid,
        vehicle_guid,
        new_seat_id,
        offset,
    );
    push_vehicle_broadcast_pkt_on_map_like_cpp(map, vehicle_pos, passenger_guid, spline_bytes, out);
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_packet::WorldPacket;

    fn decode_monster_move_fields(
        bytes: &[u8],
    ) -> (ObjectGuid, Position, u32, ObjectGuid, i8, f32, Position) {
        let mut pkt = WorldPacket::from_bytes(bytes);
        assert_eq!(pkt.server_opcode(), Some(ServerOpcodes::OnMonsterMove));
        let _ = pkt.read_uint16().unwrap();
        let mover = pkt.read_packed_guid().unwrap();
        let cur = Position::new(
            pkt.read_float().unwrap(),
            pkt.read_float().unwrap(),
            pkt.read_float().unwrap(),
            0.0,
        );
        let spline_id = pkt.read_uint32().unwrap();
        assert!(spline_id > 0);
        // MovementMonsterSpline::Destination (ZERO)
        let _ = (
            pkt.read_float().unwrap(),
            pkt.read_float().unwrap(),
            pkt.read_float().unwrap(),
        );
        assert!(!pkt.read_bit().unwrap()); // crz_teleport
        assert_eq!(pkt.read_bits(3).unwrap(), 0); // stop_distance_tolerance
        // MovementSpline::write flushes bits before Flags u32
        let flags = pkt.read_uint32().unwrap();
        let _elapsed = pkt.read_int32().unwrap();
        let move_time = pkt.read_uint32().unwrap();
        assert!(move_time >= 1);
        let _fade = pkt.read_uint32().unwrap();
        let _mode = pkt.read_uint8().unwrap();
        let transport_guid = pkt.read_packed_guid().unwrap();
        let vehicle_seat = pkt.read_int8().unwrap();
        assert_eq!(pkt.read_bits(2).unwrap(), 3); // MONSTER_MOVE_FACING_ANGLE
        assert_eq!(pkt.read_bits(16).unwrap(), 1); // 1 point
        let _voluntary = pkt.read_bit().unwrap();
        assert!(!pkt.read_bit().unwrap()); // interpolate
        assert_eq!(pkt.read_bits(16).unwrap(), 0); // packed_deltas
        assert!(!pkt.read_bit().unwrap()); // spline_filter
        assert!(!pkt.read_bit().unwrap()); // spell_effect_extra
        assert!(!pkt.read_bit().unwrap()); // jump_extra
        assert!(!pkt.read_bit().unwrap()); // anim_tier_transition
        let face_angle = pkt.read_float().unwrap();
        let dest = Position::new(
            pkt.read_float().unwrap(),
            pkt.read_float().unwrap(),
            pkt.read_float().unwrap(),
            0.0,
        );
        (
            mover,
            cur,
            flags,
            transport_guid,
            vehicle_seat,
            face_angle,
            dest,
        )
    }

    #[test]
    fn enter_and_exit_monster_move_match_cpp_343_wire_layout() {
        let passenger = ObjectGuid::create_player(1, 501);
        let vehicle = ObjectGuid::create_vehicle_like_cpp(1, 571, 24418, 900_000_001);
        let offset = Position::new(1.5, -0.25, 0.75, 1.25);

        let enter = build_vehicle_enter_monster_move_like_cpp(passenger, vehicle, 0, offset);
        let (mover, cur, flags, trans, seat, angle, pt) = decode_monster_move_fields(&enter);
        assert_eq!(mover, passenger);
        assert_eq!(cur, Position::new(1.5, -0.25, 0.75, 0.0));
        assert_eq!(flags, MoveSplineFlag::TRANSPORT_ENTER.bits());
        assert_eq!(trans, vehicle);
        assert_eq!(seat, 0);
        assert!((angle - 1.25).abs() < 1e-5);
        assert_eq!(pt, Position::new(1.5, -0.25, 0.75, 0.0));

        let veh_pos = Position::new(100.0, 200.0, 10.0, 0.5);
        let exit_pos = Position::new(104.0, 200.0, 10.0, 2.0);
        let exit =
            build_vehicle_exit_monster_move_like_cpp(passenger, veh_pos, exit_pos, 1.5, true);
        let (mover, cur, flags, trans, seat, angle, pt) = decode_monster_move_fields(&exit);
        assert_eq!(mover, passenger);
        assert_eq!(cur, Position::new(100.0, 200.0, 10.0, 0.0));
        assert_eq!(flags, MoveSplineFlag::TRANSPORT_EXIT.bits());
        assert_eq!(trans, ObjectGuid::EMPTY);
        assert_eq!(seat, -1);
        assert!((angle - 2.0).abs() < 1e-5);
        assert_eq!(pt, Position::new(104.0, 200.0, 11.5, 0.0));
    }

    #[test]
    fn move_set_flag_and_aura_clear_encode_expected_opcodes() {
        let player = ObjectGuid::create_player(1, 502);
        let vehicle = ObjectGuid::create_vehicle_like_cpp(1, 571, 24418, 900_000_002);

        let root = build_move_set_flag_bytes_like_cpp(ServerOpcodes::MoveRoot, player, 7);
        let mut pkt = WorldPacket::from_bytes(&root);
        assert_eq!(pkt.server_opcode(), Some(ServerOpcodes::MoveRoot));
        let _ = pkt.read_uint16().unwrap();
        assert_eq!(pkt.read_packed_guid().unwrap(), player);
        assert_eq!(pkt.read_uint32().unwrap(), 7);

        assert!(build_vehicle_aura_clear_packet_like_cpp(vehicle, &[]).is_none());
        let clear = build_vehicle_aura_clear_packet_like_cpp(vehicle, &[3]).unwrap();
        assert_eq!(
            WorldPacket::from_bytes(&clear).server_opcode(),
            Some(ServerOpcodes::AuraUpdate)
        );
    }
}
