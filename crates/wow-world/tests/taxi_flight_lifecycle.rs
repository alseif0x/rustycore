// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end integration tests for Taxi node discovery, available-node menu,
//! multi-hop Dijkstra `ActivateTaxi` + `FlightPathMovementGenerator` `MonsterMove`,
//! `TaxiRequestEarlyLanding`, and `MoveSplineDone` landing cleanup (#40).

use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, ServerOpcodes, UnitFlags};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CreatureTemplateMountEntryLikeCpp, CreatureTemplateMountModelLikeCpp,
    CreatureTemplateMountStoreLikeCpp, Db2Position3, TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
    TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP, TaxiNetworkCatalogLikeCpp, TaxiNodesDb2Entry,
    TaxiNodesDb2Store, TaxiPathEntry, TaxiPathNodeEntry, TaxiPathNodeStore, TaxiPathStore,
};
use wow_entities::{Creature, MapObjectRecord, Player};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{
    ERR_TAXINOTENOUGHMONEY_LIKE_CPP, ERR_TAXINOTVISITED_LIKE_CPP, ERR_TAXIOK_LIKE_CPP,
    ERR_TAXIPLAYERBUSY_LIKE_CPP, ERR_TAXITOOFARAWAY_LIKE_CPP,
};
use wow_packet::packets::movement::MovementInfo;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, WorldSession, install_taxi_network_catalog,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_entities::{
    TAXI_STATUS_LEARNED_LIKE_CPP, TAXI_STATUS_UNLEARNED_LIKE_CPP,
    UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP, handle_move_spline_done_taxi_like_cpp,
};

struct TaxiFixture {
    session: WorldSession,
    catalogs: SessionHandlerCatalogsLikeCpp,
    _manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
    flightmaster_guid: ObjectGuid,
}

fn pos3(x: f32, y: f32, z: f32) -> Db2Position3 {
    Db2Position3 { x, y, z }
}

