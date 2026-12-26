// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Support, GM-ticket, bug-report, and object-update recovery handler tests
//! migrated from `wow-world` under `#1441` T3a onto [`LifecycleTestHost`].

use std::sync::{Arc, Mutex};

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::{
    ComplaintResult, GmTicketSystemStatus, SUPPORT_SPAM_TYPE_CHAT_LIKE_CPP,
};

use crate::test_host_support::LifecycleTestHost;

struct RecordingSupportBugReportPortLikeCpp {
    requests: Mutex<Vec<wow_persistence::SupportBugReportWriteRequestLikeCpp>>,
    outcome: wow_persistence::PersistenceOutcomeLikeCpp,
}

impl RecordingSupportBugReportPortLikeCpp {
    fn new(outcome: wow_persistence::PersistenceOutcomeLikeCpp) -> Arc<Self> {
        Arc::new(Self {
            requests: Mutex::new(Vec::new()),
            outcome,
        })
    }

    fn requests(&self) -> Vec<wow_persistence::SupportBugReportWriteRequestLikeCpp> {
        self.requests.lock().unwrap().clone()
    }
}

impl wow_persistence::SupportBugReportPersistencePortLikeCpp
    for RecordingSupportBugReportPortLikeCpp
{
    fn persist_bug_report_like_cpp<'a>(
        &'a self,
        request: wow_persistence::SupportBugReportWriteRequestLikeCpp,
    ) -> wow_persistence::PersistenceFutureLikeCpp<'a, wow_persistence::PersistenceOutcomeLikeCpp>
    {
        self.requests.lock().unwrap().push(request);
        let outcome = self.outcome.clone();
        Box::pin(async move { outcome })
    }
}

fn bug_report_packet(report_type: bool, diag_info: &str, text: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(report_type);
    pkt.write_bits(diag_info.len() as u32, 12);
    pkt.write_bits(text.len() as u32, 10);
    pkt.flush_bits();
    pkt.write_string(diag_info);
    pkt.write_string(text);
    pkt.reset_read();
    pkt
}

fn submit_user_feedback_packet(is_suggestion: bool, note: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(571);
    pkt.write_float(1.25);
    pkt.write_float(2.5);
    pkt.write_float(3.75);
    pkt.write_float(4.0);
    pkt.write_int32(9);
    pkt.write_bits((note.len() + 1) as u32, 24);
    pkt.write_bit(is_suggestion);
    pkt.write_string(note);
    pkt.write_uint8(0);
    pkt.reset_read();
    pkt
}

fn support_ticket_submit_bug_packet(message: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(571);
    pkt.write_float(1.25);
    pkt.write_float(2.5);
    pkt.write_float(3.75);
    pkt.write_float(4.0);
    pkt.write_int32(9);
    pkt.write_bits(message.len() as u32, 10);
    pkt.write_string(message);
    pkt
}

fn support_ticket_submit_complaint_packet(note: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    let target = ObjectGuid::create_player(1, 42);
    pkt.write_int32(571);
    pkt.write_float(1.25);
    pkt.write_float(2.5);
    pkt.write_float(3.75);
    pkt.write_float(4.0);
    pkt.write_int32(9);
    pkt.write_packed_guid(&target);
    pkt.write_int32(1);
    pkt.write_int32(2);
    pkt.write_int32(4);
    pkt.write_uint32(0); // ChatLog.Lines.Count
    pkt.write_bit(false); // ReportLineIndex.HasValue
    pkt.flush_bits();
    pkt.write_bits(note.len() as u32, 10);
    pkt.write_bit(false); // MailInfo
    pkt.write_bit(false); // CalendarInfo
    pkt.write_bit(false); // PetInfo
    pkt.write_bit(false); // GuildInfo
    pkt.write_bit(false); // LFGListSearchResult
    pkt.write_bit(false); // LFGListApplicant
    pkt.write_bit(false); // ClubMessage
    pkt.write_bit(false); // ClubFinderResult
    pkt.write_bit(false); // Unused910
    pkt.flush_bits();
    pkt.write_uint32(0); // HorusChatLog.Lines.Count
    pkt.write_string(note);
    pkt
}

