// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! GM `.wchange <type> <intensity>` command (`cs_misc.cpp:1535-1559`, Wave P2.206 / P2.212 / `#48`).

use wow_packet::ServerPacket;
use wow_packet::packets::misc::Weather;
use wow_world_core::session::HubRef;
use wow_world_core::session::directory::send_online_packet_from_core_like_cpp;

/// Execute C++ `.wchange <type> <intensity>` (`cs_misc.cpp:1535-1559`) after
/// RBAC permission `RBAC_PERM_COMMAND_WCHANGE` (`535`) has already been verified.
///
/// Broadcasts `SMSG_WEATHER` (`0x26A6`) to all players in the GM's current zone
/// (and guarantees self-delivery even in isolated single-session test setups),
/// returning the system feedback text to send back to the GM.
pub fn execute_gm_wchange_args_like_cpp(hub: &HubRef<'_>, args: &str) -> String {
    let mut parts = args.split_whitespace();
    let (weather_type_id, intensity) = match (parts.next(), parts.next(), parts.next()) {
        (Some(type_str), Some(intensity_str), None) => {
            match (type_str.parse::<u32>(), intensity_str.parse::<f32>()) {
                (Ok(wtype), Ok(intensity)) if intensity.is_finite() => (wtype, intensity),
                _ => {
                    return "Syntax: .wchange <type> <intensity> (type: 0=Fine, 1=Rain, 2=Snow, 3=Storm, 86=Thunders, 90=BlackRain; intensity: 0.0-1.0)".to_string();
                }
            }
        }
        _ => {
            return "Syntax: .wchange <type> <intensity> (type: 0=Fine, 1=Rain, 2=Snow, 3=Storm, 86=Thunders, 90=BlackRain; intensity: 0.0-1.0)".to_string();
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
            format!(
                "Weather for zone {zone_id} changed to state {weather_state} (intensity {clamped_intensity:.2})."
            )
        }
        Err(err_msg) => err_msg.to_string(),
    }
}
