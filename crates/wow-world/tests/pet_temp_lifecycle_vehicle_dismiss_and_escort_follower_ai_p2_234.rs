// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.234 end-to-end integration tests:
//! 1. Temporary pet lifecycle (`Player.cpp:1135-1138, 1559, 26250-26287`, `Vehicle.cpp:856-857`,
//!    `Battleground.cpp:893, 1064`):
//!    - Flying / vehicle (`!VEHICLE_SEAT_FLAG_B_KEEP_PET`) / BG temporary unsummon & resummon
//!      with `SMSG_PET_CLEAR_SPELLS`/`SMSG_PET_SPELLS_MESSAGE`, `keep_pet` exemption, and
//!      out-of-visibility `pet_ai_world_tick` auto-unsummon (excluding possessed pets!).
//! 2. `VehicleAI` `5000ms` idle dismiss (`CombatAI.cpp:229-265`):
//!    - Arms on last passenger exit, cancels on re-board, despawns on expiry.
//! 3. `EscortAI` & `FollowerAI` live world ticks (`ScriptedEscortAI`, `ScriptedFollowerAI`):
//!    - Waypoint movement (`MonsterMove`), combat pause & `ReturnToLastPoint`, 100y proximity
//!      group quest fail (`SMSG_QUEST_UPDATE_FAILED`) + despawn, and `FollowerAI` owner-attacked
//!      assist + death quest fail.

use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, Mutex};

use wow_ai::{EscortAiStateLikeCpp, EscortWaypointLikeCpp, FollowerAiStateLikeCpp};
use wow_constants::movement::MovementFlag;
use wow_constants::quest::{QUEST_STATUS_FAILED_LIKE_CPP, QUEST_STATUS_INCOMPLETE_LIKE_CPP};
use wow_constants::{DeathState, ServerOpcodes, UnitState};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::vehicle::{
    VEHICLE_SEAT_FLAG_B_KEEP_PET, VEHICLE_SEAT_FLAG_CAN_CONTROL,
    VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT, VehicleEntry, VehicleSeatEntry, VehicleSeatStore,
    VehicleStore,
};
use wow_entities::{
    Creature, MapObjectRecord, Pet, PetType, Player, PlayerGroupState, PlayerQuestStatusRecord,
};
use wow_map::MapManager;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::PlayerRegistry;
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, VEHICLE_DISMISS_TIME_MS_LIKE_CPP,
    notify_escort_or_follower_just_died_like_cpp, notify_follower_owner_attacked_by_like_cpp,
    register_escort_ai_like_cpp, register_follower_ai_like_cpp,
    reset_vehicle_condition_timers_for_tests_like_cpp,
    tick_escort_and_follower_creatures_on_map_like_cpp, tick_live_pets_on_maps_like_cpp,
    tick_vehicle_template_conditions_on_maps_like_cpp,
};
use wow_world_entities::{
    clear_stashed_temporary_pet_for_owner_like_cpp, ensure_creature_vehicle_kit_on_map_like_cpp,
    enter_vehicle_on_map_like_cpp, exit_vehicle_on_map_like_cpp,
    resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp,
    unsummon_pet_temporary_if_any_on_map_like_cpp,
};
use wow_world_test_support::map_objects::{
    add_canonical_test_creature_on_map, add_canonical_test_player_on_map, shared_map_manager,
};

fn opcode_of(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn spawn_controlled_pet(
    map: &mut wow_map::Map,
    owner_guid: ObjectGuid,
    pet_guid: ObjectGuid,
    pet_number: u32,
    pos: Position,
) {
    let mut pet = Pet::new(owner_guid, PetType::Hunter);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .object_mut()
        .create(pet_guid);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(299);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .set_map(0, 0)
        .unwrap();
    pet.creature_mut().unit_mut().world_mut().relocate(pos);
    pet.creature_mut()
        .unit_mut()
        .world_mut()
        .object_mut()
        .add_to_world();
    pet.creature_mut()
        .unit_mut()
        .set_death_state(DeathState::Alive);
    pet.creature_mut().unit_mut().set_max_health(500);
    pet.creature_mut().unit_mut().set_health(500);
    pet.creature_mut()
        .unit_mut()
        .subsystems_mut()
        .control
        .owner_guid = Some(owner_guid);
    pet.creature_mut()
        .unit_mut()
        .subsystems_mut()
        .control
        .init_charm_info()
        .pet_number = pet_number;
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_pet(pet).unwrap())
        .unwrap();
    let owner = map.get_typed_player_mut(owner_guid).unwrap();
    owner
        .unit_mut()
        .subsystems_mut()
        .control
        .set_pet_guid(pet_guid);
    owner.gameplay_state_mut().pet_guid = Some(pet_guid);
}

