// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical Map-backed temporary pet unsummon & resummon lifecycle (`Player.cpp:1559,
//! 26250-26287`, `Vehicle.cpp:856-857`, `MovementHandler.cpp:231, 299, 400`, `Unit.cpp:7887, 12154`).
//! Wire packets and visibility refreshes are delivered strictly outside `MapManager`;
//! the detached-pet stash is a strictly leaf-only lock and never acquires `MapManager`.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use wow_constants::movement::MovementFlag;
use wow_constants::{UnitFlags, UnitState};
use wow_core::ObjectGuid;
use wow_data::vehicle::VEHICLE_SEAT_FLAG_B_KEEP_PET;
use wow_entities::{
    COMMAND_FOLLOW_LIKE_CPP, MAX_UNIT_ACTION_BAR_INDEX, MapObjectRecord, Pet, Player,
};
use wow_map::{ManagedMapInnerLikeCpp, MapManager};
use wow_packet::ServerPacket;
use wow_packet::packets::pet::{ClearPetSpells, PetSpellsMessage};
use wow_packet::packets::update::UpdateObject;
use wow_world_core::session::SessionCore;
use wow_world_core::session::directory::send_online_packet_from_core_like_cpp;
use wow_world_core::session::mailbox::{
    RefreshVisibleWorldCreaturesLikeCppCommand, SessionCommand,
};

use crate::charm_possess_runtime::PendingControlPacketLikeCpp;

/// Outcome of a map-locked temporary pet unsummon or resummon transition.
#[derive(Debug, Clone, Default)]
pub struct TemporaryPetTransitionOutcomeLikeCpp {
    pub pet_guid: ObjectGuid,
    pub transitioned: bool,
    pub owner_packets: Vec<Vec<u8>>,
    pub visibility_refresh_map: Option<(u16, u32)>,
}

/// Strictly leaf-only cache storing detached live `Pet` incarnations keyed by `owner_guid`.
static STASHED_TEMPORARY_PETS: OnceLock<Mutex<HashMap<ObjectGuid, Pet>>> = OnceLock::new();

fn stashed_temporary_pets() -> &'static Mutex<HashMap<ObjectGuid, Pet>> {
    STASHED_TEMPORARY_PETS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Remove any stashed temporary `Pet` for `owner_guid` (logout / permanent dismiss cleanup).
pub fn clear_stashed_temporary_pet_for_owner_like_cpp(owner_guid: ObjectGuid) {
    if let Ok(mut cache) = stashed_temporary_pets().lock() {
        cache.remove(&owner_guid);
    }
}

fn active_player_pet_guid_like_cpp(player: &Player) -> Option<ObjectGuid> {
    let slot = player.unit().subsystems().control.pet_guid();
    if !slot.is_empty() {
        return Some(slot);
    }
    player
        .gameplay_state()
        .pet_guid
        .filter(|g| !g.is_empty())
        .or_else(|| {
            player
                .unit()
                .minion_guid_like_cpp()
                .filter(|g| !g.is_empty() && g.is_pet())
        })
}

fn build_pet_spells_message_like_cpp(pet: &Pet) -> PetSpellsMessage {
    let (command_state, action_buttons) = pet
        .creature()
        .unit()
        .subsystems()
        .control
        .charm_info
        .as_ref()
        .map_or(
            (
                COMMAND_FOLLOW_LIKE_CPP as u8,
                [0u32; MAX_UNIT_ACTION_BAR_INDEX],
            ),
            |ci| (ci.command_state, ci.action_bar),
        );
    PetSpellsMessage {
        pet_guid: pet.creature().guid(),
        creature_family: 0,
        specialization: pet.specialization(),
        time_limit: pet.duration_ms().max(0) as u32,
        command_state,
        flag: 0,
        react_state: pet.creature().react_state() as u8,
        action_buttons,
        actions: pet.spells().keys().copied().collect(),
    }
}

