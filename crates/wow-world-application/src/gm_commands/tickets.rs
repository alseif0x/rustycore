// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live RBAC-gated GM `.ticket` commands (`cs_ticket.cpp`, Wave P2.216 / `#48`).
//!
//! Covers all 29 live commands from TrinityCore 3.4.3 `ticket_commandscript`:
//! - `.ticket {bug|complaint|suggestion} {list|closedlist|view|assign|unassign|comment|close|delete}`
//! - `.ticket reset {all|bug|complaint|suggestion}`
//! - `.ticket togglesystem`
//!
//! Durability invariant: DB mutations execute strictly outside `SupportMgr` locks
//! via `SupportBugReportPersistencePortLikeCpp`, and live memory mutates only
//! after persistence reports `Applied` (or when no DB port is attached in tests).

use std::sync::Arc;

use wow_core::ObjectGuid;
use wow_data::{
    RBAC_PERM_COMMAND_GM, RBAC_PERM_COMMAND_TICKET, RBAC_PERM_COMMAND_TICKET_RESET_ALL,
    RBAC_PERM_COMMANDS_BE_ASSIGNED_TICKET, RbacAccountPermissionsLikeCpp,
};
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt};
use wow_persistence::{
    PersistenceOutcomeLikeCpp, SupportBugReportPersistencePortLikeCpp, SupportTicketKindLikeCpp,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_online_packet_from_core_like_cpp,
};
use wow_world_core::support_mgr::{
    PreparedSupportTicketSaveLikeCpp, format_ticket_action_like_cpp, format_ticket_view_like_cpp,
    global_support_mgr_like_cpp,
};
use wow_world_lifecycle::PlayerSaveHostLikeCpp;
use wow_world_social::command_parser::tokenize_gm_args_like_cpp;

const LANG_UNIVERSAL_SYSTEM_LIKE_CPP: u32 = 0;

fn actor_identity<H: SessionHubHostLikeCpp>(host: &H) -> (ObjectGuid, String, u8) {
    let guid = host.core().player_guid().unwrap_or(ObjectGuid::EMPTY);
    let name = host
        .core()
        .with_owned_player_like_cpp(|p| p.unit().world().name().to_owned())
        .unwrap_or_else(|| "Console".to_string());
    let security = host.core().security;
    (guid, name, security)
}

fn support_port_from_host<H: PlayerSaveHostLikeCpp>(
    host: &mut H,
) -> Option<Arc<dyn SupportBugReportPersistencePortLikeCpp>> {
    host.player_save_participants_like_cpp()
        .lifecycle
        .support_bug_report_persistence_port_like_cpp()
}

fn broadcast_gm_ticket_message<H: SessionHubHostLikeCpp>(host: &H, message: &str) {
    let core = host.core();
    let virtual_realm = core.virtual_realm_address();
    let pkt_bytes = ChatPkt {
        msg_type: ChatMsg::System,
        language: LANG_UNIVERSAL_SYSTEM_LIKE_CPP,
        sender_guid: ObjectGuid::EMPTY,
        sender_name: String::new(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text: message.to_owned(),
        virtual_realm,
    }
    .to_bytes();
    let caller_guid = core.player_guid();
    let mut delivered_to_caller = false;
    for player in online_who_players_from_core_like_cpp(core) {
        let is_ticket_gm = player.is_gm
            || RbacAccountPermissionsLikeCpp::account_live_permissions_like_cpp(player.account_id)
                .is_some_and(|p| p.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET));
        if is_ticket_gm {
            let _ = send_online_packet_from_core_like_cpp(core, player.guid, pkt_bytes.clone());
            if Some(player.guid) == caller_guid {
                delivered_to_caller = true;
            }
        }
    }
    if !delivered_to_caller {
        core.packet_publication_access_like_cpp()
            .send_packet(&ChatPkt {
                msg_type: ChatMsg::System,
                language: LANG_UNIVERSAL_SYSTEM_LIKE_CPP,
                sender_guid: ObjectGuid::EMPTY,
                sender_name: String::new(),
                target_guid: ObjectGuid::EMPTY,
                target_name: String::new(),
                prefix: String::new(),
                channel: String::new(),
                text: message.to_owned(),
                virtual_realm,
            });
    }
}

