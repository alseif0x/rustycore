// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.31 canonical WotLK 3.4.3 `ChannelMgr` and `Channel` runtime
//! (`ChannelMgr.h/.cpp`, `Channel.h/.cpp`, L27 / #48).
//!
//! All `DashMap` locks are strictly leaf-scoped and never held across `.await`
//! or packet delivery.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use dashmap::DashMap;
use wow_core::ObjectGuid;

pub use crate::channel_persistence::{
    CPP_TEAM_ALLIANCE_LIKE_CPP, CPP_TEAM_HORDE_LIKE_CPP, ChannelDbCommitTokenLikeCpp,
    ChannelDbUpdatePlanLikeCpp, ChannelHydrationOutcomeLikeCpp, HydratedCustomChannelInputLikeCpp,
    PlannedChannelUpsertLikeCpp, PlannedChannelUsageLikeCpp, cpp_team_to_team_mask_like_cpp,
    decode_channel_banned_list_like_cpp, encode_channel_banned_list_like_cpp,
    team_mask_to_cpp_team_like_cpp,
};

/// C++ WotLK 3.4.3 `ChatChannels.dbc` built-in channel IDs.
pub mod builtin_channel_ids {
    pub const GENERAL: i32 = 1;
    pub const TRADE: i32 = 2;
    pub const LOCAL_DEFENSE: i32 = 22;
    pub const GUILD_RECRUITMENT: i32 = 25;
    pub const LOOKING_FOR_GROUP: i32 = 26;
}

/// C++ `ChannelFlags` (`Channel.h:83-99`).
pub mod channel_flags {
    pub const NONE: u32 = 0x00;
    pub const CUSTOM: u32 = 0x01;
    pub const TRADE: u32 = 0x04;
    pub const NOT_LFG: u32 = 0x08;
    pub const GENERAL: u32 = 0x10;
    pub const CITY: u32 = 0x20;
    pub const LFG: u32 = 0x40;
    pub const VOICE: u32 = 0x80;

    pub const BUILTIN_GENERAL: u32 = GENERAL | NOT_LFG; // 0x18
    pub const BUILTIN_TRADE: u32 = CITY | GENERAL | NOT_LFG | TRADE; // 0x3C
    pub const BUILTIN_LOCAL_DEFENSE: u32 = GENERAL | NOT_LFG; // 0x18
    pub const BUILTIN_GUILD_RECRUITMENT: u32 = CITY | GENERAL | NOT_LFG; // 0x38
    pub const BUILTIN_LFG: u32 = LFG | GENERAL; // 0x50
}

/// C++ `ChannelMemberFlags` (`Channel.h:101-112`).
pub mod channel_member_flags {
    pub const NONE: u8 = 0x00;
    pub const OWNER: u8 = 0x01;
    pub const MODERATOR: u8 = 0x02;
    pub const VOICED: u8 = 0x04;
    pub const MUTED: u8 = 0x08;
    pub const CUSTOM: u8 = 0x10;
    pub const MIC_MUTED: u8 = 0x20;
}

/// C++ `ChatNotify` (`Channel.h:39-81`).
pub mod chat_notify {
    pub const JOINED: u8 = 0x00;
    pub const LEFT: u8 = 0x01;
    pub const YOU_JOINED: u8 = 0x02;
    pub const YOU_LEFT: u8 = 0x03;
    pub const WRONG_PASSWORD: u8 = 0x04;
    pub const NOT_MEMBER: u8 = 0x05;
    pub const NOT_MODERATOR: u8 = 0x06;
    pub const PASSWORD_CHANGED: u8 = 0x07;
    pub const OWNER_CHANGED: u8 = 0x08;
    pub const PLAYER_NOT_FOUND: u8 = 0x09;
    pub const NOT_OWNER: u8 = 0x0A;
    pub const CHANNEL_OWNER: u8 = 0x0B;
    pub const MODE_CHANGE: u8 = 0x0C;
    pub const ANNOUNCEMENTS_ON: u8 = 0x0D;
    pub const ANNOUNCEMENTS_OFF: u8 = 0x0E;
    pub const MUTED: u8 = 0x11;
    pub const PLAYER_KICKED: u8 = 0x12;
    pub const BANNED: u8 = 0x13;
    pub const PLAYER_BANNED: u8 = 0x14;
    pub const PLAYER_UNBANNED: u8 = 0x15;
    pub const PLAYER_NOT_BANNED: u8 = 0x16;
    pub const PLAYER_ALREADY_MEMBER: u8 = 0x17;
    pub const INVITE: u8 = 0x18;
    pub const INVITE_WRONG_FACTION: u8 = 0x19;
    pub const INVALID_NAME: u8 = 0x1B;
    pub const PLAYER_INVITED: u8 = 0x1D;
}