/// C++ `Player::IsPetNeedBeTemporaryUnsummoned` (`Player.cpp:26284-26287`, `Vehicle.cpp:856`).
#[must_use]
pub fn is_pet_need_be_temporary_unsummoned_like_cpp(player: &Player) -> bool {
    let unit = player.unit();
    if !unit.world().object().is_in_world()
        || !unit.is_alive()
        || unit.has_unit_state(UnitState::IN_FLIGHT.bits())
        || unit.unit_flags_like_cpp().contains(UnitFlags::ON_TAXI)
        || player.gameplay_state().taxi.is_in_flight_like_cpp()
        || unit
            .movement_flags_like_cpp()
            .intersects(MovementFlag::FLYING)
    {
        return true;
    }
    let on_vehicle = unit.subsystems().vehicle.vehicle_guid.is_some()
        || player.gameplay_state().vehicle_seat_flags.is_some();
    on_vehicle
        && !player
            .gameplay_state()
            .vehicle_seat_flags
            .is_some_and(|f| f & VEHICLE_SEAT_FLAG_B_KEEP_PET != 0)
}

pub(crate) fn unsummon_pet_temporary_if_any_on_locked_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    owner_guid: ObjectGuid,
) -> Option<TemporaryPetTransitionOutcomeLikeCpp> {
    if owner_guid.is_empty() || !owner_guid.is_player() {
        return None;
    }
    let (pet_guid, possessing, had_temp_num) = {
        let player = map.get_typed_player(owner_guid)?;
        let pet_guid = active_player_pet_guid_like_cpp(player)?;
        (
            pet_guid,
            player.unit().subsystems().control.charmed_guid == Some(pet_guid),
            player
                .pet_lifecycle_state_like_cpp()
                .temporary_unsummoned_pet_number
                != 0,
        )
    };
    if possessing {
        return None;
    }
    let (should_stash, recorded_num, created_by_spell, stashed_pet) = {
        let pet = map.get_typed_pet(pet_guid)?;
        let pet_unit = pet.creature().unit();
        let ctrl = &pet_unit.subsystems().control;
        if pet.is_removed()
            || ctrl.is_possessed()
            || ctrl.charmer_guid == Some(owner_guid)
            || pet_unit.has_unit_state(UnitState::POSSESSED.bits())
        {
            return None;
        }
        let should_stash = pet.is_controlled() && !pet.is_temporary_summoned();
        let raw_num = ctrl.charm_info.as_ref().map_or(0, |ci| ci.pet_number);
        (
            should_stash,
            if raw_num != 0 { raw_num } else { 1 },
            pet.created_by_spell_id_like_cpp(),
            should_stash.then(|| pet.clone()),
        )
    };

    let _ = map.stop_pet_combat_like_cpp(pet_guid);
    if map.remove_from_map_like_cpp(pet_guid, false).is_err() {
        let _ = map.remove_map_object(pet_guid);
    }
    if let Some(mut pet) = stashed_pet {
        pet.creature_mut().combat_stop();
        let _ = pet.remove_from_world_like_cpp();
        let world = pet.creature_mut().unit_mut().world_mut();
        world.clear_current_cell();
        let _ = world.reset_map();
        pet.set_removed(false);
        if let Ok(mut cache) = stashed_temporary_pets().lock() {
            if !had_temp_num {
                cache.insert(owner_guid, pet);
            } else {
                cache.entry(owner_guid).or_insert(pet);
            }
        }
    }
    if let Some(player) = map.get_typed_player_mut(owner_guid) {
        let pets = player.pet_lifecycle_state_mut_like_cpp();
        if should_stash && pets.temporary_unsummoned_pet_number == 0 {
            pets.temporary_unsummoned_pet_number = recorded_num;
            pets.old_pet_spell = created_by_spell;
        }
        pets.temporary_mount_react_state = None;
        if player.gameplay_state().pet_guid == Some(pet_guid) {
            player.set_pet_guid_like_cpp(None);
        }
        let unit = player.unit_mut();
        let clear_minion = unit.minion_guid_like_cpp() == Some(pet_guid);
        let ctrl = &mut unit.subsystems_mut().control;
        if ctrl.pet_guid() == pet_guid {
            ctrl.set_pet_guid(ObjectGuid::EMPTY);
        }
        ctrl.controlled_guids.remove(&pet_guid);
        if clear_minion {
            unit.set_minion_guid_like_cpp(None);
        }
        unit.remove_unit_flags_like_cpp(UnitFlags::PET_IN_COMBAT);
    }

    let (map_id, instance_id) = (map.map_id() as u16, map.instance_id());
    Some(TemporaryPetTransitionOutcomeLikeCpp {
        pet_guid,
        transitioned: true,
        owner_packets: vec![
            ClearPetSpells.to_bytes(),
            UpdateObject::destroy_objects(vec![pet_guid], map_id).to_bytes(),
        ],
        visibility_refresh_map: Some((map_id, instance_id)),
    })
}

