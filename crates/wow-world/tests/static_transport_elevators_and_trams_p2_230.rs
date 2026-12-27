// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.230 end-to-end integration tests for `GAMEOBJECT_TYPE_TRANSPORT` (`11`,
//! `StaticTransport`: elevators, lifts, Deeprun Tram, `GameObject.cpp:126-445, 994-998,
//! 1075-1086, 3984-4008`, `Object.cpp:396-432`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::maps_world::{Db2Position3, TransportAnimationEntry, TransportRotationEntry};
use wow_data::{MapEntry, MapStore, TransportAnimationCatalogLikeCpp};
use wow_entities::{
    CreateObjectFlags, GAMEOBJECT_TYPE_TRANSPORT, GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP,
    GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP, GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP, GameObject,
    GameObjectCreateLifecycleRecord, GameObjectTemplateLifecycleRecord, GoState,
    MAX_GAMEOBJECT_DATA, MapObjectRecord, Player, PlayerTransportState,
};
use wow_map::{MapKey, take_pending_transport_game_events_like_cpp};
use wow_packet::WorldPacket;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{SessionState, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{MovementTransportMembershipLikeCpp, SessionHubHostLikeCpp};
use wow_world_creature::dynamic_go_collision_sync::snapshot_gameobject_for_dynamic_tree_like_cpp;
use wow_world_creature::tick_static_transports_on_maps_like_cpp;
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_STATIC_TRANSPORT_LOCK: Mutex<()> = Mutex::new(());

struct SpawnedPlayer {
    session: WorldSession,
    inst_rx: flume::Receiver<Vec<u8>>,
    guid: ObjectGuid,
}

fn spawn_player(
    canonical: &wow_world_core::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    pos: Position,
) -> SpawnedPlayer {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_faction(1);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(0, 0).is_none() {
            g.create_world_map(0, 0);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };
    let (tx_inst, inst_rx) = flume::bounded(256);
    let (tx_realm, _realm_rx) = flume::bounded(256);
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
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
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
                map_id: 0,
                instance_id: 0,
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
        guid,
    }
}

fn spawn_static_transport(
    canonical: &wow_world_core::session::SharedCanonicalMapManager,
    guid_low: i64,
    entry: u32,
    stationary_pos: Position,
    parent_rotation: [f32; 4],
    data: [u32; MAX_GAMEOBJECT_DATA],
) -> ObjectGuid {
    let guid = ObjectGuid::create_transport(HighGuid::Transport, guid_low);
    let template = GameObjectTemplateLifecycleRecord {
        entry,
        go_type: GAMEOBJECT_TYPE_TRANSPORT,
        display_id: 3015,
        name: format!("StaticTransport-{entry}"),
        scale: 1.0,
        faction: 0,
        flags: 0x0000_0028,
        data,
        world_effect_id: 0,
        anim_kit_id: 0,
        level: 0,
        percent_health: 255,
        custom_param: 0,
    };
    let mut go = GameObject::try_create_from_lifecycle(GameObjectCreateLifecycleRecord {
        guid,
        map_id: 0,
        instance_id: 0,
        position: stationary_pos,
        rotation: [0.0, 0.0, 0.0, 1.0],
        anim_progress: 255,
        go_state: GoState::Ready,
        art_kit: 0,
        dynamic: true,
        spawn_id: 0,
        template,
    })
    .unwrap();
    go.set_parent_rotation(parent_rotation);
    // Clear initial create-time dirty bits so tests observe tick-time VALUES diffs accurately.
    go.clear_game_object_data_changes();
    go.world_mut().object_mut().clear_update_mask(false);
    let mut g = canonical.lock().unwrap();
    let map = g.find_map_mut(0, 0).unwrap().map_mut();
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
    guid
}