/// One member inside a chat channel (`Channel::PlayerInfo`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelMemberLikeCpp {
    pub guid: ObjectGuid,
    pub name: String,
    pub virtual_realm_address: u32,
    pub flags: u8,
}

impl ChannelMemberLikeCpp {
    #[must_use]
    pub const fn is_owner(&self) -> bool {
        (self.flags & channel_member_flags::OWNER) != 0
    }

    #[must_use]
    pub const fn is_moderator(&self) -> bool {
        (self.flags & (channel_member_flags::OWNER | channel_member_flags::MODERATOR)) != 0
    }

    #[must_use]
    pub const fn is_muted(&self) -> bool {
        (self.flags & channel_member_flags::MUTED) != 0
    }
}

/// Key identifying a channel within a faction team (`team_mask`: `1 = Alliance`, `2 = Horde`, `0 = Shared`).
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct ChannelKey {
    pub(crate) team_mask: u8,
    pub(crate) normalized_name: String,
}

/// Canonical state of one chat channel (`Channel`).
#[derive(Clone, Debug)]
pub struct ChannelStateLikeCpp {
    pub guid: ObjectGuid,
    pub name: String,
    pub chat_channel_id: i32,
    pub flags: u32,
    pub team_mask: u8,
    pub password: String,
    pub announce: bool,
    /// Whether automatic ownership assignment/transfer is enabled (`Channel::_ownershipEnabled`).
    pub ownership: bool,
    /// Pending DB flush flag (`Channel::_isDirty`, custom channels only).
    pub dirty: bool,
    /// Monotonic mutation generation so concurrent mutations during async DB flush stay dirty.
    pub dirty_generation: u64,
    /// Next Unix timestamp when `CHAR_UPD_CHANNEL_USAGE` is due (`Channel::_nextActivityUpdateTime`).
    pub next_activity_update_secs: i64,
    pub owner_guid: Option<ObjectGuid>,
    pub members: BTreeMap<ObjectGuid, ChannelMemberLikeCpp>,
    pub banned: HashSet<ObjectGuid>,
}

impl ChannelStateLikeCpp {
    #[must_use]
    pub const fn is_custom(&self) -> bool {
        (self.flags & channel_flags::CUSTOM) != 0
    }

    #[must_use]
    pub fn member_guids(&self) -> Vec<ObjectGuid> {
        self.members.keys().copied().collect()
    }

    pub(crate) fn mark_dirty_if_custom(&mut self) {
        if self.is_custom() {
            self.dirty = true;
            self.dirty_generation = self.dirty_generation.wrapping_add(1);
        }
    }
}

/// Result of [`ChannelRegistry::join_channel_like_cpp`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelJoinOutcomeLikeCpp {
    pub channel_guid: ObjectGuid,
    pub channel_name: String,
    pub chat_channel_id: i32,
    pub channel_flags: u32,
    pub member_flags: u8,
    pub announce: bool,
    pub existing_members: Vec<ObjectGuid>,
}

/// Result of [`ChannelRegistry::leave_channel_like_cpp`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelLeaveOutcomeLikeCpp {
    pub channel_name: String,
    pub chat_channel_id: i32,
    pub channel_flags: u32,
    pub announce: bool,
    pub remaining_members: Vec<ObjectGuid>,
    pub new_owner: Option<ObjectGuid>,
}

/// Result of [`ChannelRegistry::say_recipients_like_cpp`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelSayOutcomeLikeCpp {
    pub channel_name: String,
    pub recipients: Vec<ObjectGuid>,
}

/// Result of a moderator/player command (`Kick`, `Ban`, `Unban`, `Moderator`, `Mute`, `SetOwner`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelModOutcomeLikeCpp {
    pub channel_name: String,
    pub chat_channel_id: i32,
    pub channel_flags: u32,
    pub notify_type: u8,
    pub target_guid: ObjectGuid,
    pub target_name: String,
    pub old_flags: u8,
    pub new_flags: u8,
    pub recipients: Vec<ObjectGuid>,
    pub target_removed: bool,
}

/// Result of [`ChannelRegistry::addon_say_for_player_like_cpp`] (`Channel::AddonSay`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChannelAddonSayOutcomeLikeCpp {
    pub channel_guid: ObjectGuid,
    pub channel_name: String,
    pub chat_channel_id: i32,
    pub sender_is_moderator: bool,
    pub recipients: Vec<ObjectGuid>,
}

