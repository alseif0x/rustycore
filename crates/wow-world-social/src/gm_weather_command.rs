// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! GM `.wchange <type> <intensity>` command (`cs_misc.cpp:1535-1559`, Wave P2.206 / `#48`).

use wow_core::ObjectGuid;
use wow_packet::ServerPacket;
use wow_packet::packets::chat::{ChatMsg, ChatPkt};
use wow_packet::packets::misc::Weather;
use wow_world_core::session::HubRef;
use wow_world_core::session::directory::send_online_packet_from_core_like_cpp;

const LANG_UNIVERSAL_SYSTEM_LIKE_CPP: u32 = 0;

/// Attempt to parse and execute C++ `.wchange <type> <intensity>` (`cs_misc.cpp:1535-1559`)
/// for an account with GM security (`core.security > 0`, `RBAC_PERM_COMMAND_WCHANGE`).
///
/// Returns `true` if the chat text was consumed as a GM `.wchange` command (so the
/// caller must not broadcast it as normal chat), or `false` if the text is normal chat
/// or the sender lacks GM security.
pub(crate) fn try_handle_gm_wchange_command_like_cpp(hub: &HubRef<'_>, text: &str) -> bool {
    if hub.core.security == 0 {
        return false;
    }
    let trimmed = text.trim();
    let Some(rest) = trimmed
        .strip_prefix(".wchange")
        .or_else(|| trimmed.strip_prefix(".WCHANGE"))
    else {
        return false;
    };
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return false;
    }

    let mut parts = rest.split_whitespace();
    let parsed = match (parts.next(), parts.next(), parts.next()) {
        (Some(type_str), Some(intensity_str), None) => {
            match (type_str.parse::<u32>(), intensity_str.parse::<f32>()) {
                (Ok(wtype), Ok(intensity)) if intensity.is_finite() => Ok((wtype, intensity)),
                _ => Err("Syntax: .wchange <type> <intensity> (type: 0=Fine, 1=Rain, 2=Snow, 3=Storm, 86=Thunders, 90=BlackRain; intensity: 0.0-1.0)"),
            }
        }
        _ => Err("Syntax: .wchange <type> <intensity> (type: 0=Fine, 1=Rain, 2=Snow, 3=Storm, 86=Thunders, 90=BlackRain; intensity: 0.0-1.0)"),
    };

    let (weather_type_id, intensity) = match parsed {
        Ok(v) => v,
        Err(msg) => {
            send_gm_system_message(hub, msg.to_string());
            return true;
        }
    };

    match hub.gm_set_current_zone_weather_like_cpp(weather_type_id, intensity) {
        Ok((zone_id, weather_state, clamped_intensity, recipients)) => {
            let pkt_bytes = Weather::new(weather_state, clamped_intensity, false).to_bytes();
            let mut delivered_self = false;
            let self_guid = hub.core.player_guid();
            for guid in recipients {
                if Some(guid) == self_guid {
                    delivered_self = true;
                }
                let _ = send_online_packet_from_core_like_cpp(hub.core, guid, pkt_bytes.clone());
            }
            if !delivered_self {
                // Ensure the invoking GM receives the packet even in single-session test setups
                // where the player is not registered in `PlayerRegistry`.
                let _ = hub
                    .core
                    .packet_publication_access_like_cpp()
                    .send_packet(&Weather::new(weather_state, clamped_intensity, false));
            }
            send_gm_system_message(
                hub,
                format!(
                    "Weather for zone {zone_id} changed to state {weather_state} (intensity {clamped_intensity:.2})."
                ),
            );
        }
        Err(err_msg) => {
            send_gm_system_message(hub, err_msg.to_string());
        }
    }
    true
}

fn send_gm_system_message(hub: &HubRef<'_>, text: String) {
    let pkt = ChatPkt {
        msg_type: ChatMsg::System,
        language: LANG_UNIVERSAL_SYSTEM_LIKE_CPP,
        sender_guid: ObjectGuid::EMPTY,
        sender_name: String::new(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text,
        virtual_realm: hub.core.virtual_realm_address(),
    };
    hub.core.packet_publication_access_like_cpp().send_packet(&pkt);
}