pub(crate) fn resummon_pet_temporary_unsummoned_if_any_on_locked_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    owner_guid: ObjectGuid,
) -> Option<TemporaryPetTransitionOutcomeLikeCpp> {
    if owner_guid.is_empty() || !owner_guid.is_player() {
        return None;
    }
    let (owner_pos, owner_phase) = {
        let player = map.get_typed_player(owner_guid)?;
        if player
            .pet_lifecycle_state_like_cpp()
            .temporary_unsummoned_pet_number
            == 0
            || is_pet_need_be_temporary_unsummoned_like_cpp(player)
            || active_player_pet_guid_like_cpp(player).is_some()
        {
            return None;
        }
        (
            player.unit().world().position(),
            player.unit().world().phase_shift().clone(),
        )
    };
    let mut pet = stashed_temporary_pets()
        .lock()
        .ok()
        .and_then(|mut c| c.remove(&owner_guid))?;
    let (map_id, instance_id, pet_guid) = (map.map_id(), map.instance_id(), pet.creature().guid());
    pet.set_removed(false);
    let _ = pet.remove_from_world_like_cpp();
    {
        let world = pet.creature_mut().unit_mut().world_mut();
        world.clear_current_cell();
        let _ = world.reset_map();
        if world.set_map(map_id, instance_id).is_err() {
            world.restore_lent_map_binding_like_cpp(map_id, instance_id);
        }
        world.relocate(owner_pos);
        *world.phase_shift_mut() = owner_phase;
    }
    pet.creature_mut().set_ai_position(owner_pos);
    let _ = pet.add_to_world_like_cpp();
    let spells_bytes = build_pet_spells_message_like_cpp(&pet).to_bytes();
    map.insert_map_object_record(MapObjectRecord::new_pet(pet).ok()?)
        .ok()?;

    if let Some(player) = map.get_typed_player_mut(owner_guid) {
        player
            .pet_lifecycle_state_mut_like_cpp()
            .temporary_unsummoned_pet_number = 0;
        player.set_pet_guid_like_cpp(Some(pet_guid));
        let unit = player.unit_mut();
        unit.subsystems_mut().control.set_pet_guid(pet_guid);
        unit.subsystems_mut()
            .control
            .controlled_guids
            .insert(pet_guid);
        unit.set_minion_guid_like_cpp(Some(pet_guid));
    }
    Some(TemporaryPetTransitionOutcomeLikeCpp {
        pet_guid,
        transitioned: true,
        owner_packets: vec![spells_bytes],
        visibility_refresh_map: Some((map_id as u16, instance_id)),
    })
}