async fn persist_prepared_ticket(
    port: Option<&Arc<dyn SupportBugReportPersistencePortLikeCpp>>,
    prepared: &PreparedSupportTicketSaveLikeCpp,
) -> Result<(), String> {
    let Some(port) = port else {
        return Ok(());
    };
    let outcome = match prepared {
        PreparedSupportTicketSaveLikeCpp::Bug(t) => {
            port.save_bug_ticket_like_cpp(t.to_persist_row()).await
        }
        PreparedSupportTicketSaveLikeCpp::Complaint(c) => {
            port.save_complaint_ticket_like_cpp(c.to_persist_row())
                .await
        }
        PreparedSupportTicketSaveLikeCpp::Suggestion(t) => {
            port.save_suggestion_ticket_like_cpp(t.to_persist_row())
                .await
        }
    };
    match outcome {
        PersistenceOutcomeLikeCpp::Applied { .. } => Ok(()),
        PersistenceOutcomeLikeCpp::Failed { reason }
        | PersistenceOutcomeLikeCpp::Unknown { reason } => {
            Err(format!("Failed to persist ticket update: {reason}"))
        }
    }
}

async fn persist_delete_ticket(
    port: Option<&Arc<dyn SupportBugReportPersistencePortLikeCpp>>,
    kind: SupportTicketKindLikeCpp,
    id: u32,
) -> Result<(), String> {
    let Some(port) = port else {
        return Ok(());
    };
    let outcome = match kind {
        SupportTicketKindLikeCpp::Bug => port.delete_bug_ticket_like_cpp(id).await,
        SupportTicketKindLikeCpp::Complaint => port.delete_complaint_ticket_like_cpp(id).await,
        SupportTicketKindLikeCpp::Suggestion => port.delete_suggestion_ticket_like_cpp(id).await,
    };
    match outcome {
        PersistenceOutcomeLikeCpp::Applied { .. } => Ok(()),
        PersistenceOutcomeLikeCpp::Failed { reason }
        | PersistenceOutcomeLikeCpp::Unknown { reason } => {
            Err(format!("Failed to delete ticket #{id}: {reason}"))
        }
    }
}

async fn persist_reset_kind(
    port: Option<&Arc<dyn SupportBugReportPersistencePortLikeCpp>>,
    kind: SupportTicketKindLikeCpp,
) -> Result<(), String> {
    let Some(port) = port else {
        return Ok(());
    };
    let outcome = match kind {
        SupportTicketKindLikeCpp::Bug => port.delete_all_bug_tickets_like_cpp().await,
        SupportTicketKindLikeCpp::Complaint => port.delete_all_complaint_tickets_like_cpp().await,
        SupportTicketKindLikeCpp::Suggestion => port.delete_all_suggestion_tickets_like_cpp().await,
    };
    match outcome {
        PersistenceOutcomeLikeCpp::Applied { .. } => Ok(()),
        PersistenceOutcomeLikeCpp::Failed { reason }
        | PersistenceOutcomeLikeCpp::Unknown { reason } => Err(format!(
            "Failed to reset {} tickets: {reason}",
            kind.as_str()
        )),
    }
}

fn infer_security_from_permissions(perms: &RbacAccountPermissionsLikeCpp) -> u8 {
    if perms.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET_RESET_ALL) {
        3
    } else if perms.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET) {
        2
    } else if perms.has_permission_like_cpp(RBAC_PERM_COMMAND_GM) {
        1
    } else {
        0
    }
}

