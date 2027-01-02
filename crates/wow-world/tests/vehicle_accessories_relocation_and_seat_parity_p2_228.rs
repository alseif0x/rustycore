// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.228 end-to-end integration tests:
//! 1. Live `Vehicle::InstallAllAccessories`, `Vehicle::ApplyAllImmunities`, `Vehicle::Reset(evading)`,
//!    stationary BG cannon root (`160`), Salvaged Chopper (`335`) immunity override, and
//!    `UNIT_MASK_ACCESSORY` minion despawn on eject/uninstall (`Vehicle.cpp:52-57, 85-97, 138-215, 381-405`).
//! 2. Live `Vehicle::RelocatePassengers` across player multi-passenger mount movement,
//!    controlled creature vehicle movement, and `HandleMoveChangeVehicleSeats` (`VehicleHandler.cpp:92`).
//! 3. Seat displacement (`Vehicle.cpp:468-473`), strict `CanEnterOrExit()` exit gate
//!    (`VehicleHandler.cpp:184`), seat-switch `DISABLE_GRAVITY`/`UNINTERACTIBLE` reconciliation &
//!    prior-flag preservation (`Vehicle.cpp:510-516, 823-824`), `SMSG_BREAK_TARGET` (`Vehicle.cpp:886`),
//!    and flying-exit `VEHICLE_SPELL_PARACHUTE` (`45472`, `Vehicle.cpp:532-533`).
//! 4. Battleground flag drop on vehicle boarding (`Vehicle.cpp:850-851`) and live SmartAI
//!    `SMART_EVENT_PASSENGER_BOARDED` (`27`) / `SMART_EVENT_PASSENGER_REMOVED` (`28`) dispatch
//!    (`SmartAI.cpp:665-668`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_ai::{SmartScriptHolder, SmartScriptStore, SmartScriptType};
use wow_constants::movement::MovementFlag;
use wow_constants::unit::NPCFlags1;
use wow_constants::vehicle::VehicleSpell;
use wow_constants::{DeathState, ServerOpcodes, TypeId, UnitFlags, UnitState};
use wow_core::{ObjectGuid, Position};
use wow_data::vehicle::{
    VEHICLE_SEAT_FLAG_CAN_CONTROL, VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT,
    VEHICLE_SEAT_FLAG_CAN_SWITCH, VEHICLE_SEAT_FLAG_DISABLE_GRAVITY,
    VEHICLE_SEAT_FLAG_PASSENGER_NOT_SELECTABLE,
};
use wow_data::{
    MapEntry, MapStore, VehicleAccessoryStoreLikeCpp, VehicleEntry, VehicleSeatEntry,
    VehicleSeatStore, VehicleStore,
};
use wow_entities::{
    Creature, CreatureAddToWorldVehicleResetContextLikeCpp, MapObjectRecord, Player,
    UNIT_MASK_ACCESSORY, Vehicle, VehicleAccessory, VehicleSeatAddon, VehicleSeatInfo,
};