/// C++ `Player::UnsummonPetTemporaryIfAny` (`Player.cpp:26250-26263`).
pub fn unsummon_pet_temporary_if_any_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u32,
    instance_id: u32,
    owner_guid: ObjectGuid,
) -> Option<TemporaryPetTransitionOutcomeLikeCpp> {
    unsummon_pet_temporary_if_any_on_locked_map_like_cpp(
        manager.find_map_mut(map_id, instance_id)?.map_mut(),
        owner_guid,
    )
}

/// C++ `Player::ResummonPetTemporaryUnSummonedIfAny` (`Player.cpp:26265-26282`).
pub fn resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(
    manager: &mut MapManager,
    map_id: u32,
    instance_id: u32,
    owner_guid: ObjectGuid,
) -> Option<TemporaryPetTransitionOutcomeLikeCpp> {
    resummon_pet_temporary_unsummoned_if_any_on_locked_map_like_cpp(
        manager.find_map_mut(map_id, instance_id)?.map_mut(),
        owner_guid,
    )
}

pub(crate) fn run_temporary_pet_transition_from_core_like_cpp(
    core: &SessionCore,
    unsummon: bool,
) -> bool {
    let Some(owner_guid) = core.player_guid() else {
        return false;
    };
    run_temporary_pet_transition_for_owner_from_core_like_cpp(core, owner_guid, unsummon)
}

