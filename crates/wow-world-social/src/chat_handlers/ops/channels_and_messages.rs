// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! AFK/DND, channel, emote, and regular chat message handler bodies.

use super::super::*;
use wow_packet::packets::channel_extra::{
    ChannelListPlayer, ChannelListResponse, ChannelNotifyJoined, ChannelNotifyLeft, UserlistAdd,
    UserlistRemove,
};
use wow_social::channel::{ChannelPlayerActionLikeCpp, chat_notify};

fn channel_notify_packet_like_cpp(
    notify_type: u8,
    channel: String,
    sender: String,
    sender_guid: ObjectGuid,
    sender_virtual_realm: u32,
    target_guid: ObjectGuid,
    chat_channel_id: i32,
    old_flags: u8,
    new_flags: u8,
) -> ChannelNotify {
    ChannelNotify {
        notify_type,
        channel,
        sender,
        sender_guid,
        sender_account_id: ObjectGuid::EMPTY,
        sender_virtual_realm,
        target_guid,
        target_virtual_realm: if target_guid.is_empty() {
            0
        } else {
            sender_virtual_realm
        },
        chat_channel_id,
        old_flags,
        new_flags,
    }
}

fn team_mask_for_chat_channel_like_cpp(hub: &wow_world_core::session::HubRef<'_>) -> u8 {
    match player_team_for_race_cpp(hub.player_race_like_cpp()) {
        wow_constants::Team::Horde => 2,
        _ => 1,
    }
}

