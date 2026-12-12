// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World-composition realm-channel routing test (single-session channel
//! handler tests live in `wow-world-social/unit_tests/chat_tests/`).

use super::*;
use crate::handlers::test_support::session_helpers::{
    cal_get_num_pending, gm_ticket_get_case_status,
};

#[tokio::test]
async fn realm_connection_responses_route_to_realm_channel_like_cpp_after_connect_to() {
    let (mut session, instance_rx, realm_rx) = make_session_with_realm_send();

    session
        .handle_request_lfg_list_blacklist(WorldPacket::new_empty())
        .await;
    session
        .handle_lfg_list_get_status(WorldPacket::new_empty())
        .await;
    cal_get_num_pending(&mut session, WorldPacket::new_empty()).await;
    gm_ticket_get_case_status(&mut session, WorldPacket::new_empty()).await;
    session
        .handle_request_raid_info(WorldPacket::new_empty())
        .await;
    session
        .handle_battle_pet_request_journal_lock(battle_pet_request_journal_lock_packet())
        .await;

    let expected = [
        ServerOpcodes::LfgListUpdateBlacklist,
        ServerOpcodes::LfgUpdateStatus,
        ServerOpcodes::CalendarSendNumPending,
        ServerOpcodes::GmTicketCaseStatus,
        ServerOpcodes::InstanceInfo,
        ServerOpcodes::BattlePetJournalLockAcquired,
        ServerOpcodes::BattlePetJournal,
    ];

    for opcode in expected {
        let bytes = realm_rx.try_recv().expect("realm-routed packet");
        assert_eq!(u16::from_le_bytes([bytes[0], bytes[1]]), opcode as u16);
    }
    assert!(realm_rx.try_recv().is_err());
    assert!(instance_rx.try_recv().is_err());
}
