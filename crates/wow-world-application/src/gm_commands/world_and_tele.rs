// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! World, GM mode, teleport, inspection, and persistence GM commands
//! (`cs_gm.cpp`, `cs_tele.cpp`, `cs_go.cpp`, `cs_server.cpp`, `cs_npc.cpp`, `cs_misc.cpp`).

use wow_core::Position;
use wow_data::GameTeleStoreLikeCpp;
use wow_entities::PlayerPendingSummonLikeCpp;
use wow_packet::ServerPacket;
use wow_packet::packets::world_services::SummonRequest;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_online_packet_from_core_like_cpp,
};
use wow_world_entities::{PlayerTeleportHostLikeCpp, teleport_to_with_options_checked};
use wow_world_lifecycle::PlayerSaveHostLikeCpp;
use wow_world_social::command_parser::tokenize_gm_args_like_cpp;

use super::{GmCommandCatalogsLikeCpp, parse_optional_bool_toggle};

/// C++ `PLAYER_FLAGS_GM` (`Player.h:435`).
pub(crate) const PLAYER_FLAGS_GM_LIKE_CPP: u32 = 0x0000_0008;

/// C++ `TELE_TO_GM_MODE` (`Player.h`).
const TELE_TO_GM_MODE_LIKE_CPP: u32 = 0x01;

pub(super) fn handle_gm_mode<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let desired = match parse_optional_bool_toggle(args) {
        Ok(v) => v,
        Err(msg) => return msg.to_string(),
    };

    let Some((now_on, update)) = host.core().with_owned_player_mut_like_cpp(|player| {
        let currently_on =
            player.is_game_master_like_cpp() || player.has_player_flag(PLAYER_FLAGS_GM_LIKE_CPP);
        let target = desired.unwrap_or(currently_on);
        if desired.is_some() {
            // C++ `Player::SetGameMaster` (`Player.cpp:2050-2075`) updates both
            // `PLAYER_EXTRA_GM_ON` (checked by `Map::CannotEnter` / raid admission)
            // and `PLAYER_FLAGS_GM` (client `<GM>` chat/UI badge).
            player.set_game_master_like_cpp(target);
            if target {
                player.set_player_flag(PLAYER_FLAGS_GM_LIKE_CPP);
            } else {
                player.remove_player_flag(PLAYER_FLAGS_GM_LIKE_CPP);
            }
        }
        let update = desired.map(|_| player.values_update(false));
        (target, update)
    }) else {
        return "Player state unavailable.".to_string();
    };

    if let Some(update) = update {
        host.core().send_player_values_update_like_cpp(&update);
    }

    if now_on {
        "GM mode is ON".to_string()
    } else {
        "GM mode is OFF".to_string()
    }
}

pub(super) fn handle_gm_visible<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let desired = match parse_optional_bool_toggle(args) {
        Ok(v) => v,
        Err(msg) => return msg.to_string(),
    };
    let Some(now_visible) = host.core().with_owned_player_mut_like_cpp(|player| {
        if let Some(flag) = desired {
            player.gameplay_state_mut().gm_cheats.gm_visible = flag;
        }
        player.gameplay_state().gm_cheats.gm_visible
    }) else {
        return "Player state unavailable.".to_string();
    };
    if now_visible {
        "You are visible.".to_string()
    } else {
        "You are invisible.".to_string()
    }
}

pub(super) fn handle_gm_fly<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let desired = match parse_optional_bool_toggle(args) {
        Ok(Some(v)) => v,
        Ok(None) => return "Syntax: .gm fly <on|off>".to_string(),
        Err(msg) => return msg.to_string(),
    };
    let _ = host.core().with_owned_player_mut_like_cpp(|player| {
        player.gameplay_state_mut().gm_cheats.gm_fly = desired;
    });
    let mut hub = host.hub_mut();
    let (_presentation, mut control) = hub.aura_removal_mount_accesses_like_cpp();
    let _ = control.set_represented_can_fly_like_cpp(desired);
    if desired {
        "Fly Mode ON".to_string()
    } else {
        "Fly Mode OFF".to_string()
    }
}