impl<'a> ChatHandlerCxLikeCpp<'a> {
    pub async fn handle_chat_afk_with_policy_like_cpp(&mut self, mut pkt: wow_packet::WorldPacket) {
        let mut msg = match ChatMessageAfk::read(&mut pkt) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "Bad AFK chat packet: {e}"
                );
                return;
            }
        };

        if send_wait_before_speaking_notification_if_muted_like_cpp(&self.hub.shared()) {
            return;
        }
        self.social.update_speak_time_with_policy_like_cpp(
            &mut self.hub,
            ChatFloodThrottleIndexLikeCpp::Regular,
            self.policy.flood,
        );
        if msg.text.len() > 511 {
            return;
        }
        if !validate_message_like_cpp(&mut msg.text, self.policy.fake_message_preventing) {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                "AFK message rejected: invalid character/control sequence"
            );
            return;
        }
        if !self.validate_hyperlinks_and_maybe_kick_with_policy_like_cpp(&msg.text, "afk") {
            return;
        }
        if self.has_gm_silence_aura_like_cpp() {
            self.send_gm_silence_notification_like_cpp();
            return;
        }
        let _ = self.social.apply_chat_away_mode_like_cpp(
            &mut self.hub,
            PlayerAwayModeLikeCpp::Afk,
            msg.text,
        );
    }

    pub async fn handle_chat_channel_command(&mut self, mut pkt: wow_packet::WorldPacket) {
        let opcode = pkt.client_opcode();
        let request = match ChannelCommand::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "ChannelCommand parse failed: {error}"
                );
                return;
            }
        };
        let Some(reg) = self.hub.shared().core.directory.channel_registry.as_ref() else {
            return;
        };
        let (actor_guid, actor_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let team_mask = team_mask_for_chat_channel_like_cpp(&self.hub.shared());
        let virtual_realm = self.hub.shared().core.virtual_realm_address();
        let core = self.hub.shared().core;

        match opcode {
            Some(ClientOpcodes::ChatChannelList | ClientOpcodes::ChatChannelDisplayList) => {
                let display = opcode == Some(ClientOpcodes::ChatChannelDisplayList);
                if let Ok((channel, channel_flags, members)) =
                    reg.list_members_like_cpp(team_mask, &request.channel_name, actor_guid)
                {
                    let pkt = ChannelListResponse {
                        display,
                        channel,
                        channel_flags,
                        members: members
                            .into_iter()
                            .map(|m| ChannelListPlayer {
                                guid: m.guid,
                                virtual_realm_address: m.virtual_realm_address,
                                flags: m.flags,
                            })
                            .collect(),
                    };
                    self.publication_like_cpp().send_packet(&pkt);
                }
            }
            Some(ClientOpcodes::ChatChannelAnnouncements) => {
                match reg.toggle_announcements_like_cpp(
                    team_mask,
                    &request.channel_name,
                    actor_guid,
                ) {
                    Ok((channel, enabled, recipients)) => {
                        let notify = channel_notify_packet_like_cpp(
                            if enabled {
                                chat_notify::ANNOUNCEMENTS_ON
                            } else {
                                chat_notify::ANNOUNCEMENTS_OFF
                            },
                            channel,
                            actor_name,
                            actor_guid,
                            virtual_realm,
                            ObjectGuid::EMPTY,
                            0,
                            0,
                            0,
                        );
                        let bytes = notify.to_bytes();
                        for guid in recipients {
                            let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                                core,
                                guid,
                                bytes.clone(),
                            );
                        }
                    }
                    Err(code) => {
                        self.publication_like_cpp()
                            .send_packet(&channel_notify_packet_like_cpp(
                                code,
                                request.channel_name,
                                String::new(),
                                ObjectGuid::EMPTY,
                                0,
                                ObjectGuid::EMPTY,
                                0,
                                0,
                                0,
                            ));
                    }
                }
            }
            Some(ClientOpcodes::ChatChannelOwner) => {
                if let Ok((channel, owner)) =
                    reg.owner_info_like_cpp(team_mask, &request.channel_name, actor_guid)
                {
                    let (owner_guid, owner_name) =
                        owner.unwrap_or((ObjectGuid::EMPTY, String::new()));
                    self.publication_like_cpp()
                        .send_packet(&channel_notify_packet_like_cpp(
                            chat_notify::CHANNEL_OWNER,
                            channel,
                            owner_name,
                            owner_guid,
                            virtual_realm,
                            ObjectGuid::EMPTY,
                            0,
                            0,
                            0,
                        ));
                }
            }
            _ => {}
        }
    }

    pub async fn handle_chat_channel_message_with_policy_like_cpp(
        &mut self,
        mut pkt: wow_packet::WorldPacket,
    ) {
        let mut msg = match ChatMessageChannel::read(&mut pkt) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "Bad channel chat packet: {e}"
                );
                return;
            }
        };

        if msg.language == LANG_UNIVERSAL_LIKE_CPP {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                "Channel chat rejected: client attempted LANG_UNIVERSAL"
            );
            return;
        }
        if !is_known_language_like_cpp(msg.language) {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                language = msg.language,
                "Channel chat rejected: unknown language"
            );
            return;
        }
        if send_wait_before_speaking_notification_if_muted_like_cpp(&self.hub.shared()) {
            return;
        }
        self.social.update_speak_time_with_policy_like_cpp(
            &mut self.hub,
            ChatFloodThrottleIndexLikeCpp::Regular,
            self.policy.flood,
        );
        if msg.text.len() > 511 || msg.text.is_empty() {
            return;
        }
        if !validate_message_like_cpp(&mut msg.text, self.policy.fake_message_preventing) {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                "Channel chat rejected: invalid character/control sequence"
            );
            return;
        }
        if msg.text.is_empty() {
            return;
        }
        if !self.validate_hyperlinks_and_maybe_kick_with_policy_like_cpp(&msg.text, "channel_chat")
        {
            return;
        }
        if self.has_gm_silence_aura_like_cpp() {
            self.send_gm_silence_notification_like_cpp();
            return;
        }
        if !self.meets_chat_level_req_with_policy_like_cpp(ChatMsg::Channel) {
            if let Some(required_level) =
                Self::required_chat_level_with_policy_like_cpp(ChatMsg::Channel, self.policy)
            {
                self.send_chat_say_level_notification_like_cpp(required_level);
            }
            return;
        }

        let Some(reg) = self.hub.shared().core.directory.channel_registry.as_ref() else {
            return;
        };
        let (sender_guid, sender_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let team_mask = team_mask_for_chat_channel_like_cpp(&self.hub.shared());
        let virtual_realm = self.hub.shared().core.virtual_realm_address();
        let outcome = match reg.say_recipients_like_cpp(
            team_mask,
            &msg.target,
            (!msg.channel_guid.is_empty()).then_some(msg.channel_guid),
            sender_guid,
        ) {
            Ok(outcome) => outcome,
            Err(code) => {
                self.publication_like_cpp()
                    .send_packet(&channel_notify_packet_like_cpp(
                        code,
                        msg.target,
                        String::new(),
                        ObjectGuid::EMPTY,
                        0,
                        ObjectGuid::EMPTY,
                        0,
                        0,
                        0,
                    ));
                return;
            }
        };
        let Some(text) =
            self.module_chat_text_like_cpp(ChatMsg::Channel, msg.language as u32, msg.text, None)
        else {
            return;
        };
        let chat = ChatPkt {
            msg_type: ChatMsg::Channel,
            language: msg.language as u32,
            sender_guid,
            sender_name,
            target_guid: ObjectGuid::EMPTY,
            target_name: String::new(),
            prefix: String::new(),
            channel: outcome.channel_name,
            text,
            virtual_realm,
        };
        let bytes = chat.to_bytes();
        let core = self.hub.shared().core;
        let recipients = wow_world_core::account_mute_registry::filter_non_ignoring_recipients_across_maps_like_cpp(
            core,
            outcome.recipients,
            sender_guid,
            wow_world_core::account_mute_registry::account_guid_from_core_like_cpp(core),
        );
        for recipient_guid in recipients {
            let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                core,
                recipient_guid,
                bytes.clone(),
            );
        }
    }

    pub async fn handle_chat_channel_password(&mut self, mut pkt: wow_packet::WorldPacket) {
        let request = match ChannelPassword::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "ChannelPassword parse failed: {error}"
                );
                return;
            }
        };

        if request.password.len() > MAX_CHANNEL_PASS_STR_LIKE_CPP {
            return;
        }

        let Some(reg) = self.hub.shared().core.directory.channel_registry.as_ref() else {
            return;
        };
        let (actor_guid, actor_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let team_mask = team_mask_for_chat_channel_like_cpp(&self.hub.shared());
        let virtual_realm = self.hub.shared().core.virtual_realm_address();
        let core = self.hub.shared().core;
        match reg.set_password_like_cpp(
            team_mask,
            &request.channel_name,
            actor_guid,
            request.password,
        ) {
            Ok((channel, recipients)) => {
                let bytes = channel_notify_packet_like_cpp(
                    chat_notify::PASSWORD_CHANGED,
                    channel,
                    actor_name,
                    actor_guid,
                    virtual_realm,
                    ObjectGuid::EMPTY,
                    0,
                    0,
                    0,
                )
                .to_bytes();
                for guid in recipients {
                    let _ =
                        wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                            core,
                            guid,
                            bytes.clone(),
                        );
                }
            }
            Err(code) => {
                self.publication_like_cpp()
                    .send_packet(&channel_notify_packet_like_cpp(
                        code,
                        request.channel_name,
                        String::new(),
                        ObjectGuid::EMPTY,
                        0,
                        ObjectGuid::EMPTY,
                        0,
                        0,
                        0,
                    ));
            }
        }
    }

    pub async fn handle_chat_channel_player_command(&mut self, mut pkt: wow_packet::WorldPacket) {
        let opcode = pkt.client_opcode();
        let request = match ChannelPlayerCommand::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "ChannelPlayerCommand parse failed: {error}"
                );
                return;
            }
        };

        if request.name.len() >= MAX_CHANNEL_NAME_STR_LIKE_CPP {
            return;
        }

        if opcode == Some(ClientOpcodes::ChatChannelInvite) {
            self.handle_chat_channel_invite_like_cpp(request.channel_name, request.name);
            return;
        }
        let action = match opcode {
            Some(ClientOpcodes::ChatChannelModerator) => ChannelPlayerActionLikeCpp::SetModerator,
            Some(ClientOpcodes::ChatChannelUnmoderator) => {
                ChannelPlayerActionLikeCpp::UnsetModerator
            }
            Some(ClientOpcodes::ChatChannelSilenceAll) => ChannelPlayerActionLikeCpp::Mute,
            Some(ClientOpcodes::ChatChannelUnsilenceAll) => ChannelPlayerActionLikeCpp::Unmute,
            Some(ClientOpcodes::ChatChannelKick) => ChannelPlayerActionLikeCpp::Kick,
            Some(ClientOpcodes::ChatChannelBan) => ChannelPlayerActionLikeCpp::Ban,
            Some(ClientOpcodes::ChatChannelUnban) => ChannelPlayerActionLikeCpp::Unban,
            Some(ClientOpcodes::ChatChannelSetOwner) => ChannelPlayerActionLikeCpp::SetOwner,
            _ => return,
        };
        let Some(reg) = self.hub.shared().core.directory.channel_registry.as_ref() else {
            return;
        };
        let (actor_guid, actor_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let team_mask = team_mask_for_chat_channel_like_cpp(&self.hub.shared());
        let virtual_realm = self.hub.shared().core.virtual_realm_address();
        let core = self.hub.shared().core;
        match reg.apply_player_command_like_cpp(
            team_mask,
            &request.channel_name,
            actor_guid,
            &request.name,
            action,
        ) {
            Ok(outcome) => {
                let notify_bytes = channel_notify_packet_like_cpp(
                    outcome.notify_type,
                    outcome.channel_name.clone(),
                    actor_name,
                    actor_guid,
                    virtual_realm,
                    outcome.target_guid,
                    outcome.chat_channel_id,
                    outcome.old_flags,
                    outcome.new_flags,
                )
                .to_bytes();
                for guid in &outcome.recipients {
                    let _ =
                        wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                            core,
                            *guid,
                            notify_bytes.clone(),
                        );
                }
                if outcome.target_removed {
                    let left_bytes = ChannelNotifyLeft {
                        channel: outcome.channel_name,
                        chat_channel_id: outcome.chat_channel_id,
                        suspended: false,
                    }
                    .to_bytes();
                    let _ =
                        wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                            core,
                            outcome.target_guid,
                            left_bytes,
                        );
                }
            }
            Err(code) => {
                self.publication_like_cpp()
                    .send_packet(&channel_notify_packet_like_cpp(
                        code,
                        request.channel_name,
                        request.name,
                        ObjectGuid::EMPTY,
                        0,
                        ObjectGuid::EMPTY,
                        0,
                        0,
                        0,
                    ));
            }
        }
    }

    pub async fn handle_chat_dnd_with_policy_like_cpp(&mut self, mut pkt: wow_packet::WorldPacket) {
        let mut msg = match ChatMessageDnd::read(&mut pkt) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "Bad DND chat packet: {e}"
                );
                return;
            }
        };

        if send_wait_before_speaking_notification_if_muted_like_cpp(&self.hub.shared()) {
            return;
        }
        if msg.text.len() > 511 {
            return;
        }
        if !validate_message_like_cpp(&mut msg.text, self.policy.fake_message_preventing) {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                "DND message rejected: invalid character/control sequence"
            );
            return;
        }
        if !self.validate_hyperlinks_and_maybe_kick_with_policy_like_cpp(&msg.text, "dnd") {
            return;
        }
        if self.has_gm_silence_aura_like_cpp() {
            self.send_gm_silence_notification_like_cpp();
            return;
        }
        let _ = self.social.apply_chat_away_mode_like_cpp(
            &mut self.hub,
            PlayerAwayModeLikeCpp::Dnd,
            msg.text,
        );
    }

    pub async fn handle_chat_emote_with_policy_like_cpp(
        &mut self,
        mut pkt: wow_packet::WorldPacket,
    ) {
        let mut msg = match ChatMessageEmote::read(&mut pkt) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "Bad emote packet: {e}"
                );
                return;
            }
        };

        if send_wait_before_speaking_notification_if_muted_like_cpp(&self.hub.shared()) {
            return;
        }
        if msg.text.len() > 511 {
            return;
        }
        if msg.text.is_empty() {
            return;
        }
        if !validate_message_like_cpp(&mut msg.text, self.policy.fake_message_preventing) {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                "Text emote rejected: invalid character/control sequence"
            );
            return;
        }
        if msg.text.is_empty() {
            return;
        }
        if !self.validate_hyperlinks_and_maybe_kick_with_policy_like_cpp(&msg.text, "text_emote") {
            return;
        }
        if self.has_gm_silence_aura_like_cpp() {
            self.send_gm_silence_notification_like_cpp();
            return;
        }
        if self.hub.shared().resolved_player_is_alive_like_cpp() != Some(true) {
            return;
        }
        if self.hub.shared().player_level_like_cpp() < self.policy.level_requirements.emote {
            self.send_chat_say_level_notification_like_cpp(self.policy.level_requirements.emote);
            return;
        }

        debug!(
            account = self.hub.shared().core.account_id,
            text = %msg.text,
            "Text emote"
        );

        let (sender_guid, sender_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let virtual_realm = self.hub.shared().core.virtual_realm_address();

        // AzerothCore `Player::TextEmote` (`Player.cpp:9617`); TrinityCore
        // `Player.cpp:21086`.
        let Some(text) = self.module_chat_text_like_cpp(ChatMsg::Emote, 0, msg.text, None) else {
            return;
        };
        let chat = ChatPkt {
            msg_type: ChatMsg::Emote,
            language: 0,
            sender_guid,
            sender_name,
            target_guid: wow_core::ObjectGuid::EMPTY,
            target_name: String::new(),
            prefix: String::new(),
            channel: String::new(),
            text,
            virtual_realm,
        };
        self.publication_like_cpp().send_packet(&chat);
        self.broadcast_chat_packet(&chat, self.policy.listen_ranges.text_emote);
    }

    pub async fn handle_chat_join_channel(&mut self, mut pkt: wow_packet::WorldPacket) {
        let request = match JoinChannel::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "JoinChannel parse failed: {error}"
                );
                return;
            }
        };

        match join_channel_custom_precheck_like_cpp(&request) {
            JoinChannelPrecheckLikeCpp::Continue => {}
            JoinChannelPrecheckLikeCpp::InvalidName => {
                self.publication_like_cpp()
                    .send_packet(&ChannelNotify::invalid_name(request.channel_name));
                return;
            }
            JoinChannelPrecheckLikeCpp::PasswordTooLong => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    password_len = request.password.len(),
                    max_password_len = MAX_CHANNEL_PASS_STR_LIKE_CPP,
                    "JoinChannel password too long"
                );
                return;
            }
        }

        let Some(reg) = self.hub.shared().core.directory.channel_registry.as_ref() else {
            return;
        };
        let (player_guid, player_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let team_mask = team_mask_for_chat_channel_like_cpp(&self.hub.shared());
        let virtual_realm = self.hub.shared().core.virtual_realm_address();
        let realm_id = player_guid.realm_id();
        let core = self.hub.shared().core;
        match reg.join_channel_like_cpp(
            realm_id,
            team_mask,
            request.chat_channel_id,
            0,
            &request.channel_name,
            &request.password,
            player_guid,
            player_name.clone(),
            virtual_realm,
        ) {
            Ok(joined) => {
                self.publication_like_cpp()
                    .send_packet(&ChannelNotifyJoined {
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
                let notify_bytes = joined.announce.then(|| {
                    channel_notify_packet_like_cpp(
                        chat_notify::JOINED,
                        joined.channel_name,
                        player_name,
                        player_guid,
                        virtual_realm,
                        ObjectGuid::EMPTY,
                        joined.chat_channel_id,
                        0,
                        0,
                    )
                    .to_bytes()
                });
                for member_guid in joined.existing_members {
                    let _ =
                        wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                            core,
                            member_guid,
                            add_bytes.clone(),
                        );
                    if let Some(ref bytes) = notify_bytes {
                        let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                            core,
                            member_guid,
                            bytes.clone(),
                        );
                    }
                }
            }
            Err(code) => {
                self.publication_like_cpp()
                    .send_packet(&channel_notify_packet_like_cpp(
                        code,
                        request.channel_name,
                        String::new(),
                        ObjectGuid::EMPTY,
                        0,
                        ObjectGuid::EMPTY,
                        request.chat_channel_id,
                        0,
                        0,
                    ));
            }
        }
    }

    pub async fn handle_chat_leave_channel(&mut self, mut pkt: wow_packet::WorldPacket) {
        let request = match LeaveChannel::read(&mut pkt) {
            Ok(request) => request,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "LeaveChannel parse failed: {error}"
                );
                return;
            }
        };

        if request.channel_name.is_empty() && request.zone_channel_id == 0 {
            return;
        }

        let Some(reg) = self.hub.shared().core.directory.channel_registry.as_ref() else {
            return;
        };
        let (player_guid, player_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let team_mask = team_mask_for_chat_channel_like_cpp(&self.hub.shared());
        let virtual_realm = self.hub.shared().core.virtual_realm_address();
        let core = self.hub.shared().core;
        if let Ok(left) = reg.leave_channel_like_cpp(team_mask, &request.channel_name, player_guid)
        {
            self.publication_like_cpp().send_packet(&ChannelNotifyLeft {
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
            let notify_bytes = left.announce.then(|| {
                channel_notify_packet_like_cpp(
                    chat_notify::LEFT,
                    left.channel_name,
                    player_name,
                    player_guid,
                    virtual_realm,
                    ObjectGuid::EMPTY,
                    left.chat_channel_id,
                    0,
                    0,
                )
                .to_bytes()
            });
            for member_guid in left.remaining_members {
                let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                    core,
                    member_guid,
                    remove_bytes.clone(),
                );
                if let Some(ref bytes) = notify_bytes {
                    let _ =
                        wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                            core,
                            member_guid,
                            bytes.clone(),
                        );
                }
            }
        }
    }

    pub async fn handle_chat_message_with_policy_like_cpp(
        &mut self,
        mut pkt: wow_packet::WorldPacket,
        msg_type: ChatMsg,
    ) {
        let mut msg = match ChatMessage::read(&mut pkt) {
            Ok(m) => m,
            Err(e) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "Bad chat packet: {e}"
                );
                return;
            }
        };

        if msg.language == LANG_UNIVERSAL_LIKE_CPP {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                ty = ?msg_type,
                "Chat message rejected: client attempted LANG_UNIVERSAL"
            );
            return;
        }
        if !is_known_language_like_cpp(msg.language) {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                ty = ?msg_type,
                language = msg.language,
                "Chat message rejected: unknown language"
            );
            return;
        }
        if send_wait_before_speaking_notification_if_muted_like_cpp(&self.hub.shared()) {
            return;
        }
        if !matches!(msg_type, ChatMsg::Afk | ChatMsg::Dnd) {
            self.social.update_speak_time_with_policy_like_cpp(
                &mut self.hub,
                ChatFloodThrottleIndexLikeCpp::Regular,
                self.policy.flood,
            );
        }
        if msg.text.len() > 511 {
            return;
        }
        if msg.text.is_empty() {
            return;
        }
        if !validate_message_like_cpp(&mut msg.text, self.policy.fake_message_preventing) {
            tracing::warn!(
                account = self.hub.shared().core.account_id,
                ty = ?msg_type,
                "Chat message rejected: invalid character/control sequence"
            );
            return;
        }
        if msg.text.is_empty() {
            return;
        }

        debug!(
            account = self.hub.shared().core.account_id,
            ty = ?msg_type,
            text = %msg.text,
            "Chat message"
        );

        if !self.validate_hyperlinks_and_maybe_kick_with_policy_like_cpp(&msg.text, "chat") {
            return;
        }
        if self.has_gm_silence_aura_like_cpp() {
            self.send_gm_silence_notification_like_cpp();
            return;
        }
        if matches!(msg_type, ChatMsg::Say | ChatMsg::Yell)
            && self.hub.shared().resolved_player_is_alive_like_cpp() != Some(true)
        {
            return;
        }
        if !self.meets_chat_level_req_with_policy_like_cpp(msg_type) {
            if let Some(required_level) =
                Self::required_chat_level_with_policy_like_cpp(msg_type, self.policy)
            {
                self.send_chat_say_level_notification_like_cpp(required_level);
            }
            return;
        }

        let (sender_guid, sender_name) = player_name_and_guid_like_cpp(&self.hub.shared());
        let virtual_realm = self.hub.shared().core.virtual_realm_address();

        if matches!(
            msg_type,
            ChatMsg::Party | ChatMsg::Raid | ChatMsg::RaidWarning | ChatMsg::InstanceChat
        ) {
            self.broadcast_group_chat_like_cpp(
                msg_type,
                msg.language as u32,
                sender_guid,
                sender_name,
                msg.text,
                virtual_realm,
                self.policy.party_raid_warnings,
            );
            return;
        }

        if matches!(msg_type, ChatMsg::Guild | ChatMsg::Officer) {
            let Some(guild_reg) = self.hub.shared().core.directory.guild_registry.as_ref() else {
                return;
            };
            let officer = msg_type == ChatMsg::Officer;
            let Some(recipients) = guild_reg.guild_chat_recipients_like_cpp(&sender_guid, officer)
            else {
                return;
            };
            let Some(text) =
                self.module_chat_text_like_cpp(msg_type, msg.language as u32, msg.text, None)
            else {
                return;
            };
            let chat = ChatPkt {
                msg_type,
                language: msg.language as u32,
                sender_guid,
                sender_name,
                target_guid: wow_core::ObjectGuid::EMPTY,
                target_name: String::new(),
                prefix: String::new(),
                channel: String::new(),
                text,
                virtual_realm,
            };
            let bytes = chat.to_bytes();
            let core = self.hub.shared().core;
            let recipients = wow_world_core::account_mute_registry::filter_non_ignoring_recipients_across_maps_like_cpp(
                core,
                recipients,
                sender_guid,
                wow_world_core::account_mute_registry::account_guid_from_core_like_cpp(core),
            );
            for member_guid in recipients {
                let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                    core,
                    member_guid,
                    bytes.clone(),
                );
            }
            return;
        }

        // AzerothCore `Player::Say`/`Yell` ask `OnPlayerCanUseChat` here
        // (`Player.cpp:9561/9589`); TrinityCore `OnPlayerChat` (`Player.cpp:21047/21073`).
        let Some(text) =
            self.module_chat_text_like_cpp(msg_type, msg.language as u32, msg.text, None)
        else {
            return;
        };
        let chat = ChatPkt {
            msg_type,
            language: msg.language as u32,
            sender_guid,
            sender_name,
            target_guid: wow_core::ObjectGuid::EMPTY,
            target_name: String::new(),
            prefix: String::new(),
            channel: String::new(),
            text,
            virtual_realm,
        };

        // Echo back to the sender (they need to see their own message).
        self.publication_like_cpp().send_packet(&chat);

        // Broadcast to nearby players on the same map.
        let listen_ranges = self.policy.listen_ranges;
        let range = if msg_type == ChatMsg::Yell {
            listen_ranges.yell
        } else {
            listen_ranges.say
        };
        self.broadcast_chat_packet(&chat, range);
    }
}