// C++ `Vehicle::ApplyAllImmunities` (`Vehicle.cpp:161-215`) numeric spell/aura/mechanic IDs.
const SPELL_EFFECT_HEAL_LIKE_CPP: i32 = 10;
const SPELL_EFFECT_KNOCK_BACK_LIKE_CPP: i32 = 98;
const SPELL_AURA_MOD_DECREASE_SPEED_LIKE_CPP: i32 = 33;
const SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN_LIKE_CPP: i32 = 87;
const MECHANIC_BANISH_LIKE_CPP: i32 = 18;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, register_live_creature_text_catalogs_like_cpp,
};
use wow_world_entities::{
    change_vehicle_seat_from_core_like_cpp, ensure_creature_vehicle_kit_on_map_like_cpp,
    enter_vehicle_from_core_like_cpp, enter_vehicle_on_map_like_cpp,
    exit_vehicle_from_core_like_cpp, exit_vehicle_on_map_like_cpp,
    install_player_mount_accessories_from_core_like_cpp,
    relocate_vehicle_passengers_from_core_like_cpp, reset_creature_vehicle_on_map_like_cpp,
    uninstall_vehicle_and_eject_all_from_core_like_cpp,
    uninstall_vehicle_and_eject_all_on_map_like_cpp,
    update_vehicle_base_movement_and_relocate_from_core_like_cpp,
};
use wow_world_instances::{
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BgTeamLikeCpp, bg_runtime_wsg_capture_flag_like_cpp,
    bg_runtime_wsg_drop_flag_like_cpp, bg_runtime_wsg_interact_flag_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

fn seat_entry(id: u32, flags: i32, flags_b: i32, ox: f32, oy: f32, oz: f32) -> VehicleSeatEntry {
    VehicleSeatEntry {
        id,
        flags,
        flags_b,
        flags_c: 0,
        attachment_offset_x: ox,
        attachment_offset_y: oy,
        attachment_offset_z: oz,
    }
}

fn vehicle_entry(id: u32, seat_ids: [u16; 8]) -> VehicleEntry {
    VehicleEntry {
        id,
        flags: 0,
        flags_b: 0,
        seat_ids,
    }
}

fn spawn_test_creature_vehicle(
    map: &mut wow_map::ManagedMapInnerLikeCpp,
    map_id: u16,
    instance_id: u32,
    entry: u32,
    low_guid: i64,
    pos: Position,
    vehicle_id: u32,
    veh_store: &VehicleStore,
    seat_store: &VehicleSeatStore,
    reset_ctx: Option<CreatureAddToWorldVehicleResetContextLikeCpp>,
) -> ObjectGuid {
    let guid = ObjectGuid::create_vehicle_like_cpp(1, map_id, entry, low_guid);
    let mut creature = Creature::new(false);
    creature.unit_mut().world_mut().object_mut().create(guid);
    creature
        .unit_mut()
        .world_mut()
        .object_mut()
        .set_entry(entry);
    creature
        .unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .unwrap();
    creature.unit_mut().world_mut().relocate(pos);
    creature.set_ai_home_position(pos);
    creature.set_faction(35);
    creature.unit_mut().set_max_health(10_000);
    creature.unit_mut().set_health(10_000);
    creature.set_add_to_world_vehicle_reset_context_like_cpp(reset_ctx);
    let record = MapObjectRecord::new_creature(creature).unwrap();
    map.add_map_object_record_to_map_like_cpp(record).unwrap();
    assert!(ensure_creature_vehicle_kit_on_map_like_cpp(
        map,
        guid,
        vehicle_id,
        Some(veh_store),
        Some(seat_store),
    ));
    guid
}

struct SpawnedPlayer {
    session: WorldSession,
    inst_rx: flume::Receiver<Vec<u8>>,
    realm_rx: flume::Receiver<Vec<u8>>,
    guid: ObjectGuid,
}

fn spawn_test_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    map_id: u16,
    instance_id: u32,
    pos: Position,
) -> SpawnedPlayer {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_faction(1);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(u32::from(map_id), instance_id).is_none() {
            g.create_world_map(u32::from(map_id), instance_id);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(u32::from(map_id), instance_id), pos)
            .unwrap();
        h
    };
    let (tx_inst, inst_rx) = flume::bounded(256);
    let (tx_realm, realm_rx) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::new(MapStore::from_entries([
        MapEntry {
            id: 0,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
            instance_type: 3,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        account_id,
        0,
        0,
        1,
        1,
        0,
        2,
        "enUS",
        Some(handle),
    );
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
            command_tx: cmd_tx,
            session_phase_tx: detached_session_phase_rail_like_cpp(),
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );

    SpawnedPlayer {
        session,
        inst_rx,
        realm_rx,
        guid,
    }
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<Option<ServerOpcodes>> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        out.push(WorldPacket::from_bytes(&raw).server_opcode());
    }
    out
}

