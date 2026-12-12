// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Support handler registration & WorldSession policy-wiring tests.
//!
//! Runtime support handler scenarios live in
//! `wow-world-lifecycle/unit_tests/support_tests.rs`.

use super::*;
use wow_packet::packets::misc::GmTicketSystemStatus;

#[tokio::test]
async fn support_status_dispatch_borrows_process_policy_like_cpp() {
    let (mut session, send_rx) = make_session();
    session.set_state(crate::session::SessionState::LoggedIn);
    let catalogs = crate::session::SessionHandlerCatalogsLikeCpp {
        support_feature_policy: Arc::new(crate::session::SupportFeaturePolicyLikeCpp {
            support_enabled: false,
            ..Default::default()
        }),
        ..Default::default()
    };
    let bytes = (ClientOpcodes::GmTicketGetSystemStatus as u16).to_le_bytes();

    session
        .dispatch_packet(&catalogs, WorldPacket::from_bytes(&bytes))
        .await;

    let bytes = send_rx.try_recv().expect("GM ticket system status packet");
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_int32().unwrap(), GmTicketSystemStatus::DISABLED);
}

#[test]
fn bug_report_support_config_flag_is_session_wired_like_cpp() {
    let (mut session, _send_rx) = make_session();
    assert!(session.represented_support_enabled_like_cpp());
    assert!(!session.represented_support_bugs_enabled_like_cpp());
    assert!(!session.represented_bug_system_status_like_cpp());

    session.set_represented_support_enabled_like_cpp(false);
    session.set_represented_support_bugs_enabled_like_cpp(true);
    assert!(!session.represented_bug_system_status_like_cpp());

    session.set_represented_support_enabled_like_cpp(true);
    session.set_represented_support_bugs_enabled_like_cpp(true);
    assert!(session.represented_support_bugs_enabled_like_cpp());
    assert!(session.represented_bug_system_status_like_cpp());

    session.set_represented_support_complaints_enabled_like_cpp(true);
    assert!(session.represented_support_complaints_enabled_like_cpp());
    assert!(session.represented_complaint_system_status_like_cpp());

    session.set_represented_support_suggestions_enabled_like_cpp(true);
    assert!(session.represented_support_suggestions_enabled_like_cpp());
    assert!(session.represented_suggestion_system_status_like_cpp());

    session.set_represented_support_enabled_like_cpp(false);
    assert!(!session.represented_suggestion_system_status_like_cpp());

    session.set_represented_support_enabled_like_cpp(true);
    session.set_represented_support_bugs_enabled_like_cpp(false);
    assert!(!session.represented_support_bugs_enabled_like_cpp());
    assert!(!session.represented_bug_system_status_like_cpp());
}

#[test]
fn bug_report_handler_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::BugReport)
        .expect("BugReport handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
    assert_eq!(entry.handler_name, "handle_bug_report");
}

#[test]
fn gm_ticket_get_system_status_handler_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::GmTicketGetSystemStatus)
        .expect("GmTicketGetSystemStatus handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::Inplace);
    assert_eq!(entry.handler_name, "handle_gm_ticket_get_system_status");
}

#[test]
fn gm_ticket_acknowledge_survey_handler_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::GmTicketAcknowledgeSurvey)
        .expect("GmTicketAcknowledgeSurvey handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::Inplace);
    assert_eq!(entry.handler_name, "handle_gm_ticket_acknowledge_survey");
}

#[test]
fn complaint_handler_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::Complaint)
        .expect("Complaint handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
    assert_eq!(entry.handler_name, "handle_complaint");
}

#[test]
fn submit_user_feedback_handler_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::SubmitUserFeedback)
        .expect("SubmitUserFeedback handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
    assert_eq!(entry.handler_name, "handle_submit_user_feedback");
}

#[test]
fn support_ticket_submit_suggestion_handler_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::SupportTicketSubmitSuggestion)
        .expect("SupportTicketSubmitSuggestion handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
    assert_eq!(
        entry.handler_name,
        "handle_support_ticket_submit_suggestion"
    );
}