#[test]
fn continuous_static_transport_interpolates_with_parent_rotation_slerp_and_relocates_passengers() {
    let _guard = GLOBAL_STATIC_TRANSPORT_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _ = take_pending_transport_game_events_like_cpp();

    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let anchor = Position::new(100.0, 200.0, 10.0, 0.0);
    let rider = spawn_player(&canonical, &registry, 1, 101, "TramRider", anchor);

    // Install TransportAnimation (0..10_000ms moving +100 on local X) and
    // TransportRotation (0 -> identity, 10_000 -> 90 deg around Z).
    let entry: u32 = 176080;
    let half_90 = std::f32::consts::FRAC_PI_4;
    let cat = TransportAnimationCatalogLikeCpp::from_entries(
        [
            TransportAnimationEntry {
                id: 1,
                pos: Db2Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                sequence_id: 0,
                time_index: 0,
                transport_id: entry,
            },
            TransportAnimationEntry {
                id: 2,
                pos: Db2Position3 {
                    x: 100.0,
                    y: 0.0,
                    z: 0.0,
                },
                sequence_id: 0,
                time_index: 10_000,
                transport_id: entry,
            },
        ],
        [
            TransportRotationEntry {
                id: 1,
                rot: [0.0, 0.0, 0.0, 1.0],
                time_index: 0,
                game_objects_id: entry,
            },
            TransportRotationEntry {
                id: 2,
                rot: [0.0, 0.0, half_90.sin(), half_90.cos()],
                time_index: 10_000,
                game_objects_id: entry,
            },
        ],
    );
    TransportAnimationCatalogLikeCpp::install_global_live_store_like_cpp(Arc::new(cat));

    // ParentRotation = +90 deg around Z: G3D row-vector `v * Matrix3(q)` rotates (+50, 0, 0)
    // to (0, -50, 0).
    let parent_q = [0.0, 0.0, half_90.sin(), half_90.cos()];
    let tr_guid = spawn_static_transport(
        &canonical,
        10,
        entry,
        anchor,
        parent_q,
        [0; MAX_GAMEOBJECT_DATA],
    );

    // Verify CreateObjectFlags::SERVER_TIME and initial GO_STATE_TRANSPORT_ACTIVE (24).
    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(tr_guid)
            .unwrap();
        assert!(
            go.world()
                .object()
                .create_flags()
                .contains(CreateObjectFlags::SERVER_TIME)
        );
        assert_eq!(go.data().state, GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP);
    }

    // Board player onto the StaticTransport via `reconcile_player_transport_membership_like_cpp`.
    assert_eq!(
        rider
            .session
            .hub_ref()
            .reconcile_player_transport_membership_like_cpp(rider.guid, Some(tr_guid)),
        MovementTransportMembershipLikeCpp::Attached(tr_guid)
    );
    {
        let mut g = canonical.lock().unwrap();
        let p = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(rider.guid)
            .unwrap();
        p.set_transport_like_cpp(Some(PlayerTransportState {
            guid: tr_guid,
            x: 2.0,
            y: 3.0,
            z: 1.5,
            orientation: 0.0,
            seat: 0,
            time: 0,
            prev_time: None,
            vehicle_id: None,
        }));
    }

    // Tick 25ms (< 50ms interval): no movement yet.
    assert_eq!(
        tick_static_transports_on_maps_like_cpp(&canonical, &registry, 25, Some(5_000)),
        0
    );
    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(tr_guid)
            .unwrap();
        assert!((go.world().position().y - 200.0).abs() < 1e-3);
    }

    // Tick +25ms (hits 50ms interval) at now_ms=5_000 (50% of 10_000ms period):
    // - local dst = (50, 0, 0), rotated by ParentRotation -> (0, -50, 0) -> world (100, 150, 10)
    // - local_rotation slerped to 45 deg around Z
    // - SetPathProgressForClient updates high 16 bits to ~32767 WITHOUT emitting VALUES diff!
    // - passenger relocated to (102, 153, 11.5) in BOTH canonical Map AND PlayerRegistry!
    assert_eq!(
        tick_static_transports_on_maps_like_cpp(&canonical, &registry, 25, Some(5_000)),
        0
    );
    assert!(
        rider.inst_rx.try_recv().is_err(),
        "SetPathProgressForClient must not spam VALUES updates"
    );

    {
        let g = canonical.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        let go = map.get_typed_game_object(tr_guid).unwrap();
        let pos = go.world().position();
        assert!((pos.x - 100.0).abs() < 1e-3, "pos.x={}", pos.x);
        assert!((pos.y - 150.0).abs() < 1e-3, "pos.y={}", pos.y);
        assert!((pos.z - 10.0).abs() < 1e-3, "pos.z={}", pos.z);
        // Stationary anchor stays untouched for Object::BuildMovementUpdate!
        assert_eq!(go.stationary_position(), anchor);
        // Rotation slerped halfway to 90 deg -> 45 deg (half-angle = pi/8)
        let rot = go.local_rotation_like_cpp();
        let expected_z = (std::f32::consts::FRAC_PI_8).sin();
        assert!((rot[2] - expected_z).abs() < 1e-3, "rot={rot:?}");
        // DynamicFlags high 16 bits reflect 0.5 progress
        assert_eq!(go.world().object().dynamic_flags() >> 16, 32_767);
        // DynamicMapTree snapshot reflects updated world transform & rotation
        let snap = snapshot_gameobject_for_dynamic_tree_like_cpp(go);
        assert!((snap.position.y - 150.0).abs() < 1e-3);
        assert!((snap.rotation[2] - expected_z).abs() < 1e-3);
        // Passenger relocated on canonical map
        let p_pos = map
            .get_typed_player(rider.guid)
            .unwrap()
            .unit()
            .world()
            .position();
        assert!((p_pos.x - 102.0).abs() < 1e-3);
        assert!((p_pos.y - 153.0).abs() < 1e-3);
        assert!((p_pos.z - 11.5).abs() < 1e-3);
    }

    // Disembark cleanly via `reconcile_player_transport_membership_like_cpp`.
    assert_eq!(
        rider
            .session
            .hub_ref()
            .reconcile_player_transport_membership_like_cpp(rider.guid, None),
        MovementTransportMembershipLikeCpp::Detached
    );

    TransportAnimationCatalogLikeCpp::clear_global_live_store_like_cpp();
}

