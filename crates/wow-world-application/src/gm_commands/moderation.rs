// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! GM moderation commands: `.kick`, `.mute`, `.unmute`, `.ban {account,character,playeraccount}`,
//! `.unban {account,character,playeraccount}` (`cs_misc.cpp`, `cs_ban.cpp`, Wave P2.224 / `#48`).

use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt};
use wow_persistence::PersistenceOutcomeLikeCpp;
use wow_world_core::account_mute_registry::{
    global_account_moderation_port_like_cpp, set_live_account_mute_time_like_cpp,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_online_packet_from_core_like_cpp,
};
use wow_world_social::command_parser::tokenize_gm_args_like_cpp;

/// Parse C++ TrinityCore `TimeStringToSecs` (`1d2h30m`, `60s`, `-1` permanent, or plain seconds).
/// Returns `Ok(secs)` where `<= 0` represents a permanent ban.
pub(crate) fn parse_duration_secs_like_cpp(spec: &str) -> Result<i64, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Missing duration.".to_string());
    }
    if trimmed == "-1" {
        return Ok(-1);
    }
    if let Ok(raw_secs) = trimmed.parse::<i64>() {
        return Ok(raw_secs);
    }
    let mut total: i64 = 0;
    let mut num_buf = String::new();
    let mut parsed_any = false;
    for ch in trimmed.chars() {
        if ch.is_ascii_digit() {
            num_buf.push(ch);
            continue;
        }
        let val: i64 = num_buf
            .parse()
            .map_err(|_| format!("Invalid duration '{trimmed}'."))?;
        num_buf.clear();
        let mult: i64 = match ch.to_ascii_lowercase() {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'd' => 86_400,
            'w' => 604_800,
            _ => return Err(format!("Unknown duration unit '{ch}' in '{trimmed}'.")),
        };
        total = total.saturating_add(val.saturating_mul(mult));
        parsed_any = true;
    }
    if !num_buf.is_empty() {
        let val: i64 = num_buf
            .parse()
            .map_err(|_| format!("Invalid duration '{trimmed}'."))?;
        total = total.saturating_add(val);
        parsed_any = true;
    }
    if !parsed_any {
        return Err(format!("Invalid duration '{trimmed}'."));
    }
    Ok(total)
}

fn actor_name<H: SessionHubHostLikeCpp>(host: &H) -> String {
    host.core()
        .with_owned_player_like_cpp(|p| p.unit().world().name().to_owned())
        .unwrap_or_else(|| "GM".to_string())
}

fn notify_player_system<H: SessionHubHostLikeCpp>(host: &H, guid: ObjectGuid, text: &str) {
    let pkt = ChatPkt {
        msg_type: ChatMsg::System,
        language: 0,
        sender_guid: ObjectGuid::EMPTY,
        sender_name: String::new(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text: text.to_owned(),
        virtual_realm: host.core().virtual_realm_address(),
    };
    let _ = send_online_packet_from_core_like_cpp(host.core(), guid, pkt.to_bytes());
}

/// `.kick <player> [reason]` (`RBAC_PERM_COMMAND_KICK = 510`).
pub(super) fn handle_kick<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(target_name) = tokens.first() else {
        return "Syntax: .kick <player> [reason]".to_string();
    };
    let reason = if tokens.len() > 1 {
        tokens[1..].join(" ")
    } else {
        "No reason given".to_string()
    };
    let Some(target) = online_who_players_from_core_like_cpp(host.core())
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(target_name))
    else {
        return format!("Player '{target_name}' not found online.");
    };
    if target.security > host.core().security {
        return "You cannot kick a player with higher security level.".to_string();
    }
    let kicked = host
        .core()
        .kick_packet_spoof_affected_sessions_like_cpp(&[target.account_id]);
    format!(
        "Kicked player {} (account {}, sessions={}): {reason}",
        target.name, target.account_id, kicked
    )
}