#[test]
fn vehicle_install_all_accessories_evade_reset_and_minion_teardown_like_cpp() {
    let canonical = shared_map_manager();
    let seat_store = VehicleSeatStore::from_entries([
        seat_entry(
            100,
            VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT | VEHICLE_SEAT_FLAG_CAN_CONTROL,
            0,
            0.0,
            0.0,
            1.0,
        ),
        seat_entry(101, 0, 0, 1.0, 2.0, 0.5),
        seat_entry(102, 0, 0, -1.0, 2.0, 0.5),
    ]);
    let veh_store = VehicleStore::from_entries([
        vehicle_entry(335, [100, 101, 102, 0, 0, 0, 0, 0]),
        vehicle_entry(160, [100, 0, 0, 0, 0, 0, 0, 0]),
    ]);

    let mut mgr = canonical.lock().unwrap();
    mgr.create_world_map(0, 0);
    let map = mgr.find_map_mut(0, 0).unwrap().map_mut();

    // 1. Salvaged Chopper (335, mechanical non-boss) with minion on seat 1 and non-minion on seat 2.
    let reset_ctx = CreatureAddToWorldVehicleResetContextLikeCpp {
        is_mechanical_creature: true,
        is_world_boss: false,
        accessories: vec![
            VehicleAccessory {
                accessory_entry: 33062,
                is_minion: true,
                summoned_type: 6,
                seat_id: 1,
                summon_time_ms: 0,
            },
            VehicleAccessory {
                accessory_entry: 33063,
                is_minion: false,
                summoned_type: 6,
                seat_id: 2,
                summon_time_ms: 0,
            },
        ],
    };
    let chopper_guid = spawn_test_creature_vehicle(
        map,
        0,
        0,
        33062,
        10,
        Position::new(10.0, 20.0, 5.0, 0.0),
        335,
        &veh_store,
        &seat_store,
        Some(reset_ctx),
    );
    let initial_reset =
        reset_creature_vehicle_on_map_like_cpp(map, chopper_guid, false, 1, 0, 0, None).unwrap();
    assert_eq!(initial_reset.accessory_install.spawned_accessories.len(), 2);

    // Check ApplyAllImmunities on Salvaged Chopper (335):
    // - Knockback & Heal & Banish immune
    // - SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN (87) explicitly REMOVED for vehicle 335 (`Vehicle.cpp:207-211`)
    {
        let c = map.get_typed_creature(chopper_guid).unwrap();
        let veh = &c.unit().subsystems().vehicle;
        assert!(veh.is_vehicle_immune_to_effect_like_cpp(SPELL_EFFECT_KNOCK_BACK_LIKE_CPP));
        assert!(veh.is_vehicle_immune_to_effect_like_cpp(SPELL_EFFECT_HEAL_LIKE_CPP));
        assert!(veh.is_vehicle_immune_to_mechanic_like_cpp(MECHANIC_BANISH_LIKE_CPP));
        assert!(!veh.is_vehicle_immune_to_aura_state_like_cpp(
            SPELL_AURA_MOD_DAMAGE_PERCENT_TAKEN_LIKE_CPP
        ));
        assert_ne!(c.npc_flags() & NPCFlags1::SPELL_CLICK.bits(), 0);
    }

    let minion_guid = initial_reset.accessory_install.spawned_accessories[0].1;
    let non_minion_guid = initial_reset.accessory_install.spawned_accessories[1].1;
    assert!(
        map.get_typed_creature(minion_guid)
            .unwrap()
            .has_unit_type_mask_like_cpp(UNIT_MASK_ACCESSORY)
    );
    assert!(
        !map.get_typed_creature(non_minion_guid)
            .unwrap()
            .has_unit_type_mask_like_cpp(UNIT_MASK_ACCESSORY)
    );

    // Eject both accessories: minion is despawned from map, non-minion remains on map.
    let _ = exit_vehicle_on_map_like_cpp(map, minion_guid, None).unwrap();
    let _ = exit_vehicle_on_map_like_cpp(map, non_minion_guid, None).unwrap();
    assert!(map.get_typed_creature(minion_guid).is_none());
    assert!(map.get_typed_creature(non_minion_guid).is_some());

    // Evade reset (`Vehicle::Reset(true)`): ONLY reinstalls minion on seat 1 (not non-minion seat 2).
    let evade_reset =
        reset_creature_vehicle_on_map_like_cpp(map, chopper_guid, true, 1, 0, 0, None).unwrap();
    assert_eq!(evade_reset.accessory_install.spawned_accessories.len(), 1);
    assert_eq!(evade_reset.accessory_install.spawned_accessories[0].0, 1);
    let respawned_minion = evade_reset.accessory_install.spawned_accessories[0].1;

    // Second evade reset is idempotent (live minion already seated on seat 1).
    let evade_again =
        reset_creature_vehicle_on_map_like_cpp(map, chopper_guid, true, 1, 0, 0, None).unwrap();
    assert!(evade_again.accessory_install.spawned_accessories.is_empty());

    // Uninstall ejects & despawns minion and clears UNIT_NPC_FLAG_SPELLCLICK.
    let _ = uninstall_vehicle_and_eject_all_on_map_like_cpp(map, chopper_guid);
    assert!(map.get_typed_creature(respawned_minion).is_none());
    assert_eq!(
        map.get_typed_creature(chopper_guid).unwrap().npc_flags() & NPCFlags1::SPELL_CLICK.bits(),
        0
    );

    // 2. Stationary BG Cannon (160, SotA): rooted + slow-immune (`Vehicle.cpp:198-206`).
    let cannon_guid = spawn_test_creature_vehicle(
        map,
        0,
        0,
        27894,
        11,
        Position::new(50.0, 50.0, 0.0, 0.0),
        160,
        &veh_store,
        &seat_store,
        None,
    );
    let cannon_reset =
        reset_creature_vehicle_on_map_like_cpp(map, cannon_guid, false, 1, 0, 0, None).unwrap();
    assert!(cannon_reset.immunity_plan.root);
    let cannon = map.get_typed_creature(cannon_guid).unwrap();
    assert!(cannon.unit().has_unit_state(UnitState::ROOT.bits()));
    assert!(
        cannon
            .unit()
            .movement_flags_like_cpp()
            .contains(MovementFlag::ROOT)
    );
    assert!(
        cannon
            .unit()
            .subsystems()
            .vehicle
            .is_vehicle_immune_to_aura_state_like_cpp(SPELL_AURA_MOD_DECREASE_SPEED_LIKE_CPP)
    );
}