fn support_ticket_submit_suggestion_packet(message: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(571);
    pkt.write_float(1.25);
    pkt.write_float(2.5);
    pkt.write_float(3.75);
    pkt.write_float(4.0);
    pkt.write_int32(9);
    pkt.write_bits(message.len() as u32, 10);
    pkt.write_string(message);
    pkt
}

fn object_update_recovery_packet(guid: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&guid);
    pkt.reset_read();
    pkt
}

#[tokio::test]
async fn gm_ticket_get_case_status_sends_empty_case_status_like_cpp_todo_handler() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.support_cx()
        .handle_gm_ticket_get_case_status(WorldPacket::new_empty())
        .await;

    let bytes = send_rx.try_recv().expect("GM ticket case status packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::GmTicketCaseStatus as u16
    );

    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), 0);
}

#[tokio::test]
async fn gm_ticket_get_system_status_uses_support_enabled_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.support_cx()
        .handle_gm_ticket_get_system_status(WorldPacket::new_empty())
        .await;

    let bytes = send_rx.try_recv().expect("GM ticket system status packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::GmTicketSystemStatus as u16
    );

    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_int32().unwrap(), GmTicketSystemStatus::ENABLED);

    host.support_policy.support_enabled = false;
    host.support_cx()
        .handle_gm_ticket_get_system_status(WorldPacket::new_empty())
        .await;

    let bytes = send_rx
        .try_recv()
        .expect("disabled GM ticket system status packet");
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_int32().unwrap(), GmTicketSystemStatus::DISABLED);
}

#[tokio::test]
async fn gm_ticket_acknowledge_survey_consumes_case_id_and_is_silent_like_cpp_todo_handler() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(123);

    host.support_cx()
        .handle_gm_ticket_acknowledge_survey(pkt)
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn complaint_sends_result_zero_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    let offender_guid = ObjectGuid::create_player(1, 42);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint8(SUPPORT_SPAM_TYPE_CHAT_LIKE_CPP);
    pkt.write_packed_guid(&offender_guid);
    pkt.write_uint32(0x0102_0304);
    pkt.write_uint32(55);
    pkt.write_uint32(7);
    pkt.write_uint32(9);
    pkt.write_bits(11, 12);
    pkt.write_string("hello world");

    host.support_cx().handle_complaint(pkt).await;

    let bytes = send_rx.try_recv().expect("complaint result packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::ComplaintResult as u16
    );

    let mut response = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(
        response.read_uint32().unwrap(),
        SUPPORT_SPAM_TYPE_CHAT_LIKE_CPP as u32
    );
    assert_eq!(response.read_uint8().unwrap(), ComplaintResult::OK_LIKE_CPP);
}

#[tokio::test]
async fn submit_user_feedback_obeys_support_system_gates_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.support_cx()
        .handle_submit_user_feedback(submit_user_feedback_packet(true, "suggestion"))
        .await;
    host.support_cx()
        .handle_submit_user_feedback(submit_user_feedback_packet(false, "bug"))
        .await;
    assert!(send_rx.try_recv().is_err());

    host.support_policy.support_enabled = true;
    host.support_policy.suggestions_enabled = true;
    host.support_cx()
        .handle_submit_user_feedback(submit_user_feedback_packet(true, "suggestion"))
        .await;
    assert!(send_rx.try_recv().is_err());

    host.support_policy.suggestions_enabled = false;
    host.support_policy.bugs_enabled = true;
    host.support_cx()
        .handle_submit_user_feedback(submit_user_feedback_packet(false, "bug"))
        .await;
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn support_ticket_submit_suggestion_obeys_support_system_gate_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.support_cx()
        .handle_support_ticket_submit_suggestion(support_ticket_submit_suggestion_packet(
            "suggest me",
        ))
        .await;
    assert!(send_rx.try_recv().is_err());

    host.support_policy.support_enabled = true;
    host.support_policy.suggestions_enabled = true;
    let player_guid = ObjectGuid::create_player(1, 54_261);
    host.set_player_guid(Some(player_guid));
    let note = "track-a-54261-suggestion-commit";
    host.support_cx()
        .handle_support_ticket_submit_suggestion(support_ticket_submit_suggestion_packet(note))
        .await;
    assert!(send_rx.try_recv().is_err());

    let mgr = wow_world_core::support_mgr::global_support_mgr_like_cpp();
    let created = mgr
        .list_tickets_like_cpp(wow_persistence::SupportTicketKindLikeCpp::Suggestion, false)
        .into_iter()
        .find(|t| t.player_guid == player_guid && t.note == note)
        .expect("CMSG_SUPPORT_TICKET_SUBMIT_SUGGESTION must commit to SupportMgr");
    assert_eq!(created.map_id, 571);
    let _ = mgr.commit_delete_ticket_like_cpp(
        wow_persistence::SupportTicketKindLikeCpp::Suggestion,
        created.id,
    );
}

