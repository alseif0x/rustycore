// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild, Officer, and Channel addon message routing (`ChatHandler.cpp:507-563`,
//! `Guild::BroadcastAddonToGuild` `Guild.cpp:2665-2679`, `Channel::AddonSay`
//! `Channel.cpp:731-777`, Wave P2.227 / `#48`).

use super::super::*;
use wow_world_core::account_mute_registry::{
    account_guid_from_core_like_cpp, filter_non_ignoring_recipients_across_maps_like_cpp,
};

fn addon_language_like_cpp(is_logged: bool) -> u32 {
    if is_logged {
        LANG_ADDON_LOGGED_LIKE_CPP
    } else {
        LANG_ADDON_LIKE_CPP
    }
}

impl<'a> ChatHandlerCxLikeCpp<'a> {
    /// C++ `ChatHandler.cpp:531-554`: group addon message routing (`Party`, `Raid`, `InstanceChat`).
    pub(super) fn broadcast_group_addon_chat_like_cpp(
        &self,
        msg_type: ChatMsg,
        packet: ChatAddonMessage,
    ) {
        let (sender_guid, sender_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let Some(group) = self.current_chat_group_like_cpp(sender_guid) else {
            return;
        };
        let subgroup_filter = (msg_type == ChatMsg::Party)
            .then(|| group.member_group_like_cpp(sender_guid));
        let chat = ChatPkt {
            msg_type,
            language: addon_language_like_cpp(packet.is_logged),
            sender_guid,
            sender_name,
            target_guid: ObjectGuid::EMPTY,
            target_name: String::new(),
            prefix: packet.prefix.clone(),
            channel: String::new(),
            text: packet.text,
            virtual_realm: self.hub.shared().core.virtual_realm_address(),
        };
        let recipients: Vec<ObjectGuid> = group
            .members
            .iter()
            .copied()
            .filter(|guid| {
                subgroup_filter
                    .is_none_or(|subgroup| group.member_group_like_cpp(*guid) == subgroup)
            })
            .collect();
        self.broadcast_group_addon_packet_like_cpp(
            &recipients,
            sender_guid,
            false,
            &packet.prefix,
            chat.to_bytes(),
        );
    }

    /// Dispatch `ChatMsg::{Guild, Officer, Channel}` addon messages (`ChatHandler.cpp:507-563`).
    pub(super) fn broadcast_guild_or_channel_addon_chat_like_cpp(
        &self,
        msg_type: ChatMsg,
        packet: ChatAddonMessage,
        target: &str,
        channel_guid: ObjectGuid,
    ) {
        match msg_type {
            ChatMsg::Guild | ChatMsg::Officer => {
                self.broadcast_guild_addon_chat_like_cpp(msg_type == ChatMsg::Officer, packet);
            }
            ChatMsg::Channel => {
                self.broadcast_channel_addon_chat_like_cpp(packet, target, channel_guid);
            }
            _ => {}
        }
    }

    /// C++ `Guild::BroadcastAddonToGuild` (`Guild.cpp:2665-2679`):
    /// validates `GCHAT_SPEAK`/`OFFCHAT_SPEAK` on sender, filters recipients by
    /// `GCHAT_LISTEN`/`OFFCHAT_LISTEN`, excludes members ignoring the sender, and
    /// delivers to online members (including the sender) whose `IsAddonRegistered(prefix)` passes.
    fn broadcast_guild_addon_chat_like_cpp(&self, officer_only: bool, packet: ChatAddonMessage) {
        let Some(guild_reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
            return;
        };
        let (sender_guid, sender_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let Some(recipients) = guild_reg.guild_chat_recipients_like_cpp(&sender_guid, officer_only)
        else {
            return;
        };
        let core = self.hub.shared().core;
        let recipients = filter_non_ignoring_recipients_across_maps_like_cpp(
            core,
            recipients,
            sender_guid,
            account_guid_from_core_like_cpp(core),
        );
        let chat = ChatPkt {
            msg_type: if officer_only {
                ChatMsg::Officer
            } else {
                ChatMsg::Guild
            },
            language: addon_language_like_cpp(packet.is_logged),
            sender_guid,
            sender_name,
            target_guid: ObjectGuid::EMPTY,
            target_name: String::new(),
            prefix: packet.prefix.clone(),
            channel: String::new(),
            text: packet.text,
            virtual_realm: core.virtual_realm_address(),
        };
        self.broadcast_group_addon_packet_like_cpp(
            &recipients,
            sender_guid,
            true,
            &packet.prefix,
            chat.to_bytes(),
        );
    }

    /// C++ `ChatHandler.cpp:555-563` + `Channel::AddonSay` (`Channel.cpp:731-777`):
    /// resolves the joined channel by `ChannelGUID` (when non-empty) or case-insensitive
    /// `namePart` prefix, enforces mute with `ChannelNotify(MUTED)`, filters ignoring
    /// recipients (unless sender is moderator), includes `ChannelGUID` on `SMSG_CHAT`,
    /// and delivers to all members (including sender) whose `IsAddonRegistered(prefix)` passes.
    fn broadcast_channel_addon_chat_like_cpp(
        &self,
        packet: ChatAddonMessage,
        target: &str,
        channel_guid: ObjectGuid,
    ) {
        if packet.text.is_empty() {
            return;
        }
        let Some(channel_reg) = self.hub.shared().core.directory.channel_registry.as_ref() else {
            return;
        };
        let (sender_guid, sender_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let Some(outcome) =
            channel_reg.addon_say_for_player_like_cpp(sender_guid, channel_guid, target)
        else {
            return;
        };
        let resolved = match outcome {
            Ok(resolved) => resolved,
            Err((channel_name, chat_channel_id, notify_type)) => {
                self.publication_like_cpp().send_packet(&ChannelNotify {
                    notify_type,
                    channel: channel_name,
                    sender: String::new(),
                    sender_guid: ObjectGuid::EMPTY,
                    sender_account_id: ObjectGuid::EMPTY,
                    sender_virtual_realm: 0,
                    target_guid: ObjectGuid::EMPTY,
                    target_virtual_realm: 0,
                    chat_channel_id,
                    old_flags: 0,
                    new_flags: 0,
                });
                return;
            }
        };

        let core = self.hub.shared().core;
        // C++ `Channel.cpp:775-776`: channel moderators bypass recipient ignore lists.
        let recipients = if resolved.sender_is_moderator {
            resolved.recipients
        } else {
            filter_non_ignoring_recipients_across_maps_like_cpp(
                core,
                resolved.recipients,
                sender_guid,
                account_guid_from_core_like_cpp(core),
            )
        };
        let chat = ChatPkt {
            msg_type: ChatMsg::Channel,
            language: addon_language_like_cpp(packet.is_logged),
            sender_guid,
            sender_name: sender_name.clone(),
            target_guid: sender_guid,
            target_name: sender_name,
            prefix: packet.prefix.clone(),
            channel: resolved.channel_name,
            text: packet.text,
            virtual_realm: core.virtual_realm_address(),
        };
        let bytes = chat.to_bytes_with_channel_guid_like_cpp(resolved.channel_guid);
        self.broadcast_group_addon_packet_like_cpp(
            &recipients,
            sender_guid,
            true,
            &packet.prefix,
            bytes,
        );
    }
}
