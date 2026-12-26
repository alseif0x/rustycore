// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Server lifecycle, MOTD, and global/GM broadcast GM commands
//! (`cs_server.cpp`, `cs_message.cpp`, Wave P2.235 / `#48`).

use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt, ChatServerMessage, PrintNotification};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_realm_packet_to_guids_from_core_like_cpp,
};
use wow_world_core::world_ops_runtime::{
    RESTART_EXIT_CODE_LIKE_CPP, SERVER_MSG_STRING_LIKE_CPP, SHUTDOWN_EXIT_CODE_LIKE_CPP,
    SHUTDOWN_MASK_FORCE_LIKE_CPP, SHUTDOWN_MASK_IDLE_LIKE_CPP, SHUTDOWN_MASK_RESTART_LIKE_CPP,
    format_shutdown_time_like_cpp, global_world_ops_control_like_cpp,
};

use super::moderation::parse_duration_secs_like_cpp;

const LANG_UNIVERSAL_SYSTEM_LIKE_CPP: u32 = 0;

/// Broadcast a `CONNECTION_TYPE_REALM` packet to all eligible online players via
/// tracked directory helpers, falling back to direct self-delivery when the caller
/// is absent from the online directory (e.g. single-session unit tests).
fn broadcast_realm_packet_like_cpp<H: SessionHubHostLikeCpp>(
    host: &H,
    pkt: &impl ServerPacket,
    gm_only: bool,
) -> usize {
    let core = host.core();
    let bytes = pkt.to_bytes();
    let self_guid = core.player_guid();
    let guids: Vec<ObjectGuid> = online_who_players_from_core_like_cpp(core)
        .into_iter()
        .filter(|p| !gm_only || p.security > 0)
        .map(|p| p.guid)
        .collect();

    let mut delivered = 0_usize;
    if !guids.is_empty() && send_realm_packet_to_guids_from_core_like_cpp(core, &guids, &bytes) {
        delivered = guids.len();
    }

    let self_eligible = !gm_only || core.security > 0;
    let self_in_list = self_guid.is_some_and(|guid| guids.contains(&guid));
    if self_eligible && !self_in_list {
        core.send_packet_realm(pkt);
        delivered += 1;
    }
    delivered
}

fn is_ascii_digits(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit())
}

fn is_signed_int_token(token: &str) -> bool {
    let digits = token.strip_prefix('-').unwrap_or(token);
    is_ascii_digits(digits)
}

/// Parse C++ `server_commandscript::ShutdownServer` arguments:
/// `<delay_secs|duration> [exit_code] [reason]` (`cs_server.cpp:460-513`).
fn parse_shutdown_args_like_cpp(
    args: &str,
    default_exit_code: u8,
) -> Result<(u32, u8, String), String> {
    let trimmed = args.trim();
    if trimmed.is_empty() {
        return Err(
            "Syntax: .server <shutdown|restart|idleshutdown|idlerestart> <delay_secs|cancel> [exit_code] [reason]"
                .to_string(),
        );
    }
    if trimmed.len() > 255 {
        return Err("Shutdown arguments must not exceed 255 characters.".to_string());
    }

    let mut iter = trimmed.split_whitespace();
    let Some(delay_token) = iter.next() else {
        return Err("Missing shutdown delay.".to_string());
    };
    if delay_token.eq_ignore_ascii_case("cancel") {
        return Err("You do not have permission to cancel server shutdown.".to_string());
    }

    let delay_secs: u32 = if is_ascii_digits(delay_token) {
        delay_token
            .parse::<u32>()
            .map_err(|_| format!("Invalid shutdown delay '{delay_token}'."))?
    } else {
        let parsed = parse_duration_secs_like_cpp(delay_token)
            .map_err(|_| format!("Invalid shutdown delay '{delay_token}'."))?;
        if parsed <= 0 {
            return Err(format!("Shutdown delay '{delay_token}' must be > 0."));
        }
        u32::try_from(parsed)
            .map_err(|_| format!("Shutdown delay '{delay_token}' is too large."))?
    };

    let rest: Vec<&str> = iter.collect();
    let (exit_code, reason) = if let Some(&second) = rest.first() {
        if is_signed_int_token(second) {
            let parsed_code = second
                .parse::<i32>()
                .map_err(|_| format!("Invalid exit code '{second}'."))?;
            if !(0..=125).contains(&parsed_code) {
                return Err("Exit code must be between 0 and 125.".to_string());
            }
            (parsed_code as u8, rest[1..].join(" "))
        } else {
            (default_exit_code, rest.join(" "))
        }
    } else {
        (default_exit_code, String::new())
    };

    Ok((delay_secs, exit_code, reason))
}

