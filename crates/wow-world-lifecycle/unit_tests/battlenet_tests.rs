// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Battle.net ticket handler regression tests migrated from `wow-world` under
//! `#1441` T3a onto [`LifecycleTestHost`].

use wow_constants::ServerOpcodes;
use wow_packet::WorldPacket;
use wow_packet::packets::battlenet::ChangeRealmTicket;

use crate::test_host_support::LifecycleTestHost;

#[tokio::test]
async fn change_realm_ticket_sets_secret_and_sends_cpp_response() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    let secret = [0x5Au8; 32];

    host.battlenet_cx()
        .handle_change_realm_ticket(ChangeRealmTicket {
            token: 0xCAFE_BABE,
            secret,
        })
        .await;

    assert_eq!(host.core.realm_list_secret_like_cpp(), &secret);

    let bytes = send_rx.try_recv().expect("change realm ticket response");
    let mut pkt = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::ChangeRealmTicketResponse as u16
    );
    assert_eq!(pkt.read_uint32().unwrap(), 0xCAFE_BABE);
    assert!(pkt.read_bit().unwrap());
    assert_eq!(
        pkt.read_uint32().unwrap(),
        "WorldserverRealmListTicket".len() as u32
    );
    assert_eq!(
        pkt.read_string("WorldserverRealmListTicket".len()).unwrap(),
        "WorldserverRealmListTicket"
    );
}