pub(super) fn handle_ticket_list(kind: SupportTicketKindLikeCpp, closed: bool) -> String {
    let mgr = global_support_mgr_like_cpp();
    let now = unix_now();
    let tickets = mgr.list_tickets_like_cpp(kind, closed);
    let header = if closed {
        format!("Showing list of closed {} tickets:", kind.as_str())
    } else {
        format!("Showing list of open {} tickets:", kind.as_str())
    };
    if tickets.is_empty() {
        return header;
    }
    let mut lines = Vec::with_capacity(tickets.len() + 1);
    lines.push(header);
    for t in &tickets {
        lines.push(format_ticket_view_like_cpp(t, false, now));
    }
    lines.join("\n")
}

pub(super) fn handle_ticket_view(kind: SupportTicketKindLikeCpp, args: &str) -> String {
    let Ok(id) = args.trim().parse::<u32>() else {
        return format!("Usage: .ticket {} view <ticketId>", kind.as_str());
    };
    let mgr = global_support_mgr_like_cpp();
    let Some(ticket) = mgr.get_ticket_base_like_cpp(kind, id) else {
        return "Ticket does not exist.".to_string();
    };
    if ticket.is_closed() {
        return "Ticket does not exist.".to_string();
    }
    let now = unix_now();
    let mut out = format_ticket_view_like_cpp(&ticket, true, now);
    if kind == SupportTicketKindLikeCpp::Complaint
        && let Some(comp) = mgr.get_complaint_like_cpp(id)
        && !comp.chat_lines.is_empty()
    {
        out.push_str(&format!(" Chat log lines: {}.", comp.chat_lines.len()));
    }
    out
}

pub(super) async fn handle_ticket_assign<H>(
    host: &mut H,
    kind: SupportTicketKindLikeCpp,
    args: &str,
) -> String
where
    H: SessionHubHostLikeCpp + PlayerSaveHostLikeCpp,
{
    let tokens = tokenize_gm_args_like_cpp(args);
    if tokens.len() < 2 {
        return format!(
            "Usage: .ticket {} assign <ticketId> <gmName>",
            kind.as_str()
        );
    }
    let Ok(id) = tokens[0].parse::<u32>() else {
        return "Invalid ticket ID.".to_string();
    };
    let target_name_query = tokens[1].as_str();
    let (actor_guid, actor_name, actor_sec) = actor_identity(host);

    // Resolve target GM (either caller self or an online player in PlayerRegistry).
    let (target_guid, target_name, target_security) = if actor_name
        .eq_ignore_ascii_case(target_name_query)
    {
        if !host
            .hub_ref()
            .has_rbac_permission_like_cpp(RBAC_PERM_COMMANDS_BE_ASSIGNED_TICKET)
        {
            return "Target player cannot be assigned tickets.".to_string();
        }
        (actor_guid, actor_name, actor_sec)
    } else {
        let found = online_who_players_from_core_like_cpp(host.core())
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(target_name_query));
        let Some(p) = found else {
            return "Target player cannot be assigned tickets.".to_string();
        };
        let perms = RbacAccountPermissionsLikeCpp::account_live_permissions_like_cpp(p.account_id);
        let can_be_assigned = perms.as_ref().map_or(p.is_gm, |perm| {
            perm.has_permission_like_cpp(RBAC_PERM_COMMANDS_BE_ASSIGNED_TICKET)
        });
        if !can_be_assigned {
            return "Target player cannot be assigned tickets.".to_string();
        }
        let sec = perms
            .as_deref()
            .map_or(if p.is_gm { 2 } else { 0 }, infer_security_from_permissions);
        (p.guid, p.name, sec)
    };

    let mgr = global_support_mgr_like_cpp();
    let prepared = match mgr.prepare_assign_like_cpp(
        kind,
        id,
        actor_guid,
        target_guid,
        target_name.clone(),
        target_security,
    ) {
        Ok(p) => p,
        Err(msg) => return msg,
    };
    let port = support_port_from_host(host);
    if let Err(err) = persist_prepared_ticket(port.as_ref(), &prepared).await {
        return err;
    }
    let msg = format_ticket_action_like_cpp(prepared.base(), None, Some(&target_name), None, None);
    mgr.commit_saved_ticket_like_cpp(prepared, unix_now());
    broadcast_gm_ticket_message(host, &msg);
    String::new()
}