pub(super) fn handle_server_info<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &H,
) -> String {
    use wow_world_core::world_ops_runtime::{
        SHUTDOWN_MASK_RESTART_LIKE_CPP, format_shutdown_time_like_cpp,
        global_world_ops_control_like_cpp,
    };

    let online_players = online_who_players_from_core_like_cpp(host.core()).len();
    let ops = global_world_ops_control_like_cpp();
    let peak_players = ops.record_online_player_count_like_cpp(online_players as u32);
    let snap = ops.status_snapshot_like_cpp();
    let now_secs = unix_now().max(0) as u64;
    let uptime_secs = now_secs
        .saturating_sub(snap.start_time_unix_secs)
        .min(u64::from(u32::MAX)) as u32;
    let uptime_str = format_shutdown_time_like_cpp(uptime_secs);
    let mut active_maps = 0_usize;
    if let Some(mgr) = host.core().canonical_map_manager.as_ref()
        && let Ok(guard) = mgr.lock()
    {
        guard.do_for_all_maps(|_| {
            active_maps += 1;
        });
    }
    let mut out = format!(
        "RustyCore WotLK 3.4.3.54261\nConnected players: {online_players} (Peak: {peak_players})\nActive maps: {active_maps}\nServer uptime: {uptime_str}"
    );
    if snap.shutdown_timer_secs > 0 {
        let kind = if (snap.shutdown_mask & SHUTDOWN_MASK_RESTART_LIKE_CPP) != 0 {
            "Restart"
        } else {
            "Shutdown"
        };
        let remaining = format_shutdown_time_like_cpp(snap.shutdown_timer_secs);
        if snap.shutdown_reason.is_empty() {
            out.push_str(&format!("\n{kind} in: {remaining}"));
        } else {
            out.push_str(&format!(
                "\n{kind} in: {remaining} ({})",
                snap.shutdown_reason
            ));
        }
    }
    out
}

pub(super) fn handle_gps<H: wow_world_core::session::SessionHubHostLikeCpp>(host: &H) -> String {
    let name = host
        .hub_ref()
        .player_name_like_cpp()
        .unwrap_or_else(|| "<unknown>".to_string());
    let Some((map_id, instance_id, zone_id, area_id, pos, phases)) =
        host.core().with_owned_player_like_cpp(|player| {
            let world = player.unit().world();
            let phases: Vec<u32> = world
                .phase_shift()
                .phases_like_cpp()
                .map(|p| p.id())
                .collect();
            (
                world.map_id(),
                world.instance_id(),
                world.zone_id(),
                world.area_id(),
                world.position(),
                phases,
            )
        })
    else {
        return "Player state unavailable.".to_string();
    };
    format!(
        "GPS ({name}): Map: {map_id} (Instance: {instance_id}) Zone: {zone_id} Area: {area_id}\nX: {:.2} Y: {:.2} Z: {:.2} Orientation: {:.2}\nPhases: {:?}",
        pos.x, pos.y, pos.z, pos.orientation, phases
    )
}

pub(super) async fn handle_tele<H: PlayerTeleportHostLikeCpp>(host: &mut H, args: &str) -> String {
    let tokens = tokenize_gm_args_like_cpp(args);
    let Some(location) = tokens.first().map(String::as_str) else {
        return "Syntax: .tele <location>".to_string();
    };
    let Some(store) = GameTeleStoreLikeCpp::global_live_store_like_cpp() else {
        return "Teleport location catalog (`world.game_tele`) is not loaded.".to_string();
    };
    let Some(tele) = store.get_game_tele_like_cpp(location).cloned() else {
        return format!("Teleport location '{location}' not found.");
    };
    if teleport_to_with_options_checked(host, tele.map_id, tele.position, TELE_TO_GM_MODE_LIKE_CPP)
        .await
    {
        format!(
            "Teleporting to {} (Map {}, X: {:.2}, Y: {:.2}, Z: {:.2}).",
            tele.name, tele.map_id, tele.position.x, tele.position.y, tele.position.z
        )
    } else {
        format!(
            "Failed to teleport to '{}' (map {} unavailable or invalid).",
            tele.name, tele.map_id
        )
    }
}