fn make_taxi_catalog() -> Arc<TaxiNetworkCatalogLikeCpp> {
    let nodes = TaxiNodesDb2Store::from_entries([
        TaxiNodesDb2Entry {
            id: 2,
            name: "Stormwind".into(),
            pos: pos3(0.0, 0.0, 10.0),
            continent_id: 0,
            condition_id: 0,
            character_bit_number: 1,
            flags: TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
            facing: 0.0,
            mount_creature_id: [0, 541],
        },
        TaxiNodesDb2Entry {
            id: 6,
            name: "Ironforge".into(),
            pos: pos3(100.0, 0.0, 10.0),
            continent_id: 0,
            condition_id: 0,
            character_bit_number: 5,
            flags: TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
            facing: 0.0,
            mount_creature_id: [0, 541],
        },
        TaxiNodesDb2Entry {
            id: 7,
            name: "Menethil Harbor".into(),
            pos: pos3(220.0, 0.0, 10.0),
            continent_id: 0,
            condition_id: 0,
            character_bit_number: 6,
            flags: TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
            facing: 0.0,
            mount_creature_id: [0, 541],
        },
        TaxiNodesDb2Entry {
            id: 11,
            name: "Undercity".into(),
            pos: pos3(400.0, 0.0, 10.0),
            continent_id: 0,
            condition_id: 0,
            character_bit_number: 10,
            flags: TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP,
            facing: 0.0,
            mount_creature_id: [1571, 0],
        },
    ]);
    let paths = TaxiPathStore::from_entries([
        TaxiPathEntry {
            id: 10,
            from_taxi_node: 2,
            to_taxi_node: 6,
            cost: 50,
        },
        TaxiPathEntry {
            id: 11,
            from_taxi_node: 6,
            to_taxi_node: 7,
            cost: 75,
        },
    ]);
    let path_nodes = TaxiPathNodeStore::from_entries([
        TaxiPathNodeEntry {
            id: 1,
            loc: pos3(0.0, 0.0, 10.0),
            path_id: 10,
            node_index: 0,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
        TaxiPathNodeEntry {
            id: 2,
            loc: pos3(50.0, 10.0, 40.0),
            path_id: 10,
            node_index: 1,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
        TaxiPathNodeEntry {
            id: 3,
            loc: pos3(100.0, 0.0, 10.0),
            path_id: 10,
            node_index: 2,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
        TaxiPathNodeEntry {
            id: 4,
            loc: pos3(100.0, 0.0, 10.0),
            path_id: 11,
            node_index: 0,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
        TaxiPathNodeEntry {
            id: 5,
            loc: pos3(160.0, 5.0, 45.0),
            path_id: 11,
            node_index: 1,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
        TaxiPathNodeEntry {
            id: 6,
            loc: pos3(220.0, 0.0, 10.0),
            path_id: 11,
            node_index: 2,
            continent_id: 0,
            flags: 0,
            delay: 0,
            arrival_event_id: 0,
            departure_event_id: 0,
        },
    ]);
    Arc::new(TaxiNetworkCatalogLikeCpp::from_stores_like_cpp(
        &nodes,
        &paths,
        &path_nodes,
    ))
}

fn build_fixture(initial_money: u64) -> TaxiFixture {
    let (_pkt_tx, pkt_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        1,
        "TaxiTester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );

    let player_guid = ObjectGuid::create_player(1, 701);
    let flightmaster_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 352, 1);
    let start_pos = Position::new(1.0, 1.0, 10.0, 0.0);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);

        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().relocate(start_pos);
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_race(1); // Human (Alliance)
        player.unit_mut().set_class(1); // Warrior
        player.unit_mut().set_max_health(1000);
        player.unit_mut().set_health(1000);
        player.set_money(initial_money);
        player.unit_mut().subsystems_mut().control.unit_moved_by_me = Some(player_guid);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        let mut npc = Creature::new(false);
        npc.unit_mut()
            .world_mut()
            .object_mut()
            .create(flightmaster_guid);
        npc.unit_mut().world_mut().object_mut().set_entry(352);
        npc.unit_mut().world_mut().set_map(0, 0).unwrap();
        npc.unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 10.0, 0.0));
        npc.unit_mut().world_mut().object_mut().add_to_world();
        npc.unit_mut().set_max_health(500);
        npc.unit_mut().set_health(500);
        npc.unit_mut().set_faction(12);
        npc.unit_mut()
            .set_npc_flags_like_cpp(UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP);
        npc.ai_ownership_mut().faction = 12;
        npc.ai_ownership_mut().npc_flags = UNIT_NPC_FLAG_FLIGHTMASTER_LIKE_CPP;
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_creature(npc).unwrap())
            .unwrap();

        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.client_visible_guids_like_cpp.insert(flightmaster_guid);
    }
    session.set_state(SessionState::LoggedIn);

    install_taxi_network_catalog(&mut session, make_taxi_catalog());
    session.set_creature_template_mount_store(Arc::new(
        CreatureTemplateMountStoreLikeCpp::from_entries([CreatureTemplateMountEntryLikeCpp {
            entry: 541,
            vehicle_id: 0,
            models: vec![CreatureTemplateMountModelLikeCpp {
                display_id: 1149,
                display_scale: 1.0,
                probability: 1.0,
            }],
        }]),
    ));

    TaxiFixture {
        session,
        catalogs: SessionHandlerCatalogsLikeCpp::default(),
        _manager: manager,
        send_rx,
        player_guid,
        flightmaster_guid,
    }
}

async fn dispatch(fixture: &mut TaxiFixture, opcode: ClientOpcodes, pkt: WorldPacket) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("missing handler for {opcode:?}"));
    (entry.handler)(&mut fixture.session, &fixture.catalogs, pkt).await;
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            let opcode = u16::from_le_bytes([raw[0], raw[1]]);
            out.push((opcode, raw[2..].to_vec()));
        }
    }
    out
}

fn read_taxi_status_pkt(payload: &[u8]) -> (ObjectGuid, u8) {
    let mut pkt = WorldPacket::from_bytes(payload);
    let guid = pkt.read_packed_guid().unwrap();
    let status = pkt.read_bits(2).unwrap() as u8;
    (guid, status)
}

fn read_activate_taxi_reply(payload: &[u8]) -> u8 {
    let mut pkt = WorldPacket::from_bytes(payload);
    pkt.read_bits(4).unwrap() as u8
}