#[test]
fn support_ticket_submit_bug_handler_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::SupportTicketSubmitBug)
        .expect("SupportTicketSubmitBug handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
    assert_eq!(entry.handler_name, "handle_support_ticket_submit_bug");
}

#[test]
fn support_ticket_submit_complaint_handler_metadata_matches_cpp() {
    let entry = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::SupportTicketSubmitComplaint)
        .expect("SupportTicketSubmitComplaint handler entry");

    assert_eq!(entry.status, SessionStatus::LoggedIn);
    assert_eq!(entry.processing, PacketProcessing::ThreadUnsafe);
    assert_eq!(entry.handler_name, "handle_support_ticket_submit_complaint");
}

#[test]
fn object_update_recovery_handler_metadata_matches_cpp() {
    let failed = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::ObjectUpdateFailed)
        .expect("ObjectUpdateFailed handler entry");
    assert_eq!(failed.status, SessionStatus::LoggedIn);
    assert_eq!(failed.processing, PacketProcessing::Inplace);
    assert_eq!(failed.handler_name, "handle_object_update_failed");

    let rescued = crate::session::registry::registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::ObjectUpdateRescued)
        .expect("ObjectUpdateRescued handler entry");
    assert_eq!(rescued.status, SessionStatus::LoggedIn);
    assert_eq!(rescued.processing, PacketProcessing::Inplace);
    assert_eq!(rescued.handler_name, "handle_object_update_rescued");
}

#[tokio::test]
async fn object_update_failed_for_self_runs_logout_player_finalization_like_cpp() {
    let (mut session, send_rx) = make_session();
    let player_guid = wow_core::ObjectGuid::create_player(1, 9001);
    let creature_guid = wow_core::ObjectGuid::create_world_object(
        wow_core::guid::HighGuid::Creature,
        0,
        1,
        571,
        0,
        7,
        11,
    );
    session.set_state(crate::session::SessionState::LoggedIn);
    session.set_player_guid(Some(player_guid));
    session
        .core
        .client_visible_guids_like_cpp
        .insert(creature_guid);
    let catalogs = crate::session::SessionHandlerCatalogsLikeCpp::default();

    let encode_failed = |guid: wow_core::ObjectGuid| {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_uint16(ClientOpcodes::ObjectUpdateFailed as u16);
        pkt.write_packed_guid(&guid);
        WorldPacket::from_bytes(pkt.data())
    };

    // Negative control: non-self object removes seen GUID without triggering LogoutPlayer(true).
    session
        .dispatch_packet(&catalogs, encode_failed(creature_guid))
        .await;
    assert!(
        !session
            .core
            .client_visible_guids_like_cpp
            .contains(&creature_guid)
    );
    assert_eq!(session.state(), crate::session::SessionState::LoggedIn);
    assert!(session.finalization_report_like_cpp().is_none());
    assert!(send_rx.try_recv().is_err());

    // Positive: self player GUID triggers LogoutPlayer(true) (CharacterSelection finalization)
    // directly without SMSG_LOGOUT_RESPONSE; without persistence ports the finalization fails
    // closed (RetainAndEscalate) rather than stranding player_logout_like_cpp = true.
    session
        .dispatch_packet(&catalogs, encode_failed(player_guid))
        .await;
    let report = session
        .finalization_report_like_cpp()
        .expect("self ObjectUpdateFailed must run LogoutPlayer(true) finalization");
    assert_eq!(report.mode, crate::FinalizationMode::CharacterSelection);
    assert_eq!(
        report.disposition,
        crate::FinalizationDisposition::RetainAndEscalate
    );
    assert_eq!(
        report.outcome(crate::FinalizationStep::LoginAccountOffline),
        crate::FinalizationOutcome::NotAttempted
    );

    let mut opcodes = Vec::new();
    while let Ok(raw) = send_rx.try_recv() {
        if raw.len() >= 2 {
            opcodes.push(u16::from_le_bytes([raw[0], raw[1]]));
        }
    }
    assert!(
        !opcodes.contains(&(wow_constants::ServerOpcodes::LogoutResponse as u16)),
        "ObjectUpdateFailed must call LogoutPlayer(true) directly without SMSG_LOGOUT_RESPONSE"
    );
}