fn schedule_server_shutdown_like_cpp<H: SessionHubHostLikeCpp>(
    host: &H,
    args: &str,
    mask: u32,
    default_exit_code: u8,
) -> String {
    let (delay_secs, exit_code, reason) =
        match parse_shutdown_args_like_cpp(args, default_exit_code) {
            Ok(parsed) => parsed,
            Err(msg) => return msg,
        };

    let ops = global_world_ops_control_like_cpp();
    if ops.status_snapshot_like_cpp().stop_requested {
        return "Server shutdown is already in progress.".to_string();
    }

    if let Some(ann) = ops.shutdown_serv_like_cpp(delay_secs, mask, exit_code, reason.clone()) {
        let pkt = ChatServerMessage {
            message_id: ann.message_id,
            string_param: ann.string_param,
        };
        broadcast_realm_packet_like_cpp(host, &pkt, false);
    }

    let action = if (mask & SHUTDOWN_MASK_RESTART_LIKE_CPP) != 0 {
        "restart"
    } else {
        "shutdown"
    };
    let qualifier = if (mask & SHUTDOWN_MASK_IDLE_LIKE_CPP) != 0 {
        "idle "
    } else if (mask & SHUTDOWN_MASK_FORCE_LIKE_CPP) != 0 {
        "forced "
    } else {
        ""
    };
    let time_str = format_shutdown_time_like_cpp(delay_secs);
    if reason.is_empty() {
        format!("Scheduled {qualifier}server {action} in {time_str} (exit_code={exit_code}).")
    } else {
        format!(
            "Scheduled {qualifier}server {action} in {time_str} (exit_code={exit_code}): {reason}"
        )
    }
}

/// `.server shutdown <delay_secs|cancel> [exit_code] [reason]` (`734`).
pub(super) fn handle_server_shutdown<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    schedule_server_shutdown_like_cpp(host, args, 0, SHUTDOWN_EXIT_CODE_LIKE_CPP)
}

/// `.server shutdown force <delay_secs> [exit_code] [reason]` (`839`).
pub(super) fn handle_server_shutdown_force<H: SessionHubHostLikeCpp>(
    host: &H,
    args: &str,
) -> String {
    schedule_server_shutdown_like_cpp(
        host,
        args,
        SHUTDOWN_MASK_FORCE_LIKE_CPP,
        SHUTDOWN_EXIT_CODE_LIKE_CPP,
    )
}

/// `.server restart <delay_secs|cancel> [exit_code] [reason]` (`727`).
pub(super) fn handle_server_restart<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    schedule_server_shutdown_like_cpp(
        host,
        args,
        SHUTDOWN_MASK_RESTART_LIKE_CPP,
        RESTART_EXIT_CODE_LIKE_CPP,
    )
}

/// `.server restart force <delay_secs> [exit_code] [reason]` (`840`).
pub(super) fn handle_server_restart_force<H: SessionHubHostLikeCpp>(
    host: &H,
    args: &str,
) -> String {
    schedule_server_shutdown_like_cpp(
        host,
        args,
        SHUTDOWN_MASK_FORCE_LIKE_CPP | SHUTDOWN_MASK_RESTART_LIKE_CPP,
        RESTART_EXIT_CODE_LIKE_CPP,
    )
}

/// `.server idleshutdown <delay_secs> [exit_code] [reason]` (`723`).
pub(super) fn handle_server_idleshutdown<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    schedule_server_shutdown_like_cpp(
        host,
        args,
        SHUTDOWN_MASK_IDLE_LIKE_CPP,
        SHUTDOWN_EXIT_CODE_LIKE_CPP,
    )
}