pub(super) async fn handle_go_xyz<H: PlayerTeleportHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let parts: Vec<&str> = args.split_whitespace().collect();
    if parts.len() < 3 {
        return "Syntax: .go xyz <x> <y> <z> [map_id] [orientation]".to_string();
    }
    let (Ok(x), Ok(y), Ok(z)) = (
        parts[0].parse::<f32>(),
        parts[1].parse::<f32>(),
        parts[2].parse::<f32>(),
    ) else {
        return "Invalid coordinates. Syntax: .go xyz <x> <y> <z> [map_id] [orientation]"
            .to_string();
    };
    let default_map = u32::from(host.core().player_map_id_like_cpp());
    let map_id = match parts.get(3) {
        Some(raw) => match raw.parse::<u32>() {
            Ok(id) => id,
            Err(_) => return format!("Invalid map_id '{raw}'."),
        },
        None => default_map,
    };
    let orientation = match parts.get(4) {
        Some(raw) => match raw.parse::<f32>() {
            Ok(o) if o.is_finite() => o,
            _ => return format!("Invalid orientation '{raw}'."),
        },
        None => host
            .core()
            .with_owned_player_like_cpp(|p| p.unit().world().position().orientation)
            .unwrap_or(0.0),
    };
    let pos = Position::new(x, y, z, orientation);
    if !pos.is_valid_map_coord_like_cpp() {
        return "Invalid map coordinates.".to_string();
    }
    if teleport_to_with_options_checked(host, map_id, pos, TELE_TO_GM_MODE_LIKE_CPP).await {
        format!("Teleporting to Map {map_id} ({x:.2}, {y:.2}, {z:.2}, O: {orientation:.2}).")
    } else {
        format!("Failed to teleport to Map {map_id} ({x:.2}, {y:.2}, {z:.2}).")
    }
}

pub(super) async fn handle_appear<H: PlayerTeleportHostLikeCpp>(
    host: &mut H,
    args: &str,
) -> String {
    let target_name = args.trim();
    if target_name.is_empty() {
        return "Syntax: .appear <player_name>".to_string();
    }
    let online = online_who_players_from_core_like_cpp(host.core());
    let Some(target) = online
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(target_name))
    else {
        return format!("Player '{target_name}' is not online.");
    };
    if teleport_to_with_options_checked(
        host,
        u32::from(target.map_id),
        target.position,
        TELE_TO_GM_MODE_LIKE_CPP,
    )
    .await
    {
        format!(
            "Appearing at {}'s location (Map {}).",
            target.name, target.map_id
        )
    } else {
        format!("Failed to teleport to {}'s location.", target.name)
    }
}