/// `.mute <player> <minutes> [reason]` (`RBAC_PERM_COMMAND_MUTE = 515`).
pub(super) async fn handle_mute<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    if tokens.len() < 2 {
        return "Syntax: .mute <player> <minutes> [reason]".to_string();
    }
    let target_name = &tokens[0];
    let Ok(minutes) = tokens[1].parse::<u32>() else {
        return "Invalid mute duration in minutes.".to_string();
    };
    if minutes == 0 {
        return "Mute duration must be at least 1 minute.".to_string();
    }
    let reason = if tokens.len() > 2 {
        tokens[2..].join(" ")
    } else {
        "No reason".to_string()
    };
    let muted_by = actor_name(host);
    let online_target = online_who_players_from_core_like_cpp(host.core())
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(target_name));

    let port = global_account_moderation_port_like_cpp();
    let (account_id, target_guid, display_name) = if let Some(target) = online_target {
        if target.security > host.core().security {
            return "You cannot mute a player with higher security level.".to_string();
        }
        (target.account_id, Some(target.guid), target.name)
    } else if let Some(port) = port.as_ref() {
        let Some(acct_id) = port
            .resolve_character_account_id_by_name_like_cpp(target_name.clone())
            .await
        else {
            return format!("Player '{target_name}' not found.");
        };
        (acct_id, None, target_name.clone())
    } else {
        return format!("Player '{target_name}' not found online.");
    };

    let duration_secs = i64::from(minutes).saturating_mul(60);
    let mute_time = if target_guid.is_some() {
        unix_now().saturating_add(duration_secs)
    } else {
        // Offline player: negative mutetime activates on next login (WorldSocket.cpp:830).
        -duration_secs
    };

    if let Some(port) = port.as_ref() {
        match port
            .mute_account_like_cpp(
                account_id,
                mute_time,
                minutes,
                muted_by.clone(),
                reason.clone(),
            )
            .await
        {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason: err }
            | PersistenceOutcomeLikeCpp::Unknown { reason: err } => {
                return format!("Failed to persist mute for {display_name}: {err}");
            }
        }
    }

    if let Some(guid) = target_guid {
        set_live_account_mute_time_like_cpp(account_id, mute_time);
        notify_player_system(
            host,
            guid,
            &format!(
                "Your chat has been disabled for {minutes} minutes by {muted_by}. Reason: {reason}."
            ),
        );
    }
    format!("Muted {display_name} (account {account_id}) for {minutes} minutes. Reason: {reason}")
}

/// `.unmute <player>` (`RBAC_PERM_COMMAND_UNMUTE = 532`).
pub(super) async fn handle_unmute<H: SessionHubHostLikeCpp>(host: &H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(target_name) = tokens.first() else {
        return "Syntax: .unmute <player>".to_string();
    };
    let online_target = online_who_players_from_core_like_cpp(host.core())
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(target_name));

    let port = global_account_moderation_port_like_cpp();
    let (account_id, target_guid, display_name) = if let Some(target) = online_target {
        (target.account_id, Some(target.guid), target.name)
    } else if let Some(port) = port.as_ref() {
        let Some(acct_id) = port
            .resolve_character_account_id_by_name_like_cpp(target_name.clone())
            .await
        else {
            return format!("Player '{target_name}' not found.");
        };
        (acct_id, None, target_name.clone())
    } else {
        return format!("Player '{target_name}' not found online.");
    };

    if let Some(port) = port.as_ref() {
        match port.unmute_account_like_cpp(account_id).await {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason }
            | PersistenceOutcomeLikeCpp::Unknown { reason } => {
                return format!("Failed to persist unmute for {display_name}: {reason}");
            }
        }
    }

    set_live_account_mute_time_like_cpp(account_id, 0);
    if let Some(guid) = target_guid {
        notify_player_system(host, guid, "Your chat has been enabled.");
    }
    format!("Unmuted {display_name} (account {account_id}).")
}

/// `.ban {account|character|playeraccount} <name> <duration> <reason>`.
pub(super) async fn handle_ban<H: SessionHubHostLikeCpp>(
    host: &H,
    by_account_username: bool,
    args: &str,
) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    if tokens.len() < 3 {
        return "Syntax: .ban <account|character|playeraccount> <name> <duration> <reason>"
            .to_string();
    }
    let name = &tokens[0];
    let duration_secs = match parse_duration_secs_like_cpp(&tokens[1]) {
        Ok(secs) => secs,
        Err(msg) => return msg,
    };
    let reason = tokens[2..].join(" ");
    let banned_by = actor_name(host);
    let port = global_account_moderation_port_like_cpp();

    let account_id = if by_account_username {
        if let Ok(id) = name.parse::<u32>() {
            Some(id)
        } else if let Some(port) = port.as_ref() {
            port.resolve_account_id_by_username_like_cpp(name.clone())
                .await
        } else {
            None
        }
    } else if let Some(online) = online_who_players_from_core_like_cpp(host.core())
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
    {
        if online.security > host.core().security {
            return "You cannot ban a player with higher security level.".to_string();
        }
        Some(online.account_id)
    } else if let Some(port) = port.as_ref() {
        port.resolve_character_account_id_by_name_like_cpp(name.clone())
            .await
    } else {
        None
    };

    let Some(account_id) = account_id else {
        return format!("Target '{name}' not found.");
    };

    if let Some(port) = port.as_ref() {
        match port
            .ban_account_like_cpp(account_id, duration_secs, banned_by, reason.clone())
            .await
        {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason: err }
            | PersistenceOutcomeLikeCpp::Unknown { reason: err } => {
                return format!("Failed to persist ban for account {account_id}: {err}");
            }
        }
    }

    let kicked = host
        .core()
        .kick_packet_spoof_affected_sessions_like_cpp(&[account_id]);
    format!(
        "Banned account {account_id} (target '{name}', duration={duration_secs}s, kicked={kicked}): {reason}"
    )
}