pub(super) async fn handle_ticket_unassign<H>(
    host: &mut H,
    kind: SupportTicketKindLikeCpp,
    args: &str,
) -> String
where
    H: SessionHubHostLikeCpp + PlayerSaveHostLikeCpp,
{
    let Ok(id) = args.trim().parse::<u32>() else {
        return format!("Usage: .ticket {} unassign <ticketId>", kind.as_str());
    };
    let (_actor_guid, actor_name, actor_sec) = actor_identity(host);
    let mgr = global_support_mgr_like_cpp();

    let assigned_sec_override = mgr
        .get_ticket_base_like_cpp(kind, id)
        .filter(|t| t.is_assigned())
        .and_then(|t| {
            online_who_players_from_core_like_cpp(host.core())
                .into_iter()
                .find(|p| p.guid == t.assigned_to)
                .and_then(|p| {
                    RbacAccountPermissionsLikeCpp::account_live_permissions_like_cpp(p.account_id)
                        .map(|perms| infer_security_from_permissions(perms.as_ref()))
                })
        });

    let (prepared, prev_assigned) =
        match mgr.prepare_unassign_like_cpp(kind, id, actor_sec, assigned_sec_override) {
            Ok(p) => p,
            Err(msg) => return msg,
        };
    let port = support_port_from_host(host);
    if let Err(err) = persist_prepared_ticket(port.as_ref(), &prepared).await {
        return err;
    }
    let msg = format_ticket_action_like_cpp(
        prepared.base(),
        None,
        Some(&prev_assigned),
        Some(&actor_name),
        None,
    );
    mgr.commit_saved_ticket_like_cpp(prepared, unix_now());
    broadcast_gm_ticket_message(host, &msg);
    String::new()
}

pub(super) async fn handle_ticket_comment<H>(
    host: &mut H,
    kind: SupportTicketKindLikeCpp,
    args: &str,
) -> String
where
    H: SessionHubHostLikeCpp + PlayerSaveHostLikeCpp,
{
    let trimmed = args.trim();
    let Some((id_part, comment_part)) = trimmed.split_once(char::is_whitespace) else {
        return format!(
            "Usage: .ticket {} comment <ticketId> <comment>",
            kind.as_str()
        );
    };
    let Ok(id) = id_part.parse::<u32>() else {
        return "Invalid ticket ID.".to_string();
    };
    let comment = comment_part.trim();
    if comment.is_empty() {
        return format!(
            "Usage: .ticket {} comment <ticketId> <comment>",
            kind.as_str()
        );
    }
    let (actor_guid, actor_name, _) = actor_identity(host);
    let mgr = global_support_mgr_like_cpp();
    let prepared = match mgr.prepare_comment_like_cpp(kind, id, actor_guid, comment.to_owned()) {
        Ok(p) => p,
        Err(msg) => return msg,
    };
    let port = support_port_from_host(host);
    if let Err(err) = persist_prepared_ticket(port.as_ref(), &prepared).await {
        return err;
    }
    let assigned_opt = (!prepared.base().assigned_to_name.is_empty())
        .then_some(prepared.base().assigned_to_name.as_str());
    let mut msg = format_ticket_action_like_cpp(prepared.base(), None, assigned_opt, None, None);
    msg.push_str(&format!(" {actor_name} added comment: [{comment}]."));
    mgr.commit_saved_ticket_like_cpp(prepared, unix_now());
    broadcast_gm_ticket_message(host, &msg);
    String::new()
}