/// Process-wide atomic chat channel manager (`ChannelMgr`).
#[derive(Debug, Default)]
pub struct ChannelRegistry {
    pub(crate) next_counter: AtomicI64,
    preserve_custom_channels: AtomicBool,
    pub(crate) channels: DashMap<ChannelKey, ChannelStateLikeCpp>,
    pub(crate) by_guid: DashMap<ObjectGuid, ChannelKey>,
}

impl ChannelRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_counter: AtomicI64::new(1),
            preserve_custom_channels: AtomicBool::new(false),
            channels: DashMap::new(),
            by_guid: DashMap::new(),
        }
    }

    /// Configure `CONFIG_PRESERVE_CUSTOM_CHANNELS` (`World.cpp:794`).
    pub fn set_preserve_custom_channels_like_cpp(&self, enabled: bool) {
        self.preserve_custom_channels
            .store(enabled, Ordering::Relaxed);
    }

    /// Return whether `CONFIG_PRESERVE_CUSTOM_CHANNELS` is enabled.
    #[must_use]
    pub fn preserve_custom_channels_like_cpp(&self) -> bool {
        self.preserve_custom_channels.load(Ordering::Relaxed)
    }

    pub(crate) fn normalize_key(team_mask: u8, name: &str) -> ChannelKey {
        ChannelKey {
            team_mask,
            normalized_name: name.trim().to_lowercase(),
        }
    }

    fn default_flags_for_channel_id(chat_channel_id: i32) -> u32 {
        match chat_channel_id {
            0 => channel_flags::CUSTOM,
            1 => channel_flags::BUILTIN_GENERAL,
            2 => channel_flags::BUILTIN_TRADE,
            22 => channel_flags::BUILTIN_LOCAL_DEFENSE,
            25 => channel_flags::BUILTIN_GUILD_RECRUITMENT,
            26 => channel_flags::BUILTIN_LFG,
            _ => channel_flags::BUILTIN_GENERAL,
        }
    }

    /// Join or create a built-in/custom channel (`Channel::JoinChannel`, `Channel.cpp`).
    /// On error returns the C++ `ChatNotify` code (`WRONG_PASSWORD`, `BANNED`, `PLAYER_ALREADY_MEMBER`).
    #[allow(clippy::too_many_arguments)]
    pub fn join_channel_like_cpp(
        &self,
        realm_id: u16,
        team_mask: u8,
        chat_channel_id: i32,
        zone_id: u16,
        channel_name: &str,
        password: &str,
        player_guid: ObjectGuid,
        player_name: String,
        virtual_realm_address: u32,
    ) -> Result<ChannelJoinOutcomeLikeCpp, u8> {
        let trimmed = channel_name.trim();
        if trimmed.is_empty() {
            return Err(chat_notify::INVALID_NAME);
        }
        let key = Self::normalize_key(team_mask, trimmed);
        let flags = Self::default_flags_for_channel_id(chat_channel_id);
        let built_in = chat_channel_id > 0;
        let is_trade = (flags & channel_flags::TRADE) != 0;

        let mut entry = self.channels.entry(key.clone()).or_insert_with(|| {
            let counter = self.next_counter.fetch_add(1, Ordering::Relaxed);
            let guid = ObjectGuid::create_chat_channel(
                realm_id, built_in, is_trade, zone_id, team_mask, counter,
            );
            self.by_guid.insert(guid, key.clone());
            ChannelStateLikeCpp {
                guid,
                name: trimmed.to_owned(),
                chat_channel_id,
                flags,
                team_mask,
                password: if built_in {
                    String::new()
                } else {
                    password.to_owned()
                },
                announce: !built_in,
                ownership: !built_in,
                dirty: !built_in,
                dirty_generation: u64::from(!built_in),
                next_activity_update_secs: 0,
                owner_guid: None,
                members: BTreeMap::new(),
                banned: HashSet::new(),
            }
        });

        let ch = entry.value_mut();
        if ch.members.contains_key(&player_guid) {
            return Err(chat_notify::PLAYER_ALREADY_MEMBER);
        }
        if ch.banned.contains(&player_guid) {
            return Err(chat_notify::BANNED);
        }
        if ch.is_custom() && !ch.password.is_empty() && ch.password != password {
            return Err(chat_notify::WRONG_PASSWORD);
        }

        let was_empty = ch.members.is_empty();
        if was_empty {
            // C++ `Channel.cpp:209-210`: force activity timestamp update on next tick.
            ch.next_activity_update_secs = 0;
        }
        let existing_members = ch.member_guids();
        let mut member_flags = channel_member_flags::NONE;
        if ch.is_custom() && ch.ownership && ch.owner_guid.is_none() {
            ch.owner_guid = Some(player_guid);
            member_flags |= channel_member_flags::OWNER | channel_member_flags::MODERATOR;
        }
        ch.members.insert(
            player_guid,
            ChannelMemberLikeCpp {
                guid: player_guid,
                name: player_name,
                virtual_realm_address,
                flags: member_flags,
            },
        );
        Ok(ChannelJoinOutcomeLikeCpp {
            channel_guid: ch.guid,
            channel_name: ch.name.clone(),
            chat_channel_id: ch.chat_channel_id,
            channel_flags: ch.flags,
            member_flags,
            announce: ch.announce,
            existing_members,
        })
    }

    /// Leave a channel (`Channel::LeaveChannel`, `Channel.cpp`).
    /// Transfers ownership to the next member if the owner left a custom channel,
    /// and removes empty custom channels.
    pub fn leave_channel_like_cpp(
        &self,
        team_mask: u8,
        channel_name: &str,
        player_guid: ObjectGuid,
    ) -> Result<ChannelLeaveOutcomeLikeCpp, u8> {
        let key = Self::normalize_key(team_mask, channel_name);
        let mut should_remove_empty = false;
        let mut removed_guid = None;
        let outcome = {
            let Some(mut ch) = self.channels.get_mut(&key) else {
                return Err(chat_notify::NOT_MEMBER);
            };
            if ch.members.remove(&player_guid).is_none() {
                return Err(chat_notify::NOT_MEMBER);
            }
            let mut new_owner = None;
            if ch.owner_guid == Some(player_guid) {
                ch.owner_guid = None;
                if ch.ownership {
                    ch.owner_guid = ch.members.keys().next().copied();
                    if let Some(next_owner) = ch.owner_guid
                        && let Some(m) = ch.members.get_mut(&next_owner)
                    {
                        m.flags |= channel_member_flags::OWNER | channel_member_flags::MODERATOR;
                        new_owner = Some(next_owner);
                    }
                }
            }
            if ch.is_custom() && ch.members.is_empty() && !self.preserve_custom_channels_like_cpp()
            {
                should_remove_empty = true;
                removed_guid = Some(ch.guid);
            }
            ChannelLeaveOutcomeLikeCpp {
                channel_name: ch.name.clone(),
                chat_channel_id: ch.chat_channel_id,
                channel_flags: ch.flags,
                announce: ch.announce,
                remaining_members: ch.member_guids(),
                new_owner,
            }
        };
        if should_remove_empty {
            self.channels.remove(&key);
            if let Some(guid) = removed_guid {
                self.by_guid.remove(&guid);
            }
        }
        Ok(outcome)
    }

    /// Resolve recipients for `Channel::Say` (`Channel.cpp`), checking membership and mute state.
    pub fn say_recipients_like_cpp(
        &self,
        team_mask: u8,
        channel_name: &str,
        channel_guid: Option<ObjectGuid>,
        sender_guid: ObjectGuid,
    ) -> Result<ChannelSayOutcomeLikeCpp, u8> {
        let key = if let Some(guid) = channel_guid
            && !guid.is_empty()
            && let Some(mapped) = self.by_guid.get(&guid)
        {
            mapped.clone()
        } else {
            Self::normalize_key(team_mask, channel_name)
        };
        let Some(ch) = self.channels.get(&key) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        let Some(member) = ch.members.get(&sender_guid) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        if member.is_muted() {
            return Err(chat_notify::MUTED);
        }
        Ok(ChannelSayOutcomeLikeCpp {
            channel_name: ch.name.clone(),
            recipients: ch.member_guids(),
        })
    }

    /// Snapshot channel member list (`Channel::List`).
    pub fn list_members_like_cpp(
        &self,
        team_mask: u8,
        channel_name: &str,
        requester_guid: ObjectGuid,
    ) -> Result<(String, u32, Vec<ChannelMemberLikeCpp>), u8> {
        let key = Self::normalize_key(team_mask, channel_name);
        let Some(ch) = self.channels.get(&key) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        if !ch.members.contains_key(&requester_guid) {
            return Err(chat_notify::NOT_MEMBER);
        }
        Ok((
            ch.name.clone(),
            ch.flags,
            ch.members.values().cloned().collect(),
        ))
    }

    /// Toggle channel join/leave announcements (`Channel::Announce`).
    pub fn toggle_announcements_like_cpp(
        &self,
        team_mask: u8,
        channel_name: &str,
        actor_guid: ObjectGuid,
    ) -> Result<(String, bool, Vec<ObjectGuid>), u8> {
        let key = Self::normalize_key(team_mask, channel_name);
        let Some(mut ch) = self.channels.get_mut(&key) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        let Some(actor) = ch.members.get(&actor_guid) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        if !actor.is_moderator() {
            return Err(chat_notify::NOT_MODERATOR);
        }
        ch.announce = !ch.announce;
        ch.mark_dirty_if_custom();
        Ok((ch.name.clone(), ch.announce, ch.member_guids()))
    }

    /// Query current channel owner (`Channel::SendWhoOwner`).
    pub fn owner_info_like_cpp(
        &self,
        team_mask: u8,
        channel_name: &str,
        requester_guid: ObjectGuid,
    ) -> Result<(String, Option<(ObjectGuid, String)>), u8> {
        let key = Self::normalize_key(team_mask, channel_name);
        let Some(ch) = self.channels.get(&key) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        if !ch.members.contains_key(&requester_guid) {
            return Err(chat_notify::NOT_MEMBER);
        }
        let owner = ch
            .owner_guid
            .and_then(|g| ch.members.get(&g).map(|m| (g, m.name.clone())));
        Ok((ch.name.clone(), owner))
    }

    /// Update custom channel password (`Channel::Password`).
    pub fn set_password_like_cpp(
        &self,
        team_mask: u8,
        channel_name: &str,
        actor_guid: ObjectGuid,
        new_password: String,
    ) -> Result<(String, Vec<ObjectGuid>), u8> {
        let key = Self::normalize_key(team_mask, channel_name);
        let Some(mut ch) = self.channels.get_mut(&key) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        let Some(actor) = ch.members.get(&actor_guid) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        if !actor.is_moderator() || !ch.is_custom() {
            return Err(chat_notify::NOT_MODERATOR);
        }
        ch.password = new_password;
        ch.mark_dirty_if_custom();
        Ok((ch.name.clone(), ch.member_guids()))
    }

    /// Execute a player-targeted moderation command (`SetModerator`, `UnsetModerator`,
    /// `Mute`, `Unmute`, `Kick`, `Ban`, `Unban`, `SetOwner`) by target player name.
    #[allow(clippy::too_many_arguments)]
    pub fn apply_player_command_like_cpp(
        &self,
        team_mask: u8,
        channel_name: &str,
        actor_guid: ObjectGuid,
        target_name: &str,
        command: ChannelPlayerActionLikeCpp,
    ) -> Result<ChannelModOutcomeLikeCpp, u8> {
        let key = Self::normalize_key(team_mask, channel_name);
        let Some(mut ch) = self.channels.get_mut(&key) else {
            return Err(chat_notify::NOT_MEMBER);
        };
        let Some(actor) = ch.members.get(&actor_guid).cloned() else {
            return Err(chat_notify::NOT_MEMBER);
        };
        if !ch.is_custom() {
            return Err(chat_notify::NOT_MODERATOR);
        }
        let require_owner = matches!(command, ChannelPlayerActionLikeCpp::SetOwner);
        if require_owner && !actor.is_owner() {
            return Err(chat_notify::NOT_OWNER);
        }
        if !require_owner && !actor.is_moderator() {
            return Err(chat_notify::NOT_MODERATOR);
        }

        let target_lower = target_name.trim().to_lowercase();
        let target_entry = ch
            .members
            .values()
            .find(|m| m.name.to_lowercase() == target_lower)
            .cloned();

        if matches!(command, ChannelPlayerActionLikeCpp::Unban) {
            if let Some(t) = target_entry {
                if !ch.banned.remove(&t.guid) {
                    return Err(chat_notify::PLAYER_NOT_BANNED);
                }
                ch.mark_dirty_if_custom();
                return Ok(ChannelModOutcomeLikeCpp {
                    channel_name: ch.name.clone(),
                    chat_channel_id: ch.chat_channel_id,
                    channel_flags: ch.flags,
                    notify_type: chat_notify::PLAYER_UNBANNED,
                    target_guid: t.guid,
                    target_name: t.name,
                    old_flags: t.flags,
                    new_flags: t.flags,
                    recipients: ch.member_guids(),
                    target_removed: false,
                });
            }
            return Err(chat_notify::PLAYER_NOT_BANNED);
        }

        let Some(target) = target_entry else {
            return Err(chat_notify::PLAYER_NOT_FOUND);
        };
        let old_flags = target.flags;
        let recipients = ch.member_guids();

        match command {
            ChannelPlayerActionLikeCpp::SetModerator => {
                let new_flags = old_flags | channel_member_flags::MODERATOR;
                if let Some(m) = ch.members.get_mut(&target.guid) {
                    m.flags = new_flags;
                }
                Ok(ChannelModOutcomeLikeCpp {
                    channel_name: ch.name.clone(),
                    chat_channel_id: ch.chat_channel_id,
                    channel_flags: ch.flags,
                    notify_type: chat_notify::MODE_CHANGE,
                    target_guid: target.guid,
                    target_name: target.name,
                    old_flags,
                    new_flags,
                    recipients,
                    target_removed: false,
                })
            }
            ChannelPlayerActionLikeCpp::UnsetModerator => {
                let new_flags = old_flags & !channel_member_flags::MODERATOR;
                if let Some(m) = ch.members.get_mut(&target.guid) {
                    m.flags = new_flags;
                }
                Ok(ChannelModOutcomeLikeCpp {
                    channel_name: ch.name.clone(),
                    chat_channel_id: ch.chat_channel_id,
                    channel_flags: ch.flags,
                    notify_type: chat_notify::MODE_CHANGE,
                    target_guid: target.guid,
                    target_name: target.name,
                    old_flags,
                    new_flags,
                    recipients,
                    target_removed: false,
                })
            }
            ChannelPlayerActionLikeCpp::Mute => {
                let new_flags = old_flags | channel_member_flags::MUTED;
                if let Some(m) = ch.members.get_mut(&target.guid) {
                    m.flags = new_flags;
                }
                Ok(ChannelModOutcomeLikeCpp {
                    channel_name: ch.name.clone(),
                    chat_channel_id: ch.chat_channel_id,
                    channel_flags: ch.flags,
                    notify_type: chat_notify::MODE_CHANGE,
                    target_guid: target.guid,
                    target_name: target.name,
                    old_flags,
                    new_flags,
                    recipients,
                    target_removed: false,
                })
            }
            ChannelPlayerActionLikeCpp::Unmute => {
                let new_flags = old_flags & !channel_member_flags::MUTED;
                if let Some(m) = ch.members.get_mut(&target.guid) {
                    m.flags = new_flags;
                }
                Ok(ChannelModOutcomeLikeCpp {
                    channel_name: ch.name.clone(),
                    chat_channel_id: ch.chat_channel_id,
                    channel_flags: ch.flags,
                    notify_type: chat_notify::MODE_CHANGE,
                    target_guid: target.guid,
                    target_name: target.name,
                    old_flags,
                    new_flags,
                    recipients,
                    target_removed: false,
                })
            }
            ChannelPlayerActionLikeCpp::Kick => {
                ch.members.remove(&target.guid);
                Ok(ChannelModOutcomeLikeCpp {
                    channel_name: ch.name.clone(),
                    chat_channel_id: ch.chat_channel_id,
                    channel_flags: ch.flags,
                    notify_type: chat_notify::PLAYER_KICKED,
                    target_guid: target.guid,
                    target_name: target.name,
                    old_flags,
                    new_flags: 0,
                    recipients,
                    target_removed: true,
                })
            }
            ChannelPlayerActionLikeCpp::Ban => {
                ch.members.remove(&target.guid);
                ch.banned.insert(target.guid);
                ch.mark_dirty_if_custom();
                Ok(ChannelModOutcomeLikeCpp {
                    channel_name: ch.name.clone(),
                    chat_channel_id: ch.chat_channel_id,
                    channel_flags: ch.flags,
                    notify_type: chat_notify::PLAYER_BANNED,
                    target_guid: target.guid,
                    target_name: target.name,
                    old_flags,
                    new_flags: 0,
                    recipients,
                    target_removed: true,
                })
            }
            ChannelPlayerActionLikeCpp::SetOwner => {
                if let Some(old_owner) = ch.members.get_mut(&actor_guid) {
                    old_owner.flags &= !channel_member_flags::OWNER;
                }
                let new_flags =
                    old_flags | channel_member_flags::OWNER | channel_member_flags::MODERATOR;
                if let Some(m) = ch.members.get_mut(&target.guid) {
                    m.flags = new_flags;
                }
                ch.owner_guid = Some(target.guid);
                Ok(ChannelModOutcomeLikeCpp {
                    channel_name: ch.name.clone(),
                    chat_channel_id: ch.chat_channel_id,
                    channel_flags: ch.flags,
                    notify_type: chat_notify::OWNER_CHANGED,
                    target_guid: target.guid,
                    target_name: target.name,
                    old_flags,
                    new_flags,
                    recipients,
                    target_removed: false,
                })
            }
            ChannelPlayerActionLikeCpp::Unban => unreachable!(),
        }
    }

    /// Synchronize a player's built-in zone channels (`General - <Zone>`,
    /// `LocalDefense - <Zone>`, and `Trade - City` when entering/leaving a capital
    /// city) across a zone transition (`Player::UpdateZone`, `ChannelMgr.cpp`).
    #[allow(clippy::too_many_arguments)]
    pub fn sync_player_zone_channels_like_cpp(
        &self,
        realm_id: u16,
        team_mask: u8,
        old_zone_name: Option<&str>,
        old_is_city: bool,
        new_zone_id: u16,
        new_zone_name: &str,
        new_is_city: bool,
        player_guid: ObjectGuid,
        player_name: String,
        virtual_realm_address: u32,
    ) -> ZoneChannelSyncOutcomeLikeCpp {
        let mut outcome = ZoneChannelSyncOutcomeLikeCpp::default();
        let new_trimmed = new_zone_name.trim();

        if let Some(old_name) = old_zone_name.map(str::trim).filter(|s| !s.is_empty())
            && !old_name.eq_ignore_ascii_case(new_trimmed)
        {
            for ch_name in [
                format!("General - {old_name}"),
                format!("LocalDefense - {old_name}"),
            ] {
                if let Ok(left) = self.leave_channel_like_cpp(team_mask, &ch_name, player_guid) {
                    outcome.left.push(left);
                }
            }
        }

        if old_is_city
            && !new_is_city
            && let Ok(left) = self.leave_channel_like_cpp(team_mask, "Trade - City", player_guid)
        {
            outcome.left.push(left);
        }

        if !new_trimmed.is_empty() {
            for (channel_id, ch_name) in [
                (
                    builtin_channel_ids::GENERAL,
                    format!("General - {new_trimmed}"),
                ),
                (
                    builtin_channel_ids::LOCAL_DEFENSE,
                    format!("LocalDefense - {new_trimmed}"),
                ),
            ] {
                if let Ok(joined) = self.join_channel_like_cpp(
                    realm_id,
                    team_mask,
                    channel_id,
                    new_zone_id,
                    &ch_name,
                    "",
                    player_guid,
                    player_name.clone(),
                    virtual_realm_address,
                ) {
                    outcome.joined.push(joined);
                }
            }
        }

        if new_is_city
            && let Ok(joined) = self.join_channel_like_cpp(
                realm_id,
                team_mask,
                builtin_channel_ids::TRADE,
                new_zone_id,
                "Trade - City",
                "",
                player_guid,
                player_name,
                virtual_realm_address,
            )
        {
            outcome.joined.push(joined);
        }

        outcome
    }
}