#[test]
fn vehicle_relocate_passengers_on_player_mount_and_creature_movement_like_cpp() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let start_pos = Position::new(10.0, 20.0, 5.0, 0.0);

    let owner = spawn_test_player(&canonical, &registry, 1, 100, "MountOwner", 0, 0, start_pos);
    let rider = spawn_test_player(&canonical, &registry, 2, 101, "MountRider", 0, 0, start_pos);

    // Install a 2-seat multi-passenger mount kit on MountOwner (seat 0 usable, seat 1 vendor minion).
    {
        let seat0 = VehicleSeatInfo {
            id: 200,
            attachment_offset: Position::new(2.0, 0.0, 1.0, 0.0),
            can_enter_or_exit: true,
            usable_by_override: false,
            can_control: false,
            can_switch_from_seat: false,
            ejectable: false,
            disables_gravity: false,
            passenger_not_selectable: false,
            keep_pet: false,
        };
        let seat1 = VehicleSeatInfo {
            id: 201,
            attachment_offset: Position::new(-2.0, 0.0, 1.0, 0.0),
            can_enter_or_exit: false,
            usable_by_override: false,
            can_control: false,
            can_switch_from_seat: false,
            ejectable: false,
            disables_gravity: false,
            passenger_not_selectable: false,
            keep_pet: false,
        };

        let mut kit = Vehicle::new(
            owner.guid,
            TypeId::Player,
            start_pos,
            318,
            32633,
            vec![
                (0, seat0, VehicleSeatAddon::default()),
                (1, seat1, VehicleSeatAddon::default()),
            ],
        );
        kit.install();
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let p = map.get_typed_player_mut(owner.guid).unwrap();
        p.unit_mut().subsystems_mut().vehicle.kit = Some(wow_entities::VehicleKitState {
            kit_id: 318,
            active: true,
            installed: true,
            vehicle: Some(kit),
        });
    }

    let acc_store = VehicleAccessoryStoreLikeCpp::from_parts(
        vec![],
        vec![(
            32633,
            vec![VehicleAccessory {
                accessory_entry: 32641,
                is_minion: true,
                summoned_type: 6,
                seat_id: 1,
                summon_time_ms: 0,
            }],
        )],
    );
    let spawned = install_player_mount_accessories_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&owner.session),
        None,
        Some(&acc_store),
        32633,
    );
    assert_eq!(spawned.len(), 1);
    let vendor_guid = spawned[0].1;

    // Owner has UNIT_NPC_FLAG_PLAYER_VEHICLE while seat 0 is open.
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let flags = map
            .get_typed_player(owner.guid)
            .unwrap()
            .unit()
            .npc_flags_like_cpp()[0];
        assert_ne!(flags & NPCFlags1::PLAYER_VEHICLE.bits(), 0);
    }

    // Rider boards seat 0 -> usable seats becomes 0 -> PLAYER_VEHICLE flag cleared!
    let seated = enter_vehicle_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&rider.session),
        None,
        None,
        None,
        rider.guid,
        owner.guid,
        -1,
    );
    assert_eq!(seated, Some(0));
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let flags = map
            .get_typed_player(owner.guid)
            .unwrap()
            .unit()
            .npc_flags_like_cpp()[0];
        assert_eq!(flags & NPCFlags1::PLAYER_VEHICLE.bits(), 0);
    }

    // Relocate MountOwner to (100, 50, 10, 0) -> Rider & Vendor both relocate with offsets!
    let moved_pos = Position::new(100.0, 50.0, 10.0, 0.0);
    let relocated = relocate_vehicle_passengers_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&owner.session),
        owner.guid,
        moved_pos,
    );
    assert_eq!(relocated.len(), 2);
    for &(p_guid, p_pos) in &relocated {
        if p_guid.is_player() {
            assert!(registry.update_placement_position_like_cpp(p_guid, p_pos));
        }
    }
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let rider_pos = map
            .get_typed_player(rider.guid)
            .unwrap()
            .unit()
            .world()
            .position();
        let vendor_pos = map.get_typed_creature(vendor_guid).unwrap().position();
        assert!((rider_pos.x - 102.0).abs() < 0.01);
        assert!((rider_pos.y - 50.0).abs() < 0.01);
        assert!((rider_pos.z - 11.0).abs() < 0.01);
        assert!((vendor_pos.x - 98.0).abs() < 0.01);
        assert!((vendor_pos.z - 11.0).abs() < 0.01);
    }
    let reg_pos = registry
        .vehicle_interaction_snapshot(rider.guid)
        .unwrap()
        .position;
    assert!((reg_pos.x - 102.0).abs() < 0.01);

    // HandleMoveChangeVehicleSeats base movement helper updates vehicle base + passengers.
    let shifted_pos = Position::new(200.0, 60.0, 12.0, 0.0);
    assert!(
        update_vehicle_base_movement_and_relocate_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&rider.session),
            owner.guid,
            shifted_pos,
            MovementFlag::FORWARD,
            1234,
        )
        .is_some()
    );
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(
            (map.get_typed_player(rider.guid)
                .unwrap()
                .unit()
                .world()
                .position()
                .x
                - 202.0)
                .abs()
                < 0.01
        );
    }

    // Dismount uninstalls kit, ejects Rider, and despawns Vendor minion accessory!
    uninstall_vehicle_and_eject_all_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&owner.session),
        owner.guid,
    );
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        assert!(map.get_typed_creature(vendor_guid).is_none());
        assert!(
            map.get_typed_player(rider.guid)
                .unwrap()
                .unit()
                .subsystems()
                .vehicle
                .vehicle_guid
                .is_none()
        );
    }
}