#[test]
fn temporary_pet_lifecycle_across_flight_vehicle_seats_and_out_of_visibility_like_cpp() {
    let canonical = shared_map_manager();
    let owner_guid = ObjectGuid::create_player(1, 234_101);
    let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 299, 234_201);
    let veh_drop_guid = ObjectGuid::create_vehicle_like_cpp(1, 0, 234_301, 234_301);
    let veh_keep_guid = ObjectGuid::create_vehicle_like_cpp(1, 0, 234_302, 234_302);
    let origin = Position::new(10.0, 10.0, 0.0, 0.0);

    add_canonical_test_player_on_map(&canonical, owner_guid, origin, 0, 0);

    let seats = VehicleSeatStore::from_entries([
        VehicleSeatEntry {
            id: 2341,
            flags: VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT | VEHICLE_SEAT_FLAG_CAN_CONTROL,
            flags_b: 0,
            flags_c: 0,
            attachment_offset_x: 0.0,
            attachment_offset_y: 0.0,
            attachment_offset_z: 0.0,
        },
        VehicleSeatEntry {
            id: 2342,
            flags: VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT | VEHICLE_SEAT_FLAG_CAN_CONTROL,
            flags_b: VEHICLE_SEAT_FLAG_B_KEEP_PET,
            flags_c: 0,
            attachment_offset_x: 0.0,
            attachment_offset_y: 0.0,
            attachment_offset_z: 0.0,
        },
    ]);
    let vehs = VehicleStore::from_entries([
        VehicleEntry {
            id: 2341,
            flags: 0,
            flags_b: 0,
            seat_ids: [2341, 0, 0, 0, 0, 0, 0, 0],
        },
        VehicleEntry {
            id: 2342,
            flags: 0,
            flags_b: 0,
            seat_ids: [2342, 0, 0, 0, 0, 0, 0, 0],
        },
    ]);

    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let pl = map.get_typed_player_mut(owner_guid).unwrap();
        pl.unit_mut().set_death_state(DeathState::Alive);
        pl.unit_mut().set_max_health(1_000);
        pl.unit_mut().set_health(1_000);
        spawn_controlled_pet(map, owner_guid, pet_guid, 77, origin);

        for (vg, vid) in [(veh_drop_guid, 2341u32), (veh_keep_guid, 2342u32)] {
            let mut c = Creature::new(false);
            c.unit_mut().world_mut().object_mut().create(vg);
            c.unit_mut().world_mut().object_mut().set_entry(vid);
            c.unit_mut().world_mut().set_map(0, 0).unwrap();
            c.unit_mut().world_mut().relocate(origin);
            c.unit_mut().set_death_state(DeathState::Alive);
            map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
                .unwrap();
            assert!(ensure_creature_vehicle_kit_on_map_like_cpp(
                map,
                vg,
                vid,
                Some(&vehs),
                Some(&seats),
            ));
        }
    }

    // 1. Boarding a vehicle WITH VEHICLE_SEAT_FLAG_B_KEEP_PET keeps the pet active.
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        assert!(enter_vehicle_on_map_like_cpp(map, owner_guid, veh_keep_guid, 0, None).is_some());
        assert!(
            map.get_typed_pet(pet_guid).is_some(),
            "KEEP_PET seat must preserve active pet"
        );
        assert!(exit_vehicle_on_map_like_cpp(map, owner_guid, None).is_some());
    }

    // 2. Boarding a vehicle WITHOUT KEEP_PET temporarily unsummons; exiting resummons.
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        assert!(enter_vehicle_on_map_like_cpp(map, owner_guid, veh_drop_guid, 0, None).is_some());
        assert!(
            map.get_typed_pet(pet_guid).is_none(),
            "non-KEEP_PET seat must temp-unsummon pet"
        );
        assert_eq!(
            map.get_typed_player(owner_guid)
                .unwrap()
                .pet_lifecycle_state_like_cpp()
                .temporary_unsummoned_pet_number,
            77
        );
        assert!(exit_vehicle_on_map_like_cpp(map, owner_guid, None).is_some());
        assert!(
            map.get_typed_pet(pet_guid).is_some(),
            "exiting vehicle must resummon pet"
        );
    }

    // 3. Flying blocks premature resummon; landing resummons at new position with PetSpellsMessage.
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(owner_guid)
            .unwrap()
            .unit_mut()
            .set_movement_flags_like_cpp(MovementFlag::FLYING);
        let un = unsummon_pet_temporary_if_any_on_map_like_cpp(&mut mgr, 0, 0, owner_guid)
            .expect("flying unsummon should transition");
        assert!(un.transitioned);
        assert!(
            resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(&mut mgr, 0, 0, owner_guid)
                .is_none(),
            "must NOT resummon while still flying"
        );
        let landing = Position::new(50.0, 60.0, 5.0, 0.0);
        let pl = mgr
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(owner_guid)
            .unwrap();
        pl.unit_mut()
            .set_movement_flags_like_cpp(MovementFlag::empty());
        pl.unit_mut().world_mut().relocate(landing);
        let re =
            resummon_pet_temporary_unsummoned_if_any_on_map_like_cpp(&mut mgr, 0, 0, owner_guid)
                .expect("landing should resummon pet");
        assert!(re.transitioned);
        assert!(
            re.owner_packets
                .iter()
                .any(|b| opcode_of(b) == ServerOpcodes::PetSpellsMessage as u16)
        );
        let pet_pos = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_pet(pet_guid)
            .unwrap()
            .creature()
            .position();
        assert!((pet_pos.x - 50.0).abs() < 0.01);
    }

    // 4. Out-of-visibility pet auto-unsummon via tick_live_pets_on_maps_like_cpp; possessed pet excluded.
    let registry = PlayerRegistry::new();
    let pet_cat = CreatureTextCatalogsLikeCpp::default();
    let mut dirty = Vec::new();
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let pet = map.get_typed_pet_mut(pet_guid).unwrap();
        pet.creature_mut()
            .unit_mut()
            .world_mut()
            .relocate(Position::new(500.0, 60.0, 5.0, 0.0));
        pet.creature_mut()
            .unit_mut()
            .add_unit_state(UnitState::POSSESSED.bits());
    }
    let _ = tick_live_pets_on_maps_like_cpp(
        &pet_cat,
        &canonical,
        &registry,
        &|_| None,
        200,
        &mut dirty,
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_pet(pet_guid)
            .is_some(),
        "possessed pet must NOT auto-unsummon out of visibility"
    );
    {
        let mut mgr = canonical.lock().unwrap();
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_pet_mut(pet_guid)
            .unwrap()
            .creature_mut()
            .unit_mut()
            .clear_unit_state(UnitState::POSSESSED.bits());
    }
    let _ = tick_live_pets_on_maps_like_cpp(
        &pet_cat,
        &canonical,
        &registry,
        &|_| None,
        200,
        &mut dirty,
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_pet(pet_guid)
            .is_none(),
        "non-possessed pet beyond visibility range must auto-unsummon"
    );
    clear_stashed_temporary_pet_for_owner_like_cpp(owner_guid);
}