#[tokio::test]
async fn taxi_discovery_status_and_show_taxi_nodes_flow() {
    let mut fx = build_fixture(500);

    // 1. Query status before learning -> Unlearned (2).
    let mut status_pkt = WorldPacket::new_empty();
    status_pkt.write_packed_guid(&fx.flightmaster_guid);
    dispatch(&mut fx, ClientOpcodes::TaxiNodeStatusQuery, status_pkt).await;

    let sent = drain_packets(&fx.send_rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, ServerOpcodes::TaxiNodeStatus as u16);
    assert_eq!(
        read_taxi_status_pkt(&sent[0].1),
        (fx.flightmaster_guid, TAXI_STATUS_UNLEARNED_LIKE_CPP)
    );

    // 2. First TaxiQueryAvailableNodes discovers node 2 -> NewTaxiPath + TaxiNodeStatus(Learned), NO ShowTaxiNodes yet.
    let mut query_pkt = WorldPacket::new_empty();
    query_pkt.write_packed_guid(&fx.flightmaster_guid);
    dispatch(&mut fx, ClientOpcodes::TaxiQueryAvailableNodes, query_pkt).await;

    let sent = drain_packets(&fx.send_rx);
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].0, ServerOpcodes::NewTaxiPath as u16);
    assert_eq!(sent[1].0, ServerOpcodes::TaxiNodeStatus as u16);
    assert_eq!(
        read_taxi_status_pkt(&sent[1].1),
        (fx.flightmaster_guid, TAXI_STATUS_LEARNED_LIKE_CPP)
    );

    // 3. Teach node 6 (Ironforge), leave node 7 (Menethil) unlearned, and open the taxi menu.
    SessionHubHostLikeCpp::core(&fx.session).with_owned_player_mut_like_cpp(|player| {
        assert!(
            player
                .gameplay_state_mut()
                .taxi
                .set_taximask_node_like_cpp(6)
        );
    });

    let mut menu_pkt = WorldPacket::new_empty();
    menu_pkt.write_packed_guid(&fx.flightmaster_guid);
    dispatch(&mut fx, ClientOpcodes::TaxiQueryAvailableNodes, menu_pkt).await;

    let sent = drain_packets(&fx.send_rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, ServerOpcodes::ShowTaxiNodes as u16);

    let mut payload = WorldPacket::from_bytes(&sent[0].1);
    assert!(payload.read_bit().unwrap());
    payload.reset_bits();
    let land_len = payload.read_uint32().unwrap();
    let use_len = payload.read_uint32().unwrap();
    assert!(land_len >= 1 && land_len == use_len);
    assert_eq!(payload.read_packed_guid().unwrap(), fx.flightmaster_guid);
    assert_eq!(payload.read_uint32().unwrap(), 2);
    let land_word0 = payload.read_uint64().unwrap();
    // Node 2 -> bit 1 (0x02), Node 6 -> bit 5 (0x20), Node 7 NOT known -> bit 6 clear.
    assert_eq!(land_word0 & (1 << 1), 1 << 1);
    assert_eq!(land_word0 & (1 << 5), 1 << 5);
    assert_eq!(land_word0 & (1 << 6), 0);

    // 4. Subsequent EnableTaxiNode on already-learned node is a silent no-op.
    let mut enable_pkt = WorldPacket::new_empty();
    enable_pkt.write_packed_guid(&fx.flightmaster_guid);
    dispatch(&mut fx, ClientOpcodes::EnableTaxiNode, enable_pkt).await;
    assert!(drain_packets(&fx.send_rx).is_empty());
}