#[tokio::test]
async fn support_ticket_submit_bug_obeys_support_system_gate_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.support_cx()
        .handle_support_ticket_submit_bug(support_ticket_submit_bug_packet("broken"))
        .await;
    assert!(send_rx.try_recv().is_err());

    host.support_policy.support_enabled = true;
    host.support_policy.bugs_enabled = true;
    let player_guid = ObjectGuid::create_player(1, 54_262);
    host.set_player_guid(Some(player_guid));
    let note = "track-a-54261-bug-commit";
    host.support_cx()
        .handle_support_ticket_submit_bug(support_ticket_submit_bug_packet(note))
        .await;
    assert!(send_rx.try_recv().is_err());

    let mgr = wow_world_core::support_mgr::global_support_mgr_like_cpp();
    let created = mgr
        .list_tickets_like_cpp(wow_persistence::SupportTicketKindLikeCpp::Bug, false)
        .into_iter()
        .find(|t| t.player_guid == player_guid && t.note == note)
        .expect("CMSG_SUPPORT_TICKET_SUBMIT_BUG must commit to SupportMgr");
    assert_eq!(created.map_id, 571);
    let _ = mgr
        .commit_delete_ticket_like_cpp(wow_persistence::SupportTicketKindLikeCpp::Bug, created.id);
}

