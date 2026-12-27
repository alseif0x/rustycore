// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.207 integration tests: Live `MotionTransport` Continent Boats & Zeppelins,
//! Catmull-Rom Keyframe Splines, Boarding/Passenger Relocation, `ArrivalEventID`/`DepartureEventID`
//! -> `sEventScripts`/`OnEventTrigger`, Cross-Map `OutOfRange`/`CreateObject`, and
//! `TELE_TO_NOT_LEAVE_TRANSPORT` + `TransferPending.Ship` (`TransportMgr.cpp:42-656`,
//! `Transport.cpp:103-740`, `Player.cpp:1291-1295, 1433-1450`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{EventScriptStoreLikeCpp, MapEntry, MapStore};
use wow_entities::{
    Player, PlayerTransportState, TAXI_PATH_NODE_FLAG_STOP_LIKE_CPP, TransportMetadataLikeCpp,
    TransportPathWaypointLikeCpp, TransportTemplate, calculate_passenger_position,
};
use wow_map::{
    MapKey, TransportSpawnDefinitionLikeCpp,
    clear_pending_transport_game_events_for_tests_like_cpp,
    clear_pending_transport_teleports_for_tests_like_cpp, remove_global_transport_spawn_like_cpp,
    upsert_global_transport_spawn_like_cpp,
};
use wow_packet::WorldPacket;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{
    BossEncounterPostLifecycleConfigLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
    boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{MovementTransportMembershipLikeCpp, SessionHubHostLikeCpp};
use wow_world_creature::{CreatureTextCatalogsLikeCpp, tick_live_transports_on_maps_like_cpp};
use wow_world_entities::{
    CreatureSpawnCatalogsLikeCpp, ResurrectionOperationCatalogs,
    process_represented_delayed_teleport_after_update_like_cpp, teleport_to_with_options,
};
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_TRANSPORT_TEST_LOCK: Mutex<()> = Mutex::new(());

const TEST_TRANSPORT_SPAWN_ID: u64 = 92_071;
const TEST_TRANSPORT_ENTRY: u32 = 176_231;
const EVENT_ARRIVAL_ID: u32 = 72_071;
const EVENT_DEPARTURE_ID: u32 = 72_072;

fn wp(
    idx: u16,
    map: u16,
    x: f32,
    y: f32,
    z: f32,
    flags: i32,
    delay: u32,
    arr: u32,
    dep: u32,
) -> TransportPathWaypointLikeCpp {
    TransportPathWaypointLikeCpp {
        node_index: idx,
        continent_id: map,
        x,
        y,
        z,
        flags,
        delay_secs: delay,
        arrival_event_id: arr,
        departure_event_id: dep,
    }
}

fn build_two_continent_boat_definition() -> TransportSpawnDefinitionLikeCpp {
    // Map 0 (Eastern Kingdoms) -> 1 stop with 2s dwell & events -> Map 571 (Northrend).
    let waypoints = vec![
        wp(0, 0, -20.0, 0.0, 0.0, 0, 0, 0, 0),
        wp(1, 0, 0.0, 0.0, 0.0, 0, 0, 0, 0),
        wp(
            2,
            0,
            60.0,
            0.0,
            0.0,
            TAXI_PATH_NODE_FLAG_STOP_LIKE_CPP,
            2,
            EVENT_ARRIVAL_ID,
            EVENT_DEPARTURE_ID,
        ),
        wp(3, 0, 120.0, 0.0, 0.0, 0, 0, 0, 0),
        wp(4, 0, 140.0, 0.0, 0.0, 0, 0, 0, 0),
        // Continent leg 1 on Map 571:
        wp(5, 571, -20.0, 200.0, 10.0, 0, 0, 0, 0),
        wp(6, 571, 0.0, 200.0, 10.0, 0, 0, 0, 0),
        wp(7, 571, 120.0, 200.0, 10.0, 0, 0, 0, 0),
        wp(8, 571, 140.0, 200.0, 10.0, 0, 0, 0, 0),
    ];
    let template = TransportTemplate::generate_path_like_cpp(&waypoints, 30, 10)
        .expect("valid two-continent transport template");
    TransportSpawnDefinitionLikeCpp {
        spawn_id: TEST_TRANSPORT_SPAWN_ID,
        entry: TEST_TRANSPORT_ENTRY,
        display_id: 3015,
        scale: 1.0,
        name: "Stormwind-Valiance Ship".to_string(),
        // Deterministic tick progression via diff_ms for reproducible tests.
        allow_stopping: true,
        metadata: TransportMetadataLikeCpp {
            phase_use_flags: 0,
            phase_id: 0,
            phase_group_id: 0,
            gameobject_flags: 0x28,
            faction_template: 35,
        },
        template,
    }
}

fn test_map_store() -> Arc<MapStore> {
    Arc::new(MapStore::from_entries([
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
            id: 571,
            instance_type: 0,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]))
}

#[allow(clippy::too_many_arguments)]
fn spawn_player_on_map(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    map_store: &Arc<MapStore>,
    map_id: u32,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_map(map_id, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(map_id, 0), pos)
            .unwrap();
        h
    };

    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.to_string(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::clone(map_store));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id as u16;
    }
    session.set_state(SessionState::LoggedIn);

    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
                0,
                0,
                1,
                1,
                0,
                0,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: map_id as u16,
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

    (session, rx_inst, rx_realm, guid)
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(ServerOpcodes, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if let Some(op) = WorldPacket::from_bytes(&bytes).server_opcode() {
            out.push((op, bytes));
        }
    }
    out
}