#[test]
fn vehicle_seat_displacement_flag_reconciliation_break_target_parachute_and_strict_exit_like_cpp() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let pos = Position::new(0.0, 0.0, 50.0, 0.0);

    let p_a = spawn_test_player(&canonical, &registry, 10, 200, "PilotA", 0, 0, pos);
    let p_b = spawn_test_player(&canonical, &registry, 11, 201, "PilotB", 0, 0, pos);

    // Pre-mark PilotA with UNINTERACTIBLE to verify prior flag preservation (`Vehicle.cpp:515, 823`).
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let u = map.get_typed_player_mut(p_a.guid).unwrap().unit_mut();
        let f = u.unit_flags_like_cpp();
        u.set_unit_flags_like_cpp(f | UnitFlags::UNINTERACTIBLE);
    }

    let seat_store = VehicleSeatStore::from_entries([
        // Seat 0: CanSwitch + DisableGravity + NotSelectable, NO CanEnterOrExit (`DB2Structure.h:4472`)!
        seat_entry(
            300,
            VEHICLE_SEAT_FLAG_CAN_SWITCH
                | VEHICLE_SEAT_FLAG_DISABLE_GRAVITY
                | VEHICLE_SEAT_FLAG_PASSENGER_NOT_SELECTABLE,
            0,
            0.0,
            0.0,
            0.0,
        ),
        // Seat 1: CanEnterOrExit + CanControl + CanSwitch, NO gravity/uninteractible!
        seat_entry(
            301,
            VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT
                | VEHICLE_SEAT_FLAG_CAN_CONTROL
                | VEHICLE_SEAT_FLAG_CAN_SWITCH,
            0,
            3.0,
            0.0,
            0.0,
        ),
    ]);
    let veh_store = VehicleStore::from_entries([vehicle_entry(900, [300, 301, 0, 0, 0, 0, 0, 0])]);
    let veh_guid = {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        spawn_test_creature_vehicle(map, 0, 0, 9900, 20, pos, 900, &veh_store, &seat_store, None)
    };

    // PilotA boards seat 0 directly.
    assert_eq!(
        enter_vehicle_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&p_a.session),
            None,
            Some(&veh_store),
            Some(&seat_store),
            p_a.guid,
            veh_guid,
            0,
        ),
        Some(0)
    );
    let a_ops = drain_opcodes(&p_a.inst_rx);
    let a_realm_ops = drain_opcodes(&p_a.realm_rx);
    assert!(a_ops.contains(&Some(ServerOpcodes::OnCancelExpectedRideVehicleAura)));
    // C++ `Opcodes.cpp:1178`: `SMSG_BREAK_TARGET` uses `CONNECTION_TYPE_REALM`.
    assert!(a_realm_ops.contains(&Some(ServerOpcodes::BreakTarget)));

    // Strict HandleRequestVehicleExit: seat 0 lacks CanEnterOrExit -> REJECTED (`VehicleHandler.cpp:184`)!
    assert!(!exit_vehicle_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&p_a.session),
        p_a.guid,
        true,
        None,
    ));

    // PilotB explicitly boards occupied seat 0 -> PilotA is DISPLACED & cleaned up!
    assert_eq!(
        enter_vehicle_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&p_b.session),
            None,
            Some(&veh_store),
            Some(&seat_store),
            p_b.guid,
            veh_guid,
            0,
        ),
        Some(0)
    );
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let pa = map.get_typed_player(p_a.guid).unwrap();
        assert!(pa.unit().subsystems().vehicle.vehicle_guid.is_none());
        // DISABLE_GRAVITY cleared (not set prior), UNINTERACTIBLE PRESERVED (was set prior!).
        assert!(
            !pa.unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::DISABLE_GRAVITY)
        );
        assert!(
            pa.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::UNINTERACTIBLE)
        );
        let pb = map.get_typed_player(p_b.guid).unwrap();
        assert!(
            pb.unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::DISABLE_GRAVITY)
        );
        assert!(
            pb.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::UNINTERACTIBLE)
        );
    }
    let _ = drain_opcodes(&p_b.inst_rx);
    let _ = drain_opcodes(&p_b.realm_rx);

    // PilotB switches seat 0 -> seat 1: gains control (`ControlUpdate`), clears DISABLE_GRAVITY & UNINTERACTIBLE, emits BreakTarget!
    assert_eq!(
        change_vehicle_seat_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&p_b.session),
            None,
            p_b.guid,
            1,
            true,
        ),
        Some(1)
    );
    let _ = drain_opcodes(&p_b.inst_rx);
    let b_realm_ops = drain_opcodes(&p_b.realm_rx);
    assert!(b_realm_ops.contains(&Some(ServerOpcodes::BreakTarget)));
    assert!(b_realm_ops.contains(&Some(ServerOpcodes::ControlUpdate)));
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let pb = map.get_typed_player_mut(p_b.guid).unwrap();
        assert!(
            !pb.unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::DISABLE_GRAVITY)
        );
        assert!(
            !pb.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::UNINTERACTIBLE)
        );
        // Mark PilotB flying to verify VEHICLE_SPELL_PARACHUTE (45472) cast on exit.
        let mf = pb.unit().movement_flags_like_cpp() | MovementFlag::FLYING;
        pb.unit_mut().set_movement_flags_like_cpp(mf);
    }

    // Exit from seat 1 (CanEnterOrExit = true) while flying -> Parachute 45472 + SLOW_FALL!
    assert!(exit_vehicle_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&p_b.session),
        p_b.guid,
        true,
        None,
    ));
    assert!(drain_opcodes(&p_b.inst_rx).contains(&Some(ServerOpcodes::AuraUpdate)));
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(0, 0).unwrap().map();
        let pb = map.get_typed_player(p_b.guid).unwrap();
        assert!(
            pb.unit()
                .movement_flags_like_cpp()
                .contains(MovementFlag::FALLING_SLOW)
        );
        assert!(
            pb.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == VehicleSpell::Parachute as i32)
        );
    }
}