#[tokio::test]
async fn activate_taxi_rejects_unvisited_insufficient_money_busy_and_invalid_vendor() {
    let mut fx = build_fixture(80); // Enough for 50c hop 1, NOT enough for 125c 2-hop total.

    // Invalid vendor -> ERR_TAXITOOFARAWAY.
    let bad_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 999, 9);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&bad_guid);
    pkt.write_uint32(6);
    pkt.write_uint32(0);
    pkt.write_uint32(0);
    dispatch(&mut fx, ClientOpcodes::ActivateTaxi, pkt).await;
    let sent = drain_packets(&fx.send_rx);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, ServerOpcodes::ActivateTaxiReply as u16);
    assert_eq!(
        read_activate_taxi_reply(&sent[0].1),
        ERR_TAXITOOFARAWAY_LIKE_CPP
    );

    // Unvisited destination -> ERR_TAXINOTVISITED.
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&fx.flightmaster_guid);
    pkt.write_uint32(7);
    pkt.write_uint32(0);
    pkt.write_uint32(0);
    dispatch(&mut fx, ClientOpcodes::ActivateTaxi, pkt).await;
    let sent = drain_packets(&fx.send_rx);
    assert_eq!(
        read_activate_taxi_reply(&sent[0].1),
        ERR_TAXINOTVISITED_LIKE_CPP
    );

    // Learn nodes 2, 6, 7 -> now total 2-hop cost is 125c > 80c -> ERR_TAXINOTENOUGHMONEY.
    SessionHubHostLikeCpp::core(&fx.session).with_owned_player_mut_like_cpp(|player| {
        let taxi = &mut player.gameplay_state_mut().taxi;
        taxi.set_taximask_node_like_cpp(2);
        taxi.set_taximask_node_like_cpp(6);
        taxi.set_taximask_node_like_cpp(7);
    });
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&fx.flightmaster_guid);
    pkt.write_uint32(7);
    pkt.write_uint32(0);
    pkt.write_uint32(0);
    dispatch(&mut fx, ClientOpcodes::ActivateTaxi, pkt).await;
    let sent = drain_packets(&fx.send_rx);
    assert_eq!(
        read_activate_taxi_reply(&sent[0].1),
        ERR_TAXINOTENOUGHMONEY_LIKE_CPP
    );

    // Stunned player -> ERR_TAXIPLAYERBUSY.
    SessionHubHostLikeCpp::core(&fx.session).with_owned_player_mut_like_cpp(|player| {
        player.set_money(500);
        player
            .unit_mut()
            .set_unit_flags_like_cpp(UnitFlags::STUNNED);
    });
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&fx.flightmaster_guid);
    pkt.write_uint32(7);
    pkt.write_uint32(0);
    pkt.write_uint32(0);
    dispatch(&mut fx, ClientOpcodes::ActivateTaxi, pkt).await;
    let sent = drain_packets(&fx.send_rx);
    assert_eq!(
        read_activate_taxi_reply(&sent[0].1),
        ERR_TAXIPLAYERBUSY_LIKE_CPP
    );
}