fn decode_transfer_pending_ship(bytes: &[u8]) -> (u32, Option<(u32, u32)>) {
    let mut pkt = WorldPacket::from_bytes(bytes);
    pkt.skip_opcode();
    let map_id = pkt.read_uint32().unwrap();
    let _x = pkt.read_float().unwrap();
    let _y = pkt.read_float().unwrap();
    let _z = pkt.read_float().unwrap();
    let has_ship = pkt.read_bit().unwrap();
    let _has_spell = pkt.read_bit().unwrap();
    let ship = if has_ship {
        let id = pkt.read_uint32().unwrap();
        let origin_map_id = pkt.read_uint32().unwrap();
        Some((id, origin_map_id))
    } else {
        None
    };
    (map_id, ship)
}

#[tokio::test]
async fn p2_207_live_motion_transport_boarding_events_and_continent_crossing() {
    let _guard = GLOBAL_TRANSPORT_TEST_LOCK.lock().unwrap();
    clear_pending_transport_teleports_for_tests_like_cpp();
    clear_pending_transport_game_events_for_tests_like_cpp();

    let def = build_two_continent_boat_definition();
    let leg0_duration = def.template.path_legs[0].duration_ms;
    upsert_global_transport_spawn_like_cpp(def);

    let canonical = shared_map_manager();
    {
        let mut g = canonical.lock().unwrap();
        g.create_world_map(0, 0);
        g.create_world_map(571, 0);
    }
    let registry = Arc::new(PlayerRegistry::new());
    let map_store = test_map_store();

    let (mut passenger_session, passenger_rx_inst, passenger_rx_realm, passenger_guid) =
        spawn_player_on_map(
            &canonical,
            &registry,
            &map_store,
            0,
            2071,
            20_701,
            "ShipPassenger",
            Position::new(0.0, 0.0, 0.0, 0.0),
        );
    let (_dock_ek_session, dock_ek_rx, _dock_ek_realm, dock_ek_guid) = spawn_player_on_map(
        &canonical,
        &registry,
        &map_store,
        0,
        2072,
        20_702,
        "DockObserverEK",
        Position::new(10.0, 10.0, 0.0, 0.0),
    );
    let (_dock_nr_session, dock_nr_rx, _dock_nr_realm, dock_nr_guid) = spawn_player_on_map(
        &canonical,
        &registry,
        &map_store,
        571,
        2073,
        20_703,
        "DockObserverNR",
        Position::new(10.0, 200.0, 10.0, 0.0),
    );

    let transport_guid =
        ObjectGuid::create_transport(HighGuid::Transport, TEST_TRANSPORT_SPAWN_ID as i64);

    // 1. First runtime tick spawns continent transport onto BOTH Map 0 (InWorld) and Map 571 (!InWorld).
    let _ = tick_live_transports_on_maps_like_cpp(&canonical, &registry);
    {
        let g = canonical.lock().unwrap();
        let ek_snap = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .live_transport_snapshot_by_guid_like_cpp(transport_guid)
            .expect("Map 0 transport spawned");
        let nr_snap = g
            .find_map(571, 0)
            .unwrap()
            .map()
            .live_transport_snapshot_by_guid_like_cpp(transport_guid)
            .expect("Map 571 transport spawned");
        assert!(ek_snap.in_world, "Map 0 copy must start InWorld");
        assert!(!nr_snap.in_world, "Map 571 copy must start off-world");
    }

    // Mark EK dock observer as currently seeing the ship (as SendInitTransports does).
    registry
        .runtime_recipient(dock_ek_guid)
        .unwrap()
        .committed_visible_transports
        .insert(transport_guid);

    // 2. Player boards transport on Map 0 with deck offset (2.0, -1.5, 4.0, 0.25).
    let deck_offset = Position::new(2.0, -1.5, 4.0, 0.25);
    {
        let mut g = canonical.lock().unwrap();
        let map0 = g.find_map_mut(0, 0).unwrap().map_mut();
        map0.get_typed_player_mut(passenger_guid)
            .unwrap()
            .set_transport_like_cpp(Some(PlayerTransportState {
                guid: transport_guid,
                x: deck_offset.x,
                y: deck_offset.y,
                z: deck_offset.z,
                orientation: deck_offset.orientation,
                seat: -1,
                time: 0,
                prev_time: None,
                vehicle_id: None,
            }));
    }
    let attached = SessionHubHostLikeCpp::hub_ref(&passenger_session)
        .reconcile_player_transport_membership_like_cpp(passenger_guid, Some(transport_guid));
    assert_eq!(
        attached,
        MovementTransportMembershipLikeCpp::Attached(transport_guid)
    );

    // 3. Advance 500ms on Map 0: transport moves along Catmull-Rom spline and relocates passenger!
    {
        let mut g = canonical.lock().unwrap();
        let _ = g.update(500);
    }
    let _ = tick_live_transports_on_maps_like_cpp(&canonical, &registry);
    {
        let g = canonical.lock().unwrap();
        let map0 = g.find_map(0, 0).unwrap().map();
        let ship_pos = map0
            .live_transport_snapshot_by_guid_like_cpp(transport_guid)
            .unwrap()
            .position;
        let player_pos = map0
            .get_typed_player(passenger_guid)
            .unwrap()
            .unit()
            .world()
            .position();
        let expected_pos = calculate_passenger_position(deck_offset, ship_pos);
        assert!(
            ship_pos.x > 1.0,
            "ship must advance along Catmull-Rom spline (got x={})",
            ship_pos.x
        );
        assert!((player_pos.x - expected_pos.x).abs() < 0.05);
        assert!((player_pos.y - expected_pos.y).abs() < 0.05);
        assert!((player_pos.z - expected_pos.z).abs() < 0.05);
    }

    // 4. Advance across stop waypoint and into Map 571 continent leg!
    let fired_events = Arc::new(Mutex::new(Vec::<(u32, u16, Option<ObjectGuid>)>::new()));
    let fired_events_hook = Arc::clone(&fired_events);
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_event_scripts_like_cpp(Arc::new(EventScriptStoreLikeCpp::from_rows_like_cpp(
            Vec::new(),
            vec![
                (EVENT_ARRIVAL_ID, "event_boat_arrive".to_string()),
                (EVENT_DEPARTURE_ID, "event_boat_depart".to_string()),
            ],
        )))
        .with_event_trigger_hook_like_cpp(Arc::new(
            move |_name, event_id, _target, source, map_id, _inst| {
                fired_events_hook
                    .lock()
                    .unwrap()
                    .push((event_id, map_id, source));
                1
            },
        ));
    let post_hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );

    let mut elapsed_ms = 500u32;
    while elapsed_ms <= leg0_duration + 600 {
        {
            let mut g = canonical.lock().unwrap();
            let _ = g.update(250);
        }
        elapsed_ms += 250;
        let _ = tick_live_transports_on_maps_like_cpp(&canonical, &registry);
        let mut dirty_maps = Vec::new();
        let _ = post_hook(
            &catalogs,
            &canonical,
            &|| Vec::new(),
            &|_| None,
            None,
            250,
            None,
            &mut dirty_maps,
        );
    }

    // Verify both ArrivalEventID and DepartureEventID fired on Map 0 with transport source!
    {
        let evs = fired_events.lock().unwrap();
        assert!(
            evs.contains(&(EVENT_ARRIVAL_ID, 0, Some(transport_guid))),
            "ArrivalEventID must fire on Map 0: {evs:?}"
        );
        assert!(
            evs.contains(&(EVENT_DEPARTURE_ID, 0, Some(transport_guid))),
            "DepartureEventID must fire on Map 0: {evs:?}"
        );
    }

    // Verify Map 0 transport hid (!InWorld) and Map 571 transport entered (InWorld).
    {
        let g = canonical.lock().unwrap();
        assert!(
            !g.find_map(0, 0)
                .unwrap()
                .map()
                .live_transport_snapshot_by_guid_like_cpp(transport_guid)
                .unwrap()
                .in_world
        );
        assert!(
            g.find_map(571, 0)
                .unwrap()
                .map()
                .live_transport_snapshot_by_guid_like_cpp(transport_guid)
                .unwrap()
                .in_world
        );
    }

    // Verify EK dock observer received OutOfRange & cleared visible transport;
    // NR dock observer received CreateObject & tracked visible transport.
    let ek_pkts = drain_opcodes(&dock_ek_rx);
    assert!(
        ek_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject),
        "EK dock observer must receive OutOfRange UpdateObject when ship leaves Map 0"
    );
    assert!(
        !registry
            .runtime_recipient(dock_ek_guid)
            .unwrap()
            .committed_visible_transports
            .contains(&transport_guid)
    );

    let nr_pkts = drain_opcodes(&dock_nr_rx);
    assert!(
        nr_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject),
        "NR dock observer must receive CreateObject UpdateObject when ship enters Map 571"
    );
    assert!(
        registry
            .runtime_recipient(dock_nr_guid)
            .unwrap()
            .committed_visible_transports
            .contains(&transport_guid)
    );

    // 5. Passenger's delayed teleport fires with TELE_TO_NOT_LEAVE_TRANSPORT & ShipTransferPending!
    let item_gen = wow_core::ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();
    let executed = process_represented_delayed_teleport_after_update_like_cpp(
        &mut passenger_session,
        ResurrectionOperationCatalogs {
            item_guid_generator: &item_gen,
            creature_spawns: &spawns,
            graveyards: None,
        },
    )
    .await;
    assert!(executed, "queued cross-map ship teleport must execute");
    assert_eq!(passenger_session.state(), SessionState::Transfer);
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&passenger_session).player_transport_guid_like_cpp(),
        Some(transport_guid),
        "TELE_TO_NOT_LEAVE_TRANSPORT must keep player aboard the ship across the map transfer"
    );

    let inst_pkts = drain_opcodes(&passenger_rx_inst);
    let tp_idx = inst_pkts
        .iter()
        .position(|(op, _)| *op == ServerOpcodes::TransferPending)
        .expect("SMSG_TRANSFER_PENDING sent");
    let sus_idx = inst_pkts
        .iter()
        .position(|(op, _)| *op == ServerOpcodes::SuspendToken)
        .expect("SMSG_SUSPEND_TOKEN sent");
    assert!(
        tp_idx < sus_idx,
        "SMSG_TRANSFER_PENDING must precede SMSG_SUSPEND_TOKEN"
    );
    let (dest_map, ship_field) = decode_transfer_pending_ship(&inst_pkts[tp_idx].1);
    assert_eq!(dest_map, 571);
    assert_eq!(
        ship_field,
        Some((TEST_TRANSPORT_ENTRY, 0)),
        "SMSG_TRANSFER_PENDING must carry ShipTransferPending {{ id: entry, origin_map_id: 0 }}"
    );
    let _ = passenger_rx_realm;

    // 6. Negative test: ordinary teleport (options == 0) detaches player from ship and omits Ship!
    let (mut leave_session, leave_inst, _leave_realm, leave_guid) = spawn_player_on_map(
        &canonical,
        &registry,
        &map_store,
        571,
        2074,
        20_704,
        "ShipLeaver",
        Position::new(0.0, 200.0, 10.0, 0.0),
    );
    {
        let mut g = canonical.lock().unwrap();
        g.find_map_mut(571, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(leave_guid)
            .unwrap()
            .set_transport_like_cpp(Some(PlayerTransportState {
                guid: transport_guid,
                x: 1.0,
                y: 0.0,
                z: 2.0,
                orientation: 0.0,
                seat: -1,
                time: 0,
                prev_time: None,
                vehicle_id: None,
            }));
    }
    let _ = SessionHubHostLikeCpp::hub_ref(&leave_session)
        .reconcile_player_transport_membership_like_cpp(leave_guid, Some(transport_guid));
    teleport_to_with_options(
        &mut leave_session,
        0,
        Position::new(100.0, 100.0, 10.0, 0.0),
        0,
    )
    .await;
    assert_eq!(
        SessionHubHostLikeCpp::hub_ref(&leave_session).player_transport_guid_like_cpp(),
        None,
        "teleport without TELE_TO_NOT_LEAVE_TRANSPORT must detach player from transport"
    );
    let leave_pkts = drain_opcodes(&leave_inst);
    let (_, leave_tp_bytes) = leave_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::TransferPending)
        .expect("SMSG_TRANSFER_PENDING sent for ordinary teleport");
    let (leave_dest_map, leave_ship_field) = decode_transfer_pending_ship(leave_tp_bytes);
    assert_eq!(leave_dest_map, 0);
    assert_eq!(
        leave_ship_field, None,
        "ordinary teleport without TELE_TO_NOT_LEAVE_TRANSPORT must omit ShipTransferPending"
    );

    remove_global_transport_spawn_like_cpp(TEST_TRANSPORT_SPAWN_ID);
    clear_pending_transport_teleports_for_tests_like_cpp();
    clear_pending_transport_game_events_for_tests_like_cpp();
}