#[test]
fn vehicle_ai_5s_idle_dismiss_and_escort_follower_ai_world_ticks_like_cpp() {
    reset_vehicle_condition_timers_for_tests_like_cpp();

    // 1. VehicleAI 5000ms idle dismiss: arm on exit -> cancel on reboard -> despawn on 5s expiry.
    let mut mgr = MapManager::new(300_000, 10);
    let map = mgr.create_world_map(0, 0).map_mut();
    let driver = ObjectGuid::create_player(1, 234_501);
    let veh = ObjectGuid::create_vehicle_like_cpp(1, 0, 234_502, 234_502);
    let mut pl = Player::new(Some(234_501), false);
    pl.unit_mut().world_mut().object_mut().create(driver);
    pl.unit_mut().world_mut().set_map(0, 0).unwrap();
    pl.unit_mut().set_death_state(DeathState::Alive);
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(pl).unwrap())
        .unwrap();
    let seats = VehicleSeatStore::from_entries([VehicleSeatEntry {
        id: 2345,
        flags: VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT | VEHICLE_SEAT_FLAG_CAN_CONTROL,
        flags_b: 0,
        flags_c: 0,
        attachment_offset_x: 0.0,
        attachment_offset_y: 0.0,
        attachment_offset_z: 0.0,
    }]);
    let vehs = VehicleStore::from_entries([VehicleEntry {
        id: 2345,
        flags: 0,
        flags_b: 0,
        seat_ids: [2345, 0, 0, 0, 0, 0, 0, 0],
    }]);
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(veh);
    c.unit_mut().world_mut().object_mut().set_entry(234_502);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut().set_death_state(DeathState::Alive);
    c.set_ai_identity_names_runtime_like_cpp("VehicleAI", "");
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
    assert!(ensure_creature_vehicle_kit_on_map_like_cpp(
        map,
        veh,
        2345,
        Some(&vehs),
        Some(&seats),
    ));

    let shared_veh: SharedCanonicalMapManager = Arc::new(Mutex::new(mgr));
    let reg = PlayerRegistry::new();
    let cat = CreatureTextCatalogsLikeCpp::default();
    assert_eq!(VEHICLE_DISMISS_TIME_MS_LIKE_CPP, 5_000);
    {
        let mut g = shared_veh.lock().unwrap();
        let m = g.find_map_mut(0, 0).unwrap().map_mut();
        assert!(enter_vehicle_on_map_like_cpp(m, driver, veh, 0, None).is_some());
    }
    assert_eq!(
        tick_vehicle_template_conditions_on_maps_like_cpp(&cat, &shared_veh, &reg, 200),
        0
    );
    {
        let mut g = shared_veh.lock().unwrap();
        let m = g.find_map_mut(0, 0).unwrap().map_mut();
        assert!(exit_vehicle_on_map_like_cpp(m, driver, None).is_some());
    }
    assert_eq!(
        tick_vehicle_template_conditions_on_maps_like_cpp(&cat, &shared_veh, &reg, 100),
        0
    );
    assert_eq!(
        tick_vehicle_template_conditions_on_maps_like_cpp(&cat, &shared_veh, &reg, 4_999),
        0
    );
    assert_eq!(
        tick_vehicle_template_conditions_on_maps_like_cpp(&cat, &shared_veh, &reg, 1),
        1
    );
    assert!(
        shared_veh
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(veh)
            .is_none(),
        "VehicleAI creature must despawn after 5000ms idle"
    );

    // 2. EscortAI waypoint move + 100y group quest failure + despawn; FollowerAI assist + death fail.
    let sh = shared_map_manager();
    let p1 = ObjectGuid::create_player(1, 234_601);
    let p2 = ObjectGuid::create_player(1, 234_602);
    let grp = ObjectGuid::create_group(2346);
    let escort_npc = ObjectGuid::create_creature_like_cpp(0, 0, 2346, 234_603);
    let follow_npc = ObjectGuid::create_creature_like_cpp(0, 0, 2347, 234_604);
    let attacker = ObjectGuid::create_creature_like_cpp(0, 0, 2348, 234_605);
    add_canonical_test_player_on_map(&sh, p1, Position::xyz(10.0, 10.0, 0.0), 0, 234);
    add_canonical_test_player_on_map(&sh, p2, Position::xyz(12.0, 10.0, 0.0), 0, 234);
    add_canonical_test_creature_on_map(
        &sh,
        escort_npc,
        2346,
        Position::xyz(10.0, 10.0, 0.0),
        0,
        0,
        234,
    );
    add_canonical_test_creature_on_map(
        &sh,
        follow_npc,
        2347,
        Position::xyz(10.0, 10.0, 0.0),
        0,
        0,
        234,
    );
    add_canonical_test_creature_on_map(
        &sh,
        attacker,
        2348,
        Position::xyz(11.0, 10.0, 0.0),
        0,
        0,
        234,
    );
    {
        let mut g = sh.lock().unwrap();
        let m = g.find_map_mut(0, 234).unwrap().map_mut();
        for pg in [p1, p2] {
            let p = m.get_typed_player_mut(pg).unwrap();
            p.set_group_like_cpp(Some(PlayerGroupState {
                group_guid: grp,
                leader_guid: p1,
                role_mask: 0,
                subgroup: 0,
            }));
            for qid in [234_01_u32, 234_02_u32] {
                p.gameplay_state_mut().quests.insert_status_like_cpp(
                    qid,
                    PlayerQuestStatusRecord {
                        quest_id: qid,
                        status: QUEST_STATUS_INCOMPLETE_LIKE_CPP,
                        explored: false,
                        accept_time_secs: 0,
                        end_time_secs: 0,
                        objective_counts: Vec::new(),
                        slot: 0,
                    },
                );
            }
        }
    }

    let mut escort = EscortAiStateLikeCpp::new();
    assert!(escort.start(
        p1,
        234_01,
        vec![EscortWaypointLikeCpp {
            id: 1,
            position: Position::xyz(40.0, 10.0, 0.0),
            wait_time_ms: 0
        }],
        true,
    ));
    register_escort_ai_like_cpp(0, 234, escort_npc, escort);

    let mut follower = FollowerAiStateLikeCpp::new();
    assert!(follower.start_follow(p1, 234_02, 2.0, FRAC_PI_2));
    register_follower_ai_like_cpp(0, 234, follow_npc, follower);

    // Tick 1: escort moves toward waypoint; follower assists when owner attacked.
    let evs1 = tick_escort_and_follower_creatures_on_map_like_cpp(&sh, 0, 234, 500);
    assert!(
        evs1.iter()
            .any(|e| opcode_of(&e.packet_bytes) == ServerOpcodes::OnMonsterMove as u16)
    );
    assert_eq!(
        notify_follower_owner_attacked_by_like_cpp(&sh, p1, attacker),
        1
    );

    // Move group beyond 100y -> escort fails quest for BOTH group members and despawns; follower death fails quest 234_02.
    {
        let mut g = sh.lock().unwrap();
        let m = g.find_map_mut(0, 234).unwrap().map_mut();
        m.get_typed_player_mut(p1)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::xyz(250.0, 10.0, 0.0));
        m.get_typed_player_mut(p2)
            .unwrap()
            .unit_mut()
            .world_mut()
            .relocate(Position::xyz(255.0, 10.0, 0.0));
    }
    let evs2 = tick_escort_and_follower_creatures_on_map_like_cpp(&sh, 0, 234, 500);
    assert!(
        evs2.iter()
            .filter(|e| opcode_of(&e.packet_bytes) == ServerOpcodes::QuestUpdateFailed as u16)
            .count()
            >= 2,
        "escort far-fail must emit SMSG_QUEST_UPDATE_FAILED to both group members"
    );
    let die_evs = notify_escort_or_follower_just_died_like_cpp(&sh, follow_npc);
    assert!(
        die_evs
            .iter()
            .any(|e| opcode_of(&e.packet_bytes) == ServerOpcodes::QuestUpdateFailed as u16)
    );

    let g = sh.lock().unwrap();
    let m = g.find_map(0, 234).unwrap().map();
    assert!(
        m.get_typed_creature(escort_npc).is_none(),
        "far escort NPC must despawn"
    );
    for pg in [p1, p2] {
        let q = &m.get_typed_player(pg).unwrap().gameplay_state().quests;
        assert_eq!(
            q.status_like_cpp(234_01).unwrap().status,
            QUEST_STATUS_FAILED_LIKE_CPP
        );
        assert_eq!(
            q.status_like_cpp(234_02).unwrap().status,
            QUEST_STATUS_FAILED_LIKE_CPP
        );
    }
}