pub fn run_temporary_pet_transition_for_owner_from_core_like_cpp(
    core: &SessionCore,
    owner_guid: ObjectGuid,
    unsummon: bool,
) -> bool {
    if !unsummon
        && !stashed_temporary_pets()
            .lock()
            .is_ok_and(|c| c.contains_key(&owner_guid))
    {
        return false;
    }
    let (map_id, instance_id) = core
        .current_canonical_player_map_key_like_cpp()
        .map_or_else(
            || {
                let (m, i) = core.current_runtime_map_key_like_cpp();
                (u32::from(m), i)
            },
            |k| (k.map_id, k.instance_id),
        );
    let Some(manager) = core.canonical_map_manager.as_ref().cloned() else {
        return false;
    };
    let (outcome, mut refresh_targets) = {
        let Ok(mut guard) = manager.lock() else {
            return false;
        };
        let outcome = if unsummon {
            unsummon_pet_temporary_if_any_on_map_like_cpp(
                &mut guard,
                map_id,
                instance_id,
                owner_guid,
            )
        } else {
            resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(
                &mut guard,
                map_id,
                instance_id,
                owner_guid,
            )
        };
        let targets = if outcome
            .as_ref()
            .is_some_and(|o| o.transitioned && o.visibility_refresh_map.is_some())
        {
            guard
                .find_map(map_id, instance_id)
                .map(|m| m.map().map_reference_order_like_cpp().to_vec())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        (outcome, targets)
    };
    let Some(outcome) = outcome else { return false };
    if outcome.transitioned {
        let is_self = core.player_guid() == Some(owner_guid);
        for bytes in &outcome.owner_packets {
            if is_self {
                core.send_raw_packet(bytes);
            } else {
                let _ = send_online_packet_from_core_like_cpp(core, owner_guid, bytes.clone());
            }
        }
        if let Some((refresh_map_id, refresh_instance_id)) = outcome.visibility_refresh_map {
            if !refresh_targets.contains(&owner_guid) {
                refresh_targets.push(owner_guid);
            }
            for target_guid in refresh_targets {
                core.try_send_connected_player_command_like_cpp(
                    target_guid,
                    SessionCommand::RefreshVisibleWorldCreaturesLikeCpp(
                        RefreshVisibleWorldCreaturesLikeCppCommand {
                            map_id: refresh_map_id,
                            instance_id: refresh_instance_id,
                        },
                    ),
                );
            }
        }
    }
    outcome.transitioned
}

pub(crate) fn apply_vehicle_temporary_pet_transition_on_locked_map_like_cpp(
    map: &mut ManagedMapInnerLikeCpp,
    owner_guid: ObjectGuid,
    unsummon: bool,
    out_packets: &mut Vec<PendingControlPacketLikeCpp>,
) {
    let outcome = if unsummon {
        unsummon_pet_temporary_if_any_on_locked_map_like_cpp(map, owner_guid)
    } else {
        resummon_pet_temporary_unsummoned_if_any_on_locked_map_like_cpp(map, owner_guid)
    };
    if let Some(outcome) = outcome {
        out_packets.extend(outcome.owner_packets.into_iter().map(|bytes| {
            PendingControlPacketLikeCpp {
                recipient_guid: owner_guid,
                realm_connection: false,
                bytes,
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicle_runtime::{
        ensure_creature_vehicle_kit_on_map_like_cpp, enter_vehicle_on_map_like_cpp,
        exit_vehicle_on_map_like_cpp,
    };
    use wow_constants::{DeathState, ServerOpcodes};
    use wow_core::{Position, guid::HighGuid};
    use wow_data::vehicle::{VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT, VehicleEntry, VehicleSeatEntry};
    use wow_data::{VehicleSeatStore, VehicleStore};
    use wow_entities::{Creature, PetType};

    fn opcode(bytes: &[u8]) -> u16 {
        u16::from_le_bytes([bytes[0], bytes[1]])
    }
    fn player_mut<'a>(mgr: &'a mut MapManager, map_id: u32, guid: ObjectGuid) -> &'a mut Player {
        mgr.find_map_mut(map_id, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap()
    }

    fn spawn_owner_and_pet(
        mgr: &mut MapManager,
        map_id: u32,
        counter: i64,
        pos: Position,
        pet_num: u32,
    ) -> (ObjectGuid, ObjectGuid) {
        if mgr.find_map_mut(map_id, 0).is_none() {
            mgr.create_world_map(map_id, 0);
        }
        let owner = ObjectGuid::create_player(1, counter);
        let pet_guid =
            ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, map_id as u16, 0, 515, counter);
        let mut player = Player::new(Some(counter as u64), false);
        let u = player.unit_mut();
        u.world_mut().object_mut().create(owner);
        u.world_mut().set_map(map_id, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        u.subsystems_mut().control.set_pet_guid(pet_guid);
        u.set_minion_guid_like_cpp(Some(pet_guid));
        player.set_pet_guid_like_cpp(Some(pet_guid));
        let mut pet = Pet::new(owner, PetType::Hunter);
        pet.set_created_by_spell_id_like_cpp(883);
        let pu = pet.creature_mut().unit_mut();
        pu.world_mut().object_mut().create(pet_guid);
        pu.world_mut().object_mut().set_entry(515);
        pu.world_mut().set_map(map_id, 0).unwrap();
        pu.world_mut().relocate(pos);
        pu.set_death_state(DeathState::Alive);
        pu.subsystems_mut().control.owner_guid = Some(owner);
        pu.subsystems_mut().control.init_charm_info().pet_number = pet_num;
        pu.world_mut().object_mut().add_to_world();
        let map = mgr.find_map_mut(map_id, 0).unwrap().map_mut();
        map.insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        map.insert_map_object_record(MapObjectRecord::new_pet(pet).unwrap())
            .unwrap();
        (owner, pet_guid)
    }

    #[test]
    fn flying_unsummon_and_landing_resummon_relocates_pet_and_emits_packets() {
        let mut mgr = MapManager::default();
        let (owner, pet_guid) = spawn_owner_and_pet(
            &mut mgr,
            571,
            234_001,
            Position::new(10.0, 20.0, 5.0, 0.0),
            77,
        );
        player_mut(&mut mgr, 571, owner)
            .unit_mut()
            .set_movement_flags_like_cpp(MovementFlag::FLYING);
        assert!(is_pet_need_be_temporary_unsummoned_like_cpp(
            mgr.find_map(571, 0)
                .unwrap()
                .map()
                .get_typed_player(owner)
                .unwrap()
        ));
        let out = unsummon_pet_temporary_if_any_on_map_like_cpp(&mut mgr, 571, 0, owner)
            .expect("unsummon");
        assert!(
            out.transitioned
                && out.pet_guid == pet_guid
                && out.visibility_refresh_map == Some((571, 0))
        );
        assert_eq!(
            out.owner_packets
                .iter()
                .map(|b| opcode(b))
                .collect::<Vec<_>>(),
            vec![
                ServerOpcodes::PetSpellsMessage as u16,
                ServerOpcodes::UpdateObject as u16
            ]
        );
        let map = mgr.find_map(571, 0).unwrap().map();
        assert!(map.get_typed_pet(pet_guid).is_none());
        let p = map.get_typed_player(owner).unwrap();
        assert_eq!(
            (
                p.unit().subsystems().control.pet_guid(),
                p.pet_lifecycle_state_like_cpp()
                    .temporary_unsummoned_pet_number,
                p.pet_lifecycle_state_like_cpp().old_pet_spell
            ),
            (ObjectGuid::EMPTY, 77, 883)
        );
        let landed = Position::new(250.0, -40.0, 12.0, 1.5);
        let u = player_mut(&mut mgr, 571, owner).unit_mut();
        u.set_movement_flags_like_cpp(MovementFlag::empty());
        u.world_mut().relocate(landed);
        let res = resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(&mut mgr, 571, 0, owner)
            .expect("resummon");
        assert!(
            res.transitioned
                && res.pet_guid == pet_guid
                && res.visibility_refresh_map == Some((571, 0))
        );
        assert_eq!(
            opcode(&res.owner_packets[0]),
            ServerOpcodes::PetSpellsMessage as u16
        );
        let map = mgr.find_map(571, 0).unwrap().map();
        assert_eq!(
            map.get_typed_pet(pet_guid).unwrap().creature().position(),
            landed
        );
        assert_eq!(
            map.get_typed_player(owner)
                .unwrap()
                .pet_lifecycle_state_like_cpp()
                .temporary_unsummoned_pet_number,
            0
        );
        clear_stashed_temporary_pet_for_owner_like_cpp(owner);
    }

    #[test]
    fn dead_flying_and_taxi_guards_block_premature_resummon() {
        let mut mgr = MapManager::default();
        let (owner, pet_guid) =
            spawn_owner_and_pet(&mut mgr, 0, 234_002, Position::new(1.0, 2.0, 3.0, 0.0), 0);
        assert!(unsummon_pet_temporary_if_any_on_map_like_cpp(&mut mgr, 0, 0, owner).is_some());
        assert_eq!(
            mgr.find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_player(owner)
                .unwrap()
                .pet_lifecycle_state_like_cpp()
                .temporary_unsummoned_pet_number,
            1
        );
        player_mut(&mut mgr, 0, owner)
            .unit_mut()
            .set_movement_flags_like_cpp(MovementFlag::FLYING);
        assert!(
            resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(&mut mgr, 0, 0, owner)
                .is_none()
        );
        let u = player_mut(&mut mgr, 0, owner).unit_mut();
        u.set_movement_flags_like_cpp(MovementFlag::empty());
        u.set_death_state(DeathState::Dead);
        assert!(
            resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(&mut mgr, 0, 0, owner)
                .is_none()
        );
        let u = player_mut(&mut mgr, 0, owner).unit_mut();
        u.set_death_state(DeathState::Alive);
        u.add_unit_state(UnitState::IN_FLIGHT.bits());
        assert!(
            resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(&mut mgr, 0, 0, owner)
                .is_none()
        );
        player_mut(&mut mgr, 0, owner)
            .unit_mut()
            .clear_unit_state(UnitState::IN_FLIGHT.bits());
        assert_eq!(
            resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(&mut mgr, 0, 0, owner)
                .expect("resummon")
                .pet_guid,
            pet_guid
        );
        clear_stashed_temporary_pet_for_owner_like_cpp(owner);
    }

    #[test]
    fn vehicle_keep_pet_vs_non_keep_pet_seat_transitions() {
        let mut mgr = MapManager::default();
        let pos = Position::new(15.0, 25.0, 2.0, 0.0);
        let (owner, pet_guid) = spawn_owner_and_pet(&mut mgr, 0, 234_003, pos, 88);
        let veh_guid = ObjectGuid::create_vehicle_like_cpp(1, 0, 99_234, 234_003);
        let mut veh = Creature::new(false);
        let vu = veh.unit_mut();
        vu.world_mut().object_mut().create(veh_guid);
        vu.world_mut().object_mut().set_entry(99_234);
        vu.world_mut().set_map(0, 0).unwrap();
        vu.world_mut().relocate(pos);
        vu.set_death_state(DeathState::Alive);
        vu.world_mut().object_mut().add_to_world();
        let veh_store = VehicleStore::from_entries([VehicleEntry {
            id: 9234,
            flags: 0,
            flags_b: 0,
            seat_ids: [101, 102, 0, 0, 0, 0, 0, 0],
        }]);
        let seat_store = VehicleSeatStore::from_entries([
            VehicleSeatEntry {
                id: 101,
                attachment_offset_x: 0.0,
                attachment_offset_y: 0.0,
                attachment_offset_z: 1.0,
                flags: VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT,
                flags_b: 0,
                flags_c: 0,
            },
            VehicleSeatEntry {
                id: 102,
                attachment_offset_x: 0.0,
                attachment_offset_y: 1.0,
                attachment_offset_z: 1.0,
                flags: VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT,
                flags_b: VEHICLE_SEAT_FLAG_B_KEEP_PET,
                flags_c: 0,
            },
        ]);
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        map.insert_map_object_record(MapObjectRecord::new_creature(veh).unwrap())
            .unwrap();
        assert!(ensure_creature_vehicle_kit_on_map_like_cpp(
            map,
            veh_guid,
            9234,
            Some(&veh_store),
            Some(&seat_store)
        ));
        assert_eq!(
            enter_vehicle_on_map_like_cpp(map, owner, veh_guid, 1, None)
                .unwrap()
                .0,
            1
        );
        assert!(
            !is_pet_need_be_temporary_unsummoned_like_cpp(map.get_typed_player(owner).unwrap())
                && map.get_typed_pet(pet_guid).is_some()
        );
        assert!(exit_vehicle_on_map_like_cpp(map, owner, None).is_some());
        let (seat, enter_out) =
            enter_vehicle_on_map_like_cpp(map, owner, veh_guid, 0, None).unwrap();
        assert_eq!(seat, 0);
        assert!(
            is_pet_need_be_temporary_unsummoned_like_cpp(map.get_typed_player(owner).unwrap())
                && map.get_typed_pet(pet_guid).is_none()
        );
        assert!(
            enter_out
                .packets
                .iter()
                .any(|p| opcode(&p.bytes) == ServerOpcodes::PetSpellsMessage as u16)
        );
        assert!(
            resummon_pet_temporary_unsummoned_if_any_on_locked_map_like_cpp(map, owner).is_none()
        );
        let exit_pos = Position::new(50.0, 60.0, 3.0, 0.0);
        let exit_out = exit_vehicle_on_map_like_cpp(map, owner, Some(exit_pos)).unwrap();
        assert!(
            exit_out
                .packets
                .iter()
                .any(|p| opcode(&p.bytes) == ServerOpcodes::PetSpellsMessage as u16)
        );
        assert_eq!(
            map.get_typed_pet(pet_guid)
                .expect("pet resummoned")
                .creature()
                .position(),
            exit_pos
        );
        clear_stashed_temporary_pet_for_owner_like_cpp(owner);
    }
}