#[test]
fn stop_frame_elevator_fires_floor_events_inverts_direction_and_auto_cycles_like_cpp() {
    let _guard = GLOBAL_STATIC_TRANSPORT_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _ = take_pending_transport_game_events_like_cpp();

    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let anchor = Position::new(0.0, 0.0, 0.0, 0.0);
    let viewer = spawn_player(&canonical, &registry, 2, 202, "ElevatorWatcher", anchor);

    // 3-floor elevator (period = 10_000ms):
    // floor 0 = 0ms (Z=0), floor 1 (stop_frame 0, state 25) = 4_000ms (Z=20),
    // floor 2 (stop_frame 1, state 26) = 8_000ms (Z=40).
    let entry: u32 = 188521;
    let cat = TransportAnimationCatalogLikeCpp::from_entries(
        [
            TransportAnimationEntry {
                id: 10,
                pos: Db2Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                sequence_id: 0,
                time_index: 0,
                transport_id: entry,
            },
            TransportAnimationEntry {
                id: 11,
                pos: Db2Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 20.0,
                },
                sequence_id: 0,
                time_index: 4_000,
                transport_id: entry,
            },
            TransportAnimationEntry {
                id: 12,
                pos: Db2Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 40.0,
                },
                sequence_id: 0,
                time_index: 8_000,
                transport_id: entry,
            },
            TransportAnimationEntry {
                id: 13,
                pos: Db2Position3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                },
                sequence_id: 0,
                time_index: 10_000,
                transport_id: entry,
            },
        ],
        [],
    );
    TransportAnimationCatalogLikeCpp::install_global_live_store_like_cpp(Arc::new(cat));

    let mut data = [0u32; MAX_GAMEOBJECT_DATA];
    data[0] = 4_000; // Timeto2ndfloor
    data[6] = 8_000; // Timeto3rdfloor
    data[3] = 9101; // Reached1stfloor
    data[4] = 9102; // Reached2ndfloor
    data[7] = 9103; // Reached3rdfloor
    let elev_guid =
        spawn_static_transport(&canonical, 20, entry, anchor, [0.0, 0.0, 0.0, 1.0], data);

    // Send elevator to floor 2 (state 25, stop_frame[0] = 4_000ms) at now_ms = 1_000 with auto-cycle ON.
    {
        let mut g = canonical.lock().unwrap();
        let go = g
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_game_object_mut(elev_guid)
            .unwrap();
        assert_eq!(go.static_transport_pause_times_like_cpp(), &[4_000, 8_000]);
        go.set_static_transport_auto_cycle_like_cpp(true);
        go.set_static_transport_go_state_like_cpp(
            GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP,
            1_000,
            10_000,
        );
        assert_eq!(go.data().level, 5_000); // 1_000 + |0 - 4_000|
        assert!(
            !go.world()
                .object()
                .has_dynamic_flag(GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP)
        );
    }

    // Halfway to floor 2 (now_ms = 3_000): Z ≈ 10.0, no floor event yet.
    let _ = tick_static_transports_on_maps_like_cpp(&canonical, &registry, 50, Some(3_000));
    assert!(take_pending_transport_game_events_like_cpp().is_empty());
    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(elev_guid)
            .unwrap();
        assert!(
            (go.world().position().z - 10.0).abs() < 0.2,
            "z={}",
            go.world().position().z
        );
    }
    while viewer.inst_rx.try_recv().is_ok() {}

    // Reach floor 2 at now_ms = 5_000:
    // - Z == 20.0
    // - Fires Reached2ndfloor (9102)
    // - Auto-cycles to floor 3 (state 26, Level = 5_000 + |4_000 - 8_000| = 9_000) and broadcasts VALUES!
    let delivered = tick_static_transports_on_maps_like_cpp(&canonical, &registry, 50, Some(5_000));
    assert!(
        delivered >= 1,
        "VALUES diff broadcast expected on auto-cycle state transition"
    );
    let mut got_update = false;
    while let Ok(raw) = viewer.inst_rx.try_recv() {
        if WorldPacket::from_bytes(&raw).server_opcode() == Some(ServerOpcodes::UpdateObject) {
            got_update = true;
        }
    }
    assert!(got_update);
    let events = take_pending_transport_game_events_like_cpp();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_id, 9102);
    assert_eq!(events[0].transport_guid, elev_guid);

    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(elev_guid)
            .unwrap();
        assert!((go.world().position().z - 20.0).abs() < 1e-3);
        assert_eq!(go.data().state, 26); // GO_STATE_TRANSPORT_STOPPED + 1
        assert_eq!(go.data().level, 9_000);
        assert!(
            !go.world()
                .object()
                .has_dynamic_flag(GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP)
        );
    }

    // Reach top floor (state 26) at now_ms = 9_000:
    // - Z == 40.0
    // - Fires Reached3rdfloor (9103)
    // - Auto-cycles BACKWARDS to state 25 with `GO_DYNFLAG_LO_INVERTED_MOVEMENT` set!
    let _ = tick_static_transports_on_maps_like_cpp(&canonical, &registry, 50, Some(9_000));
    let events = take_pending_transport_game_events_like_cpp();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_id, 9103);

    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(elev_guid)
            .unwrap();
        assert!((go.world().position().z - 40.0).abs() < 1e-3);
        assert_eq!(go.data().state, 25);
        assert!(
            go.world()
                .object()
                .has_dynamic_flag(GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP)
        );
        assert_eq!(go.data().level, 13_000); // 9_000 + |8_000 - 4_000|
    }

    // Inverted movement halfway back (now_ms = 11_000): Z ≈ 30.0!
    let _ = tick_static_transports_on_maps_like_cpp(&canonical, &registry, 50, Some(11_000));
    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(elev_guid)
            .unwrap();
        assert!(
            (go.world().position().z - 30.0).abs() < 0.2,
            "z={}",
            go.world().position().z
        );
    }

    TransportAnimationCatalogLikeCpp::clear_global_live_store_like_cpp();
}