/// Result of [`ChannelRegistry::sync_player_zone_channels_like_cpp`].
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ZoneChannelSyncOutcomeLikeCpp {
    pub left: Vec<ChannelLeaveOutcomeLikeCpp>,
    pub joined: Vec<ChannelJoinOutcomeLikeCpp>,
}

/// Concrete player-targeted channel moderation actions (`ChatHandler.cpp`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChannelPlayerActionLikeCpp {
    SetModerator,
    UnsetModerator,
    Mute,
    Unmute,
    Kick,
    Ban,
    Unban,
    SetOwner,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_mgr_lifecycle_password_mute_ban_and_owner_transfer_match_cpp() {
        let mgr = ChannelRegistry::new();
        let alice = ObjectGuid::create_player(1, 10);
        let bob = ObjectGuid::create_player(1, 20);
        let carol = ObjectGuid::create_player(1, 30);

        // Alice creates custom password-protected channel "Raids".
        let j1 = mgr
            .join_channel_like_cpp(1, 1, 0, 0, "Raids", "secret", alice, "Alice".into(), 1)
            .unwrap();
        assert_eq!(j1.channel_flags, channel_flags::CUSTOM);
        assert_ne!(j1.member_flags & channel_member_flags::OWNER, 0);

        // Wrong password rejected.
        assert_eq!(
            mgr.join_channel_like_cpp(1, 1, 0, 0, "raids", "wrong", bob, "Bob".into(), 1)
                .unwrap_err(),
            chat_notify::WRONG_PASSWORD
        );

        // Correct password joins case-insensitively and sees Alice.
        let j2 = mgr
            .join_channel_like_cpp(1, 1, 0, 0, "RAIDS", "secret", bob, "Bob".into(), 1)
            .unwrap();
        assert_eq!(j2.existing_members, vec![alice]);

        // Both receive channel say messages.
        let say = mgr
            .say_recipients_like_cpp(1, "Raids", Some(j1.channel_guid), bob)
            .unwrap();
        assert_eq!(say.recipients.len(), 2);

        // Alice mutes Bob -> Bob gets MUTED error on Say.
        let mute = mgr
            .apply_player_command_like_cpp(
                1,
                "Raids",
                alice,
                "Bob",
                ChannelPlayerActionLikeCpp::Mute,
            )
            .unwrap();
        assert_ne!(mute.new_flags & channel_member_flags::MUTED, 0);
        assert_eq!(
            mgr.say_recipients_like_cpp(1, "Raids", None, bob)
                .unwrap_err(),
            chat_notify::MUTED
        );

        // Alice bans Bob -> Bob removed and blocked from rejoining.
        let ban = mgr
            .apply_player_command_like_cpp(
                1,
                "Raids",
                alice,
                "Bob",
                ChannelPlayerActionLikeCpp::Ban,
            )
            .unwrap();
        assert!(ban.target_removed);
        assert_eq!(
            mgr.join_channel_like_cpp(1, 1, 0, 0, "Raids", "secret", bob, "Bob".into(), 1)
                .unwrap_err(),
            chat_notify::BANNED
        );

        // Carol joins, Alice leaves -> Carol inherits ownership.
        mgr.join_channel_like_cpp(1, 1, 0, 0, "Raids", "secret", carol, "Carol".into(), 1)
            .unwrap();
        let left = mgr.leave_channel_like_cpp(1, "Raids", alice).unwrap();
        assert_eq!(left.new_owner, Some(carol));

        // Built-in Trade channel (id 2) sets BUILTIN_TRADE flags and no custom owner.
        let trade = mgr
            .join_channel_like_cpp(1, 1, 2, 1519, "Trade - City", "", carol, "Carol".into(), 1)
            .unwrap();
        assert_eq!(trade.channel_flags, channel_flags::BUILTIN_TRADE);
        assert_eq!(trade.member_flags, channel_member_flags::NONE);
    }

    #[test]
    fn zone_channel_sync_transitions_general_local_defense_and_trade_city_like_cpp() {
        let mgr = ChannelRegistry::new();
        let alice = ObjectGuid::create_player(1, 100);

        // Initial login into Stormwind City (city = true) -> joins General, LocalDefense, Trade.
        let enter_sw = mgr.sync_player_zone_channels_like_cpp(
            1,
            1,
            None,
            false,
            1519,
            "Stormwind City",
            true,
            alice,
            "Alice".into(),
            1,
        );
        assert!(enter_sw.left.is_empty());
        assert_eq!(enter_sw.joined.len(), 3);
        assert_eq!(enter_sw.joined[0].channel_name, "General - Stormwind City");
        assert_eq!(
            enter_sw.joined[1].channel_name,
            "LocalDefense - Stormwind City"
        );
        assert_eq!(enter_sw.joined[2].channel_name, "Trade - City");

        // Move to Ironforge (still a city) -> leaves Stormwind General/LocalDefense, keeps Trade - City!
        let enter_if = mgr.sync_player_zone_channels_like_cpp(
            1,
            1,
            Some("Stormwind City"),
            true,
            1537,
            "Ironforge",
            true,
            alice,
            "Alice".into(),
            1,
        );
        assert_eq!(enter_if.left.len(), 2);
        assert_eq!(enter_if.joined.len(), 2);
        assert_eq!(enter_if.joined[0].channel_name, "General - Ironforge");

        // Leave Ironforge to Dun Morogh (non-city) -> leaves General, LocalDefense, AND Trade - City.
        let enter_dm = mgr.sync_player_zone_channels_like_cpp(
            1,
            1,
            Some("Ironforge"),
            true,
            1,
            "Dun Morogh",
            false,
            alice,
            "Alice".into(),
            1,
        );
        assert_eq!(enter_dm.left.len(), 3);
        assert_eq!(enter_dm.left[2].channel_name, "Trade - City");
        assert_eq!(enter_dm.joined.len(), 2);
    }
}