pub(super) fn handle_summon<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &H,
    args: &str,
) -> String {
    let target_name = args.trim();
    if target_name.is_empty() {
        return "Syntax: .summon <player_name>".to_string();
    }
    let Some((summoner_guid, map_id, instance_id, area_id, pos)) =
        host.core().with_owned_player_like_cpp(|player| {
            let world = player.unit().world();
            (
                player.guid(),
                world.map_id(),
                world.instance_id(),
                world.area_id(),
                world.position(),
            )
        })
    else {
        return "Player state unavailable.".to_string();
    };

    let online = online_who_players_from_core_like_cpp(host.core());
    let Some(target) = online
        .into_iter()
        .find(|p| p.name.eq_ignore_ascii_case(target_name))
    else {
        return format!("Player '{target_name}' is not online.");
    };
    if target.guid == summoner_guid {
        return "You cannot summon yourself.".to_string();
    }

    // Record pending summon on canonical target Player inside a leaf lock (dropped before sending).
    if let Some(mgr) = host.core().canonical_map_manager.as_ref()
        && let Ok(mut guard) = mgr.lock()
    {
        guard.do_for_all_maps_mut(|map| {
            if let Some(player) = map.map_mut().get_typed_player_mut(target.guid) {
                player.gameplay_state_mut().pending_summon = Some(PlayerPendingSummonLikeCpp {
                    summoner_guid,
                    map_id,
                    instance_id,
                    position: pos,
                    expire_unix_secs: unix_now() + 120,
                    spell_id: 0,
                });
            }
        });
    }

    let pkt = SummonRequest {
        summoner_guid,
        summoner_virtual_realm_address: host.core().virtual_realm_address(),
        area_id: area_id as i32,
        reason: 0,
        skip_starting_area: false,
    };
    let _ = send_online_packet_from_core_like_cpp(host.core(), target.guid, pkt.to_bytes());
    format!("Summon request sent to {}.", target.name)
}

pub(super) fn handle_npc_info<H: wow_world_core::session::SessionHubHostLikeCpp>(
    host: &H,
) -> String {
    let Some((target_guid, map_id, instance_id)) =
        host.core().with_owned_player_like_cpp(|player| {
            (
                player.unit().data().target,
                player.unit().world().map_id(),
                player.unit().world().instance_id(),
            )
        })
    else {
        return "Player state unavailable.".to_string();
    };
    if target_guid.is_empty() || !target_guid.is_any_type_creature() {
        return "You must select a creature.".to_string();
    }
    let Some(mgr) = host.core().canonical_map_manager.as_ref() else {
        return "Map manager unavailable.".to_string();
    };
    let Ok(guard) = mgr.lock() else {
        return "Map manager lock unavailable.".to_string();
    };
    let Some(map_ref) = guard.find_map(map_id, instance_id) else {
        return "Current map unavailable.".to_string();
    };
    let Some(creature) = map_ref.map().get_typed_creature(target_guid) else {
        return "Selected creature not found on current map.".to_string();
    };
    let unit = creature.unit();
    let pos = unit.world().position();
    format!(
        "NPC Info: Entry={} SpawnId={} GUID={}\nLevel={} Faction={} DisplayId={} HP={}/{}\nPos=({:.2}, {:.2}, {:.2}, O: {:.2}) Alive={}",
        creature.entry(),
        creature.spawn_id(),
        target_guid.counter(),
        unit.data().level,
        unit.data().faction_template,
        unit.data().display_id,
        unit.data().health,
        unit.data().max_health,
        pos.x,
        pos.y,
        pos.z,
        pos.orientation,
        unit.is_alive(),
    )
}

pub(super) async fn handle_save<H: PlayerSaveHostLikeCpp + Send>(
    host: &mut H,
    catalogs: GmCommandCatalogsLikeCpp<'_>,
) -> String {
    match wow_world_lifecycle::save_current_player_to_db_with_generator_like_cpp(
        host,
        catalogs.item_guid_generator,
    )
    .await
    {
        wow_world_lifecycle::PlayerSaveOutcomeLikeCpp::Applied => "Player saved.".to_string(),
        wow_world_lifecycle::PlayerSaveOutcomeLikeCpp::Deferred => {
            "Player save deferred until transfer completes.".to_string()
        }
        other => format!("Player save could not complete ({other:?})."),
    }
}

fn parse_game_event_id_like_cpp(args: &str) -> Option<u16> {
    let token = tokenize_gm_args_like_cpp(args).into_iter().next()?;
    if let Ok(id) = token.parse::<u16>() {
        return Some(id);
    }
    let after = token.split("Hgameevent:").nth(1)?;
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u16>().ok()
}