#[test]
fn vehicle_boarding_drops_bg_flag_and_dispatches_smartai_passenger_events_like_cpp() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let bg_map = BG_MAP_WARSONG_GULCH_LIKE_CPP;
    let instance_id = 777;
    let pos = Position::new(1000.0, 1400.0, 340.0, 0.0);

    let carrier = spawn_test_player(
        &canonical,
        &registry,
        50,
        500,
        "FlagCarrier",
        bg_map,
        instance_id,
        pos,
    );

    // Seed WSG BG match (auto-registers BG flag-drop hook!) and have carrier pick up Horde flag.
    let picked = bg_runtime_wsg_interact_flag_like_cpp(
        instance_id,
        carrier.guid,
        BgTeamLikeCpp::Alliance,
        BgTeamLikeCpp::Horde,
    )
    .expect("WSG flag pickup succeeds");
    assert!(picked.is_some());

    // Seed SmartScript store with SMART_EVENT_PASSENGER_BOARDED (27) and PASSENGER_REMOVED (28).
    let entry_id: u32 = 44556;
    let boarded_row = SmartScriptHolder {
        entry_or_guid: i64::from(entry_id),
        source_type: SmartScriptType::Creature,
        event_id: 0,
        link: 0,
        difficulties: Vec::new(),
        event_type: 27, // SMART_EVENT_PASSENGER_BOARDED
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0, 0, 0, 0, 0],
        event_param_string: String::new(),
        action_type: 2, // SMART_ACTION_SET_FACTION
        action_params: [35, 0, 0, 0, 0, 0, 0],
        target_type: 1, // SELF
        target_params: [0, 0, 0, 0],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let removed_row = SmartScriptHolder {
        event_id: 1,
        event_type: 28, // SMART_EVENT_PASSENGER_REMOVED
        action_params: [14, 0, 0, 0, 0, 0, 0],
        ..boarded_row.clone()
    };
    let smart_store = SmartScriptStore::from_rows(vec![boarded_row, removed_row]);
    let mut text_cats = CreatureTextCatalogsLikeCpp::default();
    text_cats.smart_scripts = Arc::new(smart_store);
    register_live_creature_text_catalogs_like_cpp(Arc::new(text_cats));

    let seat_store = VehicleSeatStore::from_entries([seat_entry(
        400,
        VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT,
        0,
        0.0,
        0.0,
        0.0,
    )]);
    let veh_store = VehicleStore::from_entries([vehicle_entry(950, [400, 0, 0, 0, 0, 0, 0, 0])]);
    let veh_guid = {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr
            .find_map_mut(u32::from(bg_map), instance_id)
            .unwrap()
            .map_mut();
        spawn_test_creature_vehicle(
            map,
            bg_map,
            instance_id,
            entry_id,
            30,
            pos,
            950,
            &veh_store,
            &seat_store,
            None,
        )
    };

    // Board creature vehicle -> drops WSG flag AND fires SMART_EVENT_PASSENGER_BOARDED (27)!
    assert_eq!(
        enter_vehicle_from_core_like_cpp(
            SessionHubHostLikeCpp::core(&carrier.session),
            None,
            Some(&veh_store),
            Some(&seat_store),
            carrier.guid,
            veh_guid,
            -1,
        ),
        Some(0)
    );
    assert_eq!(
        bg_runtime_wsg_drop_flag_like_cpp(instance_id, carrier.guid),
        None
    );
    assert!(!bg_runtime_wsg_capture_flag_like_cpp(
        instance_id,
        carrier.guid,
        BgTeamLikeCpp::Alliance,
    ));
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(u32::from(bg_map), instance_id).unwrap().map();
        let c = map.get_typed_creature(veh_guid).unwrap();
        assert_eq!(c.faction(), 35);
    }

    // Exit creature vehicle -> fires SMART_EVENT_PASSENGER_REMOVED (28)!
    assert!(exit_vehicle_from_core_like_cpp(
        SessionHubHostLikeCpp::core(&carrier.session),
        carrier.guid,
        true,
        None,
    ));
    {
        let mgr = canonical.lock().unwrap();
        let map = mgr.find_map(u32::from(bg_map), instance_id).unwrap().map();
        let c = map.get_typed_creature(veh_guid).unwrap();
        assert_eq!(c.faction(), 14);
    }

    // Sanity check direct map helper too.
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr
            .find_map_mut(u32::from(bg_map), instance_id)
            .unwrap()
            .map_mut();
        let (seat, out) =
            enter_vehicle_on_map_like_cpp(map, carrier.guid, veh_guid, 0, None).unwrap();
        assert_eq!(seat, 0);
        assert_eq!(
            out.passenger_boarded_events,
            vec![(veh_guid, carrier.guid, 0, true)]
        );
    }
}