/// `.unban {account|character|playeraccount} <name>`.
pub(super) async fn handle_unban<H: SessionHubHostLikeCpp>(
    host: &H,
    by_account_username: bool,
    args: &str,
) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(name) = tokens.first() else {
        return "Syntax: .unban <account|character|playeraccount> <name>".to_string();
    };
    let port = global_account_moderation_port_like_cpp();
    let account_id = if by_account_username {
        if let Ok(id) = name.parse::<u32>() {
            Some(id)
        } else if let Some(port) = port.as_ref() {
            port.resolve_account_id_by_username_like_cpp(name.clone())
                .await
        } else {
            None
        }
    } else if let Some(online) = online_who_players_from_core_like_cpp(host.core())
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
    {
        Some(online.account_id)
    } else if let Some(port) = port.as_ref() {
        port.resolve_character_account_id_by_name_like_cpp(name.clone())
            .await
    } else {
        None
    };

    let Some(account_id) = account_id else {
        return format!("Target '{name}' not found.");
    };

    if let Some(port) = port.as_ref() {
        match port.unban_account_like_cpp(account_id).await {
            PersistenceOutcomeLikeCpp::Applied { .. } => {}
            PersistenceOutcomeLikeCpp::Failed { reason }
            | PersistenceOutcomeLikeCpp::Unknown { reason } => {
                return format!("Failed to unban account {account_id}: {reason}");
            }
        }
    }
    format!("Unbanned account {account_id} (target '{name}').")
}

/// `.channel set ownership <channel> <on|off>` (`cs_message.cpp:64-124`,
/// `RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP = 465`, Wave P2.227).
pub(super) async fn handle_channel_set_ownership<H: SessionHubHostLikeCpp>(
    host: &H,
    args: &str,
) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    if tokens.len() < 2 {
        return "Syntax: .channel set ownership <channel> <on|off>".to_string();
    }
    let channel_name = tokens[0].trim();
    if channel_name.is_empty() {
        return "Syntax: .channel set ownership <channel> <on|off>".to_string();
    }
    let grant_ownership = match tokens[1].to_ascii_lowercase().as_str() {
        "on" | "1" | "true" | "yes" => true,
        "off" | "0" | "false" | "no" => false,
        _ => return "Syntax: .channel set ownership <channel> <on|off>".to_string(),
    };

    if let Some(port) =
        wow_world_core::channel_persistence::global_channel_persistence_port_like_cpp()
    {
        match port
            .update_channel_ownership_like_cpp(channel_name.to_owned(), grant_ownership)
            .await
        {
            wow_persistence::ChannelPersistenceOutcomeLikeCpp::Committed => {}
            wow_persistence::ChannelPersistenceOutcomeLikeCpp::PreCommitFailure(err)
            | wow_persistence::ChannelPersistenceOutcomeLikeCpp::UnknownCommit(err) => {
                return format!(
                    "Failed to persist ownership change for channel '{channel_name}': {err}"
                );
            }
        }
    }

    if let Some(reg) = host.core().directory.channel_registry.as_ref() {
        let team_mask = match wow_world_core::session::state::hub_support::player_team_for_race_cpp(
            host.hub_ref().player_race_like_cpp(),
        ) {
            wow_constants::Team::Horde => 2,
            _ => 1,
        };
        let _ = reg.set_ownership_by_name_like_cpp(team_mask, channel_name, grant_ownership);
    }

    if grant_ownership {
        format!("Channel {channel_name} Parental Control (ownership) enabled.")
    } else {
        format!("Channel {channel_name} Parental Control (ownership) disabled.")
    }
}