/// C++ `event_commandscript` (`cs_event.cpp`): `.event {activelist,info,start,stop}` (`367`–`370`).
pub(super) fn handle_event_admin(subcmd: &str, args: &str) -> String {
    use wow_world_core::game_event_runtime_bridge::{
        GameEventControlResultLikeCpp, global_game_event_control_port_like_cpp,
    };
    use wow_world_core::session::connection_identity::unix_now;

    let Some(port) = global_game_event_control_port_like_cpp() else {
        return "Game event manager is unavailable.".to_string();
    };
    let now = unix_now().max(0) as u64;
    match subcmd {
        "activelist" => {
            let active = port.active_events_like_cpp();
            if active.is_empty() {
                return "No active events found.".to_string();
            }
            let mut lines = vec![format!("Active game events ({}):", active.len())];
            for (event_id, desc) in active {
                lines.push(format!("  {event_id} - {desc} (Active)"));
            }
            lines.join("\n")
        }
        "info" => {
            let Some(event_id) = parse_game_event_id_like_cpp(args) else {
                return "Syntax: .event info <event_id>".to_string();
            };
            let Some(info) = port.event_info_like_cpp(event_id, now) else {
                return format!("Event {event_id} does not exist.");
            };
            let active_tag = if info.is_active { " (Active)" } else { "" };
            let next_str = match info.next_check_secs {
                Some(delay) => format!("in {delay}s"),
                None => "-".to_string(),
            };
            format!(
                "Event {}: {}{}\nStart: {} End: {} Occurrence: {}m Length: {}m Next: {} Holiday: {}",
                info.event_id,
                info.description,
                active_tag,
                info.start_unix,
                info.end_unix,
                info.occurence_minutes,
                info.length_minutes,
                next_str,
                info.holiday_id
            )
        }
        "start" => {
            let Some(event_id) = parse_game_event_id_like_cpp(args) else {
                return "Syntax: .event start <event_id>".to_string();
            };
            if event_id == 0 {
                return "Event 0 does not exist.".to_string();
            }
            match port.start_event_like_cpp(event_id, now) {
                GameEventControlResultLikeCpp::Started {
                    event_id,
                    description,
                } => format!("Event {event_id} ({description}) started."),
                GameEventControlResultLikeCpp::AlreadyActive { event_id } => {
                    format!("Event {event_id} is already active.")
                }
                GameEventControlResultLikeCpp::NotFound { event_id } => {
                    format!("Event {event_id} does not exist.")
                }
                GameEventControlResultLikeCpp::NotActive { event_id } => {
                    format!("Event {event_id} is not active.")
                }
                GameEventControlResultLikeCpp::Unavailable => {
                    "Game event manager is unavailable.".to_string()
                }
                GameEventControlResultLikeCpp::Stopped { event_id, .. } => {
                    format!("Event {event_id} stopped.")
                }
            }
        }
        "stop" => {
            let Some(event_id) = parse_game_event_id_like_cpp(args) else {
                return "Syntax: .event stop <event_id>".to_string();
            };
            if event_id == 0 {
                return "Event 0 does not exist.".to_string();
            }
            match port.stop_event_like_cpp(event_id, now) {
                GameEventControlResultLikeCpp::Stopped {
                    event_id,
                    description,
                } => format!("Event {event_id} ({description}) stopped."),
                GameEventControlResultLikeCpp::NotActive { event_id } => {
                    format!("Event {event_id} is not active.")
                }
                GameEventControlResultLikeCpp::NotFound { event_id } => {
                    format!("Event {event_id} does not exist.")
                }
                GameEventControlResultLikeCpp::AlreadyActive { event_id } => {
                    format!("Event {event_id} is already active.")
                }
                GameEventControlResultLikeCpp::Unavailable => {
                    "Game event manager is unavailable.".to_string()
                }
                GameEventControlResultLikeCpp::Started { event_id, .. } => {
                    format!("Event {event_id} started.")
                }
            }
        }
        _ => "Unknown event subcommand.".to_string(),
    }
}