pub(super) async fn handle_ticket_close<H>(
    host: &mut H,
    kind: SupportTicketKindLikeCpp,
    args: &str,
) -> String
where
    H: SessionHubHostLikeCpp + PlayerSaveHostLikeCpp,
{
    let Ok(id) = args.trim().parse::<u32>() else {
        return format!("Usage: .ticket {} close <ticketId>", kind.as_str());
    };
    let (actor_guid, actor_name, _) = actor_identity(host);
    let mgr = global_support_mgr_like_cpp();
    let prepared = match mgr.prepare_close_like_cpp(kind, id, actor_guid) {
        Ok(p) => p,
        Err(msg) => return msg,
    };
    let port = support_port_from_host(host);
    if let Err(err) = persist_prepared_ticket(port.as_ref(), &prepared).await {
        return err;
    }
    let msg = format_ticket_action_like_cpp(prepared.base(), Some(&actor_name), None, None, None);
    mgr.commit_saved_ticket_like_cpp(prepared, unix_now());
    broadcast_gm_ticket_message(host, &msg);
    String::new()
}

pub(super) async fn handle_ticket_delete<H>(
    host: &mut H,
    kind: SupportTicketKindLikeCpp,
    args: &str,
) -> String
where
    H: SessionHubHostLikeCpp + PlayerSaveHostLikeCpp,
{
    let Ok(id) = args.trim().parse::<u32>() else {
        return format!("Usage: .ticket {} delete <ticketId>", kind.as_str());
    };
    let (_actor_guid, actor_name, _) = actor_identity(host);
    let mgr = global_support_mgr_like_cpp();
    let base = match mgr.check_deletable_like_cpp(kind, id) {
        Ok(b) => b,
        Err(msg) => return msg,
    };
    let port = support_port_from_host(host);
    if let Err(err) = persist_delete_ticket(port.as_ref(), kind, id).await {
        return err;
    }
    let msg = format_ticket_action_like_cpp(&base, None, None, None, Some(&actor_name));
    mgr.commit_delete_ticket_like_cpp(kind, id);
    broadcast_gm_ticket_message(host, &msg);
    String::new()
}

pub(super) async fn handle_ticket_reset<H>(
    host: &mut H,
    kind: Option<SupportTicketKindLikeCpp>,
) -> String
where
    H: SessionHubHostLikeCpp + PlayerSaveHostLikeCpp,
{
    let mgr = global_support_mgr_like_cpp();
    let kinds: &[SupportTicketKindLikeCpp] = match kind {
        Some(k) => std::slice::from_ref(match k {
            SupportTicketKindLikeCpp::Bug => &SupportTicketKindLikeCpp::Bug,
            SupportTicketKindLikeCpp::Complaint => &SupportTicketKindLikeCpp::Complaint,
            SupportTicketKindLikeCpp::Suggestion => &SupportTicketKindLikeCpp::Suggestion,
        }),
        None => &[
            SupportTicketKindLikeCpp::Bug,
            SupportTicketKindLikeCpp::Complaint,
            SupportTicketKindLikeCpp::Suggestion,
        ],
    };
    if kinds.iter().any(|&k| mgr.open_ticket_count_like_cpp(k) > 0) {
        return "Command failed: there are still open tickets.".to_string();
    }
    let port = support_port_from_host(host);
    for &k in kinds {
        if let Err(err) = persist_reset_kind(port.as_ref(), k).await {
            return err;
        }
        mgr.commit_reset_kind_like_cpp(k);
    }
    "All tickets have been reset.".to_string()
}

pub(super) fn handle_ticket_togglesystem() -> String {
    let mgr = global_support_mgr_like_cpp();
    if !mgr.tickets_config_enabled_like_cpp() {
        return "Ticket system is disabled by config.".to_string();
    }
    let enabled = mgr.toggle_support_system_status_like_cpp(true);
    if enabled {
        "Ticket system is now ON.".to_string()
    } else {
        "Ticket system is now OFF.".to_string()
    }
}
