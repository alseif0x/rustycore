// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! AFK/DND, channel, emote, and regular chat message handler bodies.

use super::super::*;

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
        if let Err(error) = ChannelCommand::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "ChannelCommand parse failed: {error}"
            );
        }

        // Channel lookup and command execution require ChannelMgr and are not represented
        // yet. Missing channel is silent like C++.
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

        debug!(
            account = self.hub.shared().core.account_id,
            target = %msg.target,
            channel_guid = ?msg.channel_guid,
            secure = ?msg.is_secure,
            "Channel chat ignored until ChannelMgr::Say is ported"
        );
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

        // ChannelMgr lookup and Password() mutation are not represented yet. Missing
        // channel is silent like C++.
    }

    pub async fn handle_chat_channel_player_command(&mut self, mut pkt: wow_packet::WorldPacket) {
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

        // normalizePlayerName, ChannelMgr lookup, and the concrete channel action are not
        // represented yet. Missing/invalid channel remains silent like C++.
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

        // ChannelMgr, system-zone channel validation, custom channel creation,
        // password handling, hyperlink kick checks, and system channel validation
        // are not represented yet.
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

        // ChannelMgr/system-channel zone validation and LeaveChannel fanout are not
        // represented yet. With no resolved channel this is silent like C++.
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