#[tokio::test]
async fn support_ticket_submit_complaint_obeys_support_system_gate_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();

    host.support_cx()
        .handle_support_ticket_submit_complaint(support_ticket_submit_complaint_packet("report"))
        .await;
    assert!(send_rx.try_recv().is_err());

    host.support_policy.support_enabled = true;
    host.support_policy.complaints_enabled = true;
    host.support_cx()
        .handle_support_ticket_submit_complaint(support_ticket_submit_complaint_packet(
            "report enabled",
        ))
        .await;
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn bug_report_is_silent_when_bug_support_disabled_like_cpp_default() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    host.support_cx()
        .handle_bug_report(bug_report_packet(true, "diag", "bug"))
        .await;

    assert!(!host.support_policy.bugs_enabled);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn bug_report_reaches_the_typed_support_port_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    host.support_policy.bugs_enabled = true;
    let port = RecordingSupportBugReportPortLikeCpp::new(
        wow_persistence::PersistenceOutcomeLikeCpp::Applied { rows: 0 },
    );
    host.lifecycle
        .set_support_bug_report_persistence_port_like_cpp(port.clone());

    host.support_cx()
        .handle_bug_report(bug_report_packet(true, "diag blob", "client bug"))
        .await;

    assert_eq!(
        port.requests(),
        vec![wow_persistence::SupportBugReportWriteRequestLikeCpp {
            text: "client bug".to_owned(),
            diagnostic_info: "diag blob".to_owned(),
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn bug_report_missing_or_failed_port_remains_wire_silent_like_cpp() {
    let (mut missing, missing_rx) = LifecycleTestHost::new();
    missing.support_policy.bugs_enabled = true;
    missing
        .support_cx()
        .handle_bug_report(bug_report_packet(true, "diag", "missing"))
        .await;
    assert!(missing_rx.try_recv().is_err());

    let (mut failed, failed_rx) = LifecycleTestHost::new();
    failed.support_policy.bugs_enabled = true;
    let port = RecordingSupportBugReportPortLikeCpp::new(
        wow_persistence::PersistenceOutcomeLikeCpp::Failed {
            reason: "forced bug-report failure".to_owned(),
        },
    );
    failed
        .lifecycle
        .set_support_bug_report_persistence_port_like_cpp(port.clone());
    failed
        .support_cx()
        .handle_bug_report(bug_report_packet(true, "diag", "failed"))
        .await;
    assert_eq!(port.requests().len(), 1);
    assert!(failed_rx.try_recv().is_err());
}

#[tokio::test]
async fn object_update_failed_removes_seen_object_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    let object_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 7, 9);
    host.core.client_visible_guids_like_cpp.insert(object_guid);

    let needs_logout = host
        .support_cx()
        .handle_object_update_failed(object_update_recovery_packet(object_guid))
        .await;

    assert!(!needs_logout);
    assert!(
        !host
            .core
            .client_visible_guids_like_cpp
            .contains(&object_guid)
    );
    assert!(!host.lifecycle.player_logout_like_cpp());
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn object_update_failed_for_player_requests_logout_player_like_cpp() {
    struct RecordingSupportHost {
        inner: LifecycleTestHost,
        self_logout_calls: usize,
    }

    impl crate::SupportHandlerHostLikeCpp<()> for RecordingSupportHost {
        fn support_handler_cx_like_cpp<'a>(
            &'a mut self,
            _catalogs: &'a (),
        ) -> crate::SupportHandlerCxLikeCpp<'a> {
            self.inner.support_cx()
        }

        fn logout_player_after_object_update_failed_like_cpp<'a>(
            &'a mut self,
            _catalogs: &'a (),
        ) -> wow_handler::HandlerFuture<'a, ()> {
            self.self_logout_calls += 1;
            Box::pin(async {})
        }
    }

    let (mut inner, send_rx) = LifecycleTestHost::new();
    let player_guid = ObjectGuid::create_player(1, 9001);
    let creature_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 7, 10);
    inner.set_player_guid(Some(player_guid));
    inner.core.client_visible_guids_like_cpp.insert(player_guid);
    inner
        .core
        .client_visible_guids_like_cpp
        .insert(creature_guid);

    let mut builder = wow_handler::RegistryBuilder::<RecordingSupportHost, ()>::new();
    crate::register_support_handlers_like_cpp(&mut builder).expect("support handlers register");
    let registry = builder.build();
    let entry = registry
        .get(wow_constants::ClientOpcodes::ObjectUpdateFailed)
        .expect("ObjectUpdateFailed registered");

    let mut host = RecordingSupportHost {
        inner,
        self_logout_calls: 0,
    };

    // Negative control: creature GUID erases seen GUID and does not invoke LogoutPlayer(true).
    (entry.handler)(&mut host, &(), object_update_recovery_packet(creature_guid)).await;
    assert_eq!(host.self_logout_calls, 0);
    assert!(
        !host
            .inner
            .core
            .client_visible_guids_like_cpp
            .contains(&creature_guid)
    );

    // Positive: self player GUID invokes LogoutPlayer(true) without leaving player_logout orphaned.
    (entry.handler)(&mut host, &(), object_update_recovery_packet(player_guid)).await;
    assert_eq!(host.self_logout_calls, 1);
    assert!(!host.inner.lifecycle.player_logout_like_cpp());
    assert!(
        host.inner
            .core
            .client_visible_guids_like_cpp
            .contains(&player_guid)
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn object_update_rescued_reinserts_seen_object_like_cpp() {
    let (mut host, send_rx) = LifecycleTestHost::new();
    let object_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, 8, 3);
    assert!(
        !host
            .core
            .client_visible_guids_like_cpp
            .contains(&object_guid)
    );

    host.support_cx()
        .handle_object_update_rescued(object_update_recovery_packet(object_guid))
        .await;

    assert!(
        host.core
            .client_visible_guids_like_cpp
            .contains(&object_guid)
    );
    assert!(send_rx.try_recv().is_err());
}
