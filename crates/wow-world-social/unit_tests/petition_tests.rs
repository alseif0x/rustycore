// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Petition handler tests migrated from `wow-world` under `#1441` T2.

use crate::test_host_support::SocialTestHost;
use crate::{
    RepresentedDeclinePetitionLikeCpp, RepresentedQueryPetitionLikeCpp,
    RepresentedSignPetitionLikeCpp,
};
use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_packet::WorldPacket;

fn sign_petition_packet(petition_guid: ObjectGuid, choice: u8) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bytes(&petition_guid.to_raw_bytes());
    pkt.write_uint8(choice);
    pkt.reset_read();
    pkt
}

fn decline_petition_packet(petition_guid: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bytes(&petition_guid.to_raw_bytes());
    pkt.reset_read();
    pkt
}

fn query_petition_packet(petition_id: u32, item_guid: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(petition_id);
    pkt.write_bytes(&item_guid.to_raw_bytes());
    pkt.reset_read();
    pkt
}

#[tokio::test]
async fn sign_petition_records_guid_and_choice_like_cpp_without_runtime_mgr() {
    let (mut host, send_rx) = SocialTestHost::new();
    let petition_guid = ObjectGuid::create_item(1, 91_777);

    host.trade_cx()
        .handle_sign_petition(sign_petition_packet(petition_guid, 1))
        .await;

    assert_eq!(
        host.social.represented_sign_petitions_for_test_like_cpp(),
        &[RepresentedSignPetitionLikeCpp {
            petition_guid,
            choice: 1,
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn decline_petition_records_guid_like_cpp_without_client_notification() {
    let (mut host, send_rx) = SocialTestHost::new();
    let petition_guid = ObjectGuid::create_item(1, 91_778);

    host.trade_cx()
        .handle_decline_petition(decline_petition_packet(petition_guid));

    assert_eq!(
        host.social
            .represented_decline_petitions_for_test_like_cpp(),
        &[RepresentedDeclinePetitionLikeCpp { petition_guid }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn query_petition_without_runtime_mgr_sends_not_found_like_cpp() {
    let (mut host, send_rx) = SocialTestHost::new();
    let item_guid = ObjectGuid::create_item(1, 91_779);

    host.trade_cx()
        .handle_query_petition(query_petition_packet(123, item_guid));

    assert_eq!(
        host.social.represented_query_petitions_for_test_like_cpp(),
        &[RepresentedQueryPetitionLikeCpp {
            petition_id: 123,
            item_guid,
        }]
    );

    let bytes = send_rx.try_recv().expect("query petition response");
    let mut body = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        body.server_opcode(),
        Some(ServerOpcodes::QueryPetitionResponse)
    );
    assert_eq!(
        body.read_uint16().unwrap(),
        ServerOpcodes::QueryPetitionResponse as u16
    );
    assert_eq!(body.read_uint32().unwrap(), item_guid.counter() as u32);
    assert!(!body.read_bit().unwrap());
    assert_eq!(body.remaining(), 0);
}