/// `.server idlerestart <delay_secs> [exit_code] [reason]` (`721`).
pub(super) fn handle_server_idlerestart<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    schedule_server_shutdown_like_cpp(
        host,
        args,
        SHUTDOWN_MASK_RESTART_LIKE_CPP | SHUTDOWN_MASK_IDLE_LIKE_CPP,
        RESTART_EXIT_CODE_LIKE_CPP,
    )
}

/// `.server {shutdown,restart,idleshutdown,idlerestart} cancel` (`735`, `728`, `724`, `722`).
pub(super) fn handle_server_shutdown_cancel<H: SessionHubHostLikeCpp>(host: &H) -> String {
    let (old_timer, ann) = global_world_ops_control_like_cpp().shutdown_cancel_like_cpp();
    if let Some(ann) = ann {
        let pkt = ChatServerMessage {
            message_id: ann.message_id,
            string_param: ann.string_param,
        };
        broadcast_realm_packet_like_cpp(host, &pkt, false);
    }
    if old_timer > 0 {
        format!(
            "Server shutdown/restart cancelled (was {} remaining).",
            format_shutdown_time_like_cpp(old_timer)
        )
    } else {
        "No active server shutdown/restart to cancel.".to_string()
    }
}

/// `.server motd` (`736`).
pub(super) fn handle_server_motd() -> String {
    let motd = global_world_ops_control_like_cpp().motd_like_cpp();
    if motd.is_empty() {
        "Current Message of the Day: (none)".to_string()
    } else {
        format!("Current Message of the Day:\n{}", motd.replace('@', "\n"))
    }
}

/// `.server set motd <text>` (`733`).
pub(super) fn handle_server_set_motd<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let text = args.trim();
    if text.is_empty() {
        return "Syntax: .server set motd <text>".to_string();
    }
    global_world_ops_control_like_cpp().set_motd_like_cpp(text.to_string());
    for line in text.split('@') {
        let pkt = ChatServerMessage {
            message_id: SERVER_MSG_STRING_LIKE_CPP,
            string_param: line.to_string(),
        };
        broadcast_realm_packet_like_cpp(host, &pkt, false);
    }
    format!(
        "Message of the Day changed to:\n{}",
        text.replace('@', "\n")
    )
}

/// `.announce <text>` (`462`).
pub(super) fn handle_announce<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let text = args.trim();
    if text.is_empty() {
        return "Syntax: .announce <text>".to_string();
    }
    let pkt = ChatPkt {
        msg_type: ChatMsg::System,
        language: LANG_UNIVERSAL_SYSTEM_LIKE_CPP,
        sender_guid: ObjectGuid::EMPTY,
        sender_name: String::new(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text: format!("|cffff0000[System Message]:|r {text}"),
        virtual_realm: host.core().virtual_realm_address(),
    };
    let _ = broadcast_realm_packet_like_cpp(host, &pkt, false);
    String::new()
}

/// `.gmannounce <text>` (`466`).
pub(super) fn handle_gmannounce<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let text = args.trim();
    if text.is_empty() {
        return "Syntax: .gmannounce <text>".to_string();
    }
    let pkt = ChatPkt {
        msg_type: ChatMsg::System,
        language: LANG_UNIVERSAL_SYSTEM_LIKE_CPP,
        sender_guid: ObjectGuid::EMPTY,
        sender_name: String::new(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text: format!("|cffffff00[GM Announce]:|r {text}"),
        virtual_realm: host.core().virtual_realm_address(),
    };
    let _ = broadcast_realm_packet_like_cpp(host, &pkt, true);
    String::new()
}

/// `.notify <text>` (`470`).
pub(super) fn handle_notify<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let text = args.trim();
    if text.is_empty() {
        return "Syntax: .notify <text>".to_string();
    }
    let pkt = PrintNotification {
        notify_text: format!("Global Notification: {text}"),
    };
    let _ = broadcast_realm_packet_like_cpp(host, &pkt, false);
    String::new()
}

/// `.gmnotify <text>` (`468`).
pub(super) fn handle_gmnotify<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let text = args.trim();
    if text.is_empty() {
        return "Syntax: .gmnotify <text>".to_string();
    }
    let pkt = PrintNotification {
        notify_text: format!("GM Notification: {text}"),
    };
    let _ = broadcast_realm_packet_like_cpp(host, &pkt, true);
    String::new()
}
