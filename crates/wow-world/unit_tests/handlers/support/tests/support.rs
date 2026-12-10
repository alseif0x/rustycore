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
