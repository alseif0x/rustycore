// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.39 automatic zone channel synchronization (`Player::UpdateZone` ->
//! `ChannelMgr::GetJoinChannel` / `LeaveChannel` for General, LocalDefense, and
//! Trade - City, L27 / #48).

use wow_packet::ServerPacket;
use wow_packet::packets::channel_extra::{
    ChannelNotifyJoined, ChannelNotifyLeft, UserlistAdd, UserlistRemove,
};
use wow_social::channel::ZoneChannelSyncOutcomeLikeCpp;
use wow_world_core::session::HubRef;
use wow_world_core::session::directory::send_online_packet_from_core_like_cpp;
use wow_world_core::session::state::hub_support::player_team_for_race_cpp;

use crate::player_name_and_guid_like_cpp;

/// Synchronize a player session's built-in zone channels across a zone transition
/// (`Player::UpdateZone` in C++ `Player.cpp`), publishing `ChannelNotifyLeft` /
/// `ChannelNotifyJoined` to the moving player and `UserlistRemove` / `UserlistAdd`
/// to peers already in those channels.
pub fn sync_session_zone_channels_like_cpp(
    hub: &HubRef<'_>,
    old_zone_name: Option<&str>,
    old_is_city: bool,
    new_zone_id: u16,
    new_zone_name: &str,
    new_is_city: bool,
) -> ZoneChannelSyncOutcomeLikeCpp {
    let Some(reg) = hub.core.directory.channel_registry.as_ref() else {
        return ZoneChannelSyncOutcomeLikeCpp::default();
    };
    let (player_guid, player_name) = player_name_and_guid_like_cpp(hub);
    if player_guid.is_empty() {
        return ZoneChannelSyncOutcomeLikeCpp::default();
    }
    let team_mask = match player_team_for_race_cpp(hub.player_race_like_cpp()) {
        wow_constants::Team::Horde => 2,
        _ => 1,
    };
    let virtual_realm = hub.core.virtual_realm_address();
    let realm_id = player_guid.realm_id();

    let outcome = reg.sync_player_zone_channels_like_cpp(
        realm_id,
        team_mask,
        old_zone_name,
        old_is_city,
        new_zone_id,
        new_zone_name,
        new_is_city,
        player_guid,
        player_name,
        virtual_realm,
    );

    let pub_access = hub.core.packet_publication_access_like_cpp();

    for left in &outcome.left {
        pub_access.send_packet(&ChannelNotifyLeft {
            channel: left.channel_name.clone(),
            chat_channel_id: left.chat_channel_id,
            suspended: false,
        });
        let remove_bytes = UserlistRemove {
            removed_user_guid: player_guid,
            channel_flags: left.channel_flags,
            channel_id: left.chat_channel_id.max(0) as u32,
            channel_name: left.channel_name.clone(),
        }
        .to_bytes();
        for member_guid in &left.remaining_members {
            let _ =
                send_online_packet_from_core_like_cpp(hub.core, *member_guid, remove_bytes.clone());
        }
    }

    for joined in &outcome.joined {
        pub_access.send_packet(&ChannelNotifyJoined {
            channel: joined.channel_name.clone(),
            channel_welcome_msg: String::new(),
            channel_flags: joined.channel_flags,
            chat_channel_id: joined.chat_channel_id,
            instance_id: 0,
            channel_guid: joined.channel_guid,
        });
        let add_bytes = UserlistAdd {
            added_user_guid: player_guid,
            user_flags: joined.member_flags,
            channel_flags: joined.channel_flags,
            channel_id: joined.chat_channel_id.max(0) as u32,
            channel_name: joined.channel_name.clone(),
        }
        .to_bytes();
        for member_guid in &joined.existing_members {
            let _ =
                send_online_packet_from_core_like_cpp(hub.core, *member_guid, add_bytes.clone());
        }
    }

    outcome
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use wow_constants::ServerOpcodes;
    use wow_core::ObjectGuid;
    use wow_social::channel::ChannelRegistry;

    use super::*;
    use crate::test_host_support::SocialTestHost;

    fn opcode_of(bytes: &[u8]) -> u16 {
        u16::from_le_bytes([bytes[0], bytes[1]])
    }

    #[test]
    fn session_zone_channel_sync_publishes_joined_and_left_packets_like_cpp() {
        let (mut host, send_rx) = SocialTestHost::new();
        let guid = ObjectGuid::create_player(1, 501);
        host.core.player_guid = Some(guid);
        host.fixtures.identity.player_name = Some("Alice".into());
        host.core.directory.channel_registry = Some(Arc::new(ChannelRegistry::new()));

        let enter_city = sync_session_zone_channels_like_cpp(
            &host.hub_ref(),
            None,
            false,
            1519,
            "Stormwind City",
            true,
        );
        assert_eq!(enter_city.joined.len(), 3);
        let pkts: Vec<Vec<u8>> = send_rx.try_iter().collect();
        assert_eq!(pkts.len(), 3);
        assert!(
            pkts.iter()
                .all(|b| opcode_of(b) == ServerOpcodes::ChannelNotifyJoined as u16)
        );

        let leave_city = sync_session_zone_channels_like_cpp(
            &host.hub_ref(),
            Some("Stormwind City"),
            true,
            12,
            "Elwynn Forest",
            false,
        );
        assert_eq!(leave_city.left.len(), 3);
        assert_eq!(leave_city.joined.len(), 2);
        let pkts2: Vec<Vec<u8>> = send_rx.try_iter().collect();
        assert_eq!(pkts2.len(), 5);
        assert_eq!(
            opcode_of(&pkts2[0]),
            ServerOpcodes::ChannelNotifyLeft as u16
        );
        assert_eq!(
            opcode_of(&pkts2[2]),
            ServerOpcodes::ChannelNotifyLeft as u16
        );
        assert_eq!(
            opcode_of(&pkts2[3]),
            ServerOpcodes::ChannelNotifyJoined as u16
        );
    }
}
