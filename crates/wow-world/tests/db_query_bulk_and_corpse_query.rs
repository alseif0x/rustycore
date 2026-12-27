// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Regressions moved out of `unit_tests/handlers/character_tests/misc_3.rs`
//! to preserve hotspot headroom under workspace `cargo fmt`.

use std::sync::Arc;

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_core::session::SessionHubHostLikeCpp;

fn make_public_session(
    cap: usize,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let (_pkt_tx, pkt_rx) = flume::unbounded::<WorldPacket>();
    let (inst_tx, inst_rx) = flume::bounded::<Vec<u8>>(cap);
    let (realm_tx, realm_rx) = flume::bounded::<Vec<u8>>(cap);
    let mut session = WorldSession::new(
        1,
        "TEST".to_string(),
        0,
        2,
        2,
        54261,
        Vec::new(),
        "enUS".to_string(),
        pkt_rx,
        inst_tx,
        build_dispatch_table(),
    );
    SessionHubHostLikeCpp::core_mut(&mut session).install_realm_send_channel_for_test(realm_tx);
    (session, inst_rx, realm_rx)
}

async fn dispatch_client_packet(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    mut pkt: WorldPacket,
) {
    pkt.reset_read();
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("opcode {opcode:?} must be registered"));
    (entry.handler)(session, catalogs, pkt).await;
}

#[tokio::test]
async fn db_query_bulk_raw_blob_cache_is_not_sent_as_typed_cpp_storage() {
    let (mut session, instance_rx, realm_rx) = make_public_session(1);
    let mut cache = wow_data::HotfixBlobCache::new();
    cache.insert_blob(0x919B_E54E, 198647, vec![0xAA; 408]);
    let catalogs = SessionHandlerCatalogsLikeCpp {
        hotfixes: Arc::new(cache),
        ..Default::default()
    };
    let mut request = WorldPacket::new_empty();
    request.write_uint32(0x919B_E54E);
    request.write_bits(1, 13);
    request.flush_bits();
    request.write_int32(198647);
    dispatch_client_packet(&mut session, &catalogs, ClientOpcodes::DbQueryBulk, request).await;

    let bytes = realm_rx.try_recv().expect("db reply");
    assert!(instance_rx.try_recv().is_err());
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::DbReply as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), 0x919B_E54E);
    assert_eq!(pkt.read_int32().unwrap(), 198647);
    let _timestamp = pkt.read_int32().unwrap();
    assert_eq!(pkt.read_bits(3).unwrap(), 3);
    assert_eq!(pkt.read_uint32().unwrap(), 0);
    assert!(realm_rx.try_recv().is_err());
}

#[tokio::test]
async fn query_corpse_transport_without_runtime_corpse_sends_cpp_default_shape() {
    let (mut session, inst_rx, realm_rx) = make_public_session(1);
    session.set_state(SessionState::LoggedIn);
    let player = ObjectGuid::create_player(1, 0xAABB_CCDD);
    let transport = ObjectGuid::create_world_object(HighGuid::Transport, 0, 1, 571, 0, 77, 42);
    let mut req = WorldPacket::new_empty();
    req.write_packed_guid(&player);
    req.write_packed_guid(&transport);
    dispatch_client_packet(
        &mut session,
        &SessionHandlerCatalogsLikeCpp::default(),
        ClientOpcodes::QueryCorpseTransport,
        req,
    )
    .await;

    // SMSG_CORPSE_TRANSPORT_QUERY is a realm-connection opcode (Opcodes.cpp).
    assert!(inst_rx.try_recv().is_err());
    let bytes = realm_rx.try_recv().expect("corpse transport response");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::CorpseTransportQuery as u16
    );
    let mut r = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(r.read_packed_guid().unwrap(), player);
    assert_eq!(
        (
            r.read_float().unwrap(),
            r.read_float().unwrap(),
            r.read_float().unwrap(),
            r.read_float().unwrap(),
            r.remaining()
        ),
        (0.0, 0.0, 0.0, 0.0, 0)
    );
}