#[tokio::test]
async fn activate_taxi_multi_hop_flight_early_landing_and_spline_done_cleanup() {
    let mut fx = build_fixture(500);
    SessionHubHostLikeCpp::core(&fx.session).with_owned_player_mut_like_cpp(|player| {
        let taxi = &mut player.gameplay_state_mut().taxi;
        taxi.set_taximask_node_like_cpp(2);
        taxi.set_taximask_node_like_cpp(6);
        taxi.set_taximask_node_like_cpp(7);
    });

    // Launch 2-hop flight Stormwind (2) -> Ironforge (6) -> Menethil (7).
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&fx.flightmaster_guid);
    pkt.write_uint32(7);
    pkt.write_uint32(0);
    pkt.write_uint32(0);
    dispatch(&mut fx, ClientOpcodes::ActivateTaxi, pkt).await;

    let sent = drain_packets(&fx.send_rx);
    assert!(
        sent.iter()
            .any(|(op, body)| *op == ServerOpcodes::ActivateTaxiReply as u16
                && read_activate_taxi_reply(body) == ERR_TAXIOK_LIKE_CPP),
        "expected ActivateTaxiReply(ERR_TAXIOK)"
    );
    assert!(
        sent.iter()
            .any(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16),
        "expected SMSG_ON_MONSTER_MOVE flight spline packet"
    );

    let (
        money_after_launch,
        route_after_launch,
        spline_id_1,
        flags_after_launch,
        mount_after_launch,
    ) = SessionHubHostLikeCpp::core(&fx.session)
        .with_owned_player_like_cpp(|player| {
            (
                player.money(),
                player
                    .gameplay_state()
                    .taxi
                    .destinations_like_cpp()
                    .to_vec(),
                player.gameplay_state().taxi.active_spline_id_like_cpp(),
                player.unit().unit_flags_like_cpp(),
                player.unit().data().mount_display_id,
            )
        })
        .unwrap();

    // First-hop cost (50c) debited, route is [2, 6, 7], player mounted on Gryphon 1149 with ON_TAXI.
    assert_eq!(money_after_launch, 450);
    assert_eq!(route_after_launch, vec![2, 6, 7]);
    assert!(spline_id_1.is_some());
    assert!(flags_after_launch.contains(UnitFlags::ON_TAXI));
    assert!(flags_after_launch.contains(UnitFlags::REMOVE_CLIENT_CONTROL));
    assert_eq!(mount_after_launch, 1149);

    // Request early landing -> shortens route from [2, 6, 7] to [2, 6] and emits a new spline id.
    dispatch(
        &mut fx,
        ClientOpcodes::TaxiRequestEarlyLanding,
        WorldPacket::new_empty(),
    )
    .await;
    let early_sent = drain_packets(&fx.send_rx);
    assert!(
        early_sent
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16),
        "early landing must emit shortened MonsterMove spline"
    );

    let (route_after_early, spline_id_2) = SessionHubHostLikeCpp::core(&fx.session)
        .with_owned_player_like_cpp(|player| {
            (
                player
                    .gameplay_state()
                    .taxi
                    .destinations_like_cpp()
                    .to_vec(),
                player.gameplay_state().taxi.active_spline_id_like_cpp(),
            )
        })
        .unwrap();
    assert_eq!(route_after_early, vec![2, 6]);
    assert!(spline_id_2.is_some() && spline_id_2 != spline_id_1);

    // Stale MoveSplineDone for superseded spline_id_1 must NOT clean up the active flight.
    let mut stale_status = MovementInfo {
        guid: fx.player_guid,
        time: 1000,
        position: Position::new(50.0, 10.0, 40.0, 0.0),
        ..MovementInfo::default()
    };
    let stale_action = handle_move_spline_done_taxi_like_cpp(
        &mut fx.session,
        &mut stale_status,
        spline_id_1.unwrap() as i32,
    );
    assert_eq!(
        stale_action,
        wow_world_core::session::movement_protocol::MoveSplineDoneTaxiActionLikeCpp::InProgressNoTeleport
    );
    assert_eq!(
        fx.session.hub_ref().resolved_is_in_taxi_flight_like_cpp(),
        Some(true)
    );

    // Final MoveSplineDone for active spline_id_2 lands at Ironforge and cleans up mount + flags.
    let mut land_status = MovementInfo {
        guid: fx.player_guid,
        time: 2000,
        position: Position::new(100.0, 0.0, 10.0, 0.0),
        ..MovementInfo::default()
    };
    let land_action = handle_move_spline_done_taxi_like_cpp(
        &mut fx.session,
        &mut land_status,
        spline_id_2.unwrap() as i32,
    );
    assert_eq!(
        land_action,
        wow_world_core::session::movement_protocol::MoveSplineDoneTaxiActionLikeCpp::FinalCleanup
    );

    let (in_flight, destinations, flags_after_land, mount_after_land, pos_after_land) =
        SessionHubHostLikeCpp::core(&fx.session)
            .with_owned_player_like_cpp(|player| {
                (
                    player.gameplay_state().taxi.is_in_flight_like_cpp(),
                    player
                        .gameplay_state()
                        .taxi
                        .destinations_like_cpp()
                        .to_vec(),
                    player.unit().unit_flags_like_cpp(),
                    player.unit().data().mount_display_id,
                    player.unit().world().position(),
                )
            })
            .unwrap();
    assert!(!in_flight);
    assert!(destinations.is_empty());
    assert!(!flags_after_land.contains(UnitFlags::ON_TAXI));
    assert!(!flags_after_land.contains(UnitFlags::REMOVE_CLIENT_CONTROL));
    assert_eq!(mount_after_land, 0);
    assert_eq!(pos_after_land, Position::new(100.0, 0.0, 10.0, 0.0));

    // Landing cleanup must publish an UpdateObject clearing the taxi mount and flags.
    let land_packets = drain_packets(&fx.send_rx);
    assert!(
        land_packets
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "landing cleanup must send UpdateObject for dismount/flag removal"
    );
}
