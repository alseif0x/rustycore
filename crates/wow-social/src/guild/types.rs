// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `Guild.h` domain vocabulary, rights bitmasks, ranks, members, and errors.

use wow_core::ObjectGuid;

pub type GuildId = u64;
pub type GuildRankId = u8;
pub type GuildRankOrder = u8;

pub const GUILD_BANK_MAX_TABS: usize = 8;
pub const GUILD_RANKS_MIN_COUNT: usize = 2;
pub const GUILD_RANKS_MAX_COUNT: usize = 10;
pub const GUILD_RANK_GUILD_MASTER: GuildRankId = 0;
pub const GUILD_RANK_NONE: GuildRankId = 0xFF;
pub const GUILD_WITHDRAW_MONEY_UNLIMITED: u32 = 0xFFFF_FFFF;
pub const GUILD_WITHDRAW_SLOT_UNLIMITED: u32 = 0xFFFF_FFFF;
pub const GUILD_EVENTLOG_MAX_RECORDS: usize = 100;
pub const GUILD_MOTD_MAX_BYTES: usize = 255;
pub const GUILD_INFO_MAX_BYTES: usize = 500;
pub const GUILD_NOTE_MAX_BYTES: usize = 31;
pub const GUILD_RANK_NAME_MAX_BYTES: usize = 15;
pub const GUILD_NAME_MAX_BYTES: usize = 24;

/// C++ `GuildRankRights` (`Guild.h:83-108`).
pub mod rank_rights {
    pub const NONE: u32 = 0x0000_0000;
    pub const GCHAT_LISTEN: u32 = 0x0000_0001;
    pub const GCHAT_SPEAK: u32 = 0x0000_0002;
    pub const OFFCHAT_LISTEN: u32 = 0x0000_0004;
    pub const OFFCHAT_SPEAK: u32 = 0x0000_0008;
    pub const INVITE: u32 = 0x0000_0010;
    pub const REMOVE: u32 = 0x0000_0020;
    pub const ROSTER: u32 = 0x0000_0040;
    pub const PROMOTE: u32 = 0x0000_0080;
    pub const DEMOTE: u32 = 0x0000_0100;
    pub const SET_MOTD: u32 = 0x0000_1000;
    pub const EDIT_PUBLIC_NOTE: u32 = 0x0000_2000;
    pub const VIEW_OFF_NOTE: u32 = 0x0000_4000;
    pub const EDIT_OFF_NOTE: u32 = 0x0000_8000;
    pub const MODIFY_GUILD_INFO: u32 = 0x0001_0000;
    pub const WITHDRAW_GOLD_LOCK: u32 = 0x0002_0000;
    pub const WITHDRAW_REPAIR: u32 = 0x0004_0000;
    pub const WITHDRAW_GOLD: u32 = 0x0008_0000;
    pub const CREATE_GUILD_EVENT: u32 = 0x0010_0000;
    pub const ALL: u32 = 0x00DD_FFBF;
}

/// C++ `GuildBankRights` (`Guild.h:166-174`).
pub mod bank_rights {
    pub const NONE: i8 = 0x00;
    pub const VIEW_TAB: i8 = 0x01;
    pub const PUT_ITEM: i8 = 0x02;
    pub const UPDATE_TEXT: i8 = 0x04;
    pub const DEPOSIT_ITEM: i8 = VIEW_TAB | PUT_ITEM;
    pub const FULL: i8 = -1;
}

/// C++ `GuildMemberFlags` (`Guild.h:210-217`).
pub mod member_flags {
    pub const NONE: u8 = 0x00;
    pub const ONLINE: u8 = 0x01;
    pub const AFK: u8 = 0x02;
    pub const DND: u8 = 0x04;
    pub const MOBILE: u8 = 0x08;
}

/// C++ `GuildCommandType` (`Guild.h:110-128`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuildCommandType {
    CreateGuild = 0,
    InvitePlayer = 1,
    LeaveGuild = 3,
    GetRoster = 5,
    PromotePlayer = 6,
    DemotePlayer = 7,
    RemovePlayer = 8,
    ChangeLeader = 10,
    EditMotd = 11,
    GuildChat = 13,
    Founder = 14,
    ChangeRank = 16,
    EditPublicNote = 19,
    ViewTab = 21,
    MoveItem = 22,
    Repair = 25,
}

/// C++ `GuildCommandError` (`Guild.h:130-164`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuildCommandError {
    Success = 0,
    Internal = 1,
    AlreadyInGuild = 2,
    AlreadyInGuildS = 3,
    InvitedToGuild = 4,
    AlreadyInvitedToGuildS = 5,
    NameInvalid = 6,
    NameExistsS = 7,
    /// Shared numeric value `8` for `ERR_GUILD_LEADER_LEAVE` and `ERR_GUILD_PERMISSIONS`.
    PermissionsOrLeaderLeave = 8,
    PlayerNotInGuild = 9,
    PlayerNotInGuildS = 10,
    PlayerNotFoundS = 11,
    NotAllied = 12,
    RankTooHighS = 13,
    RankTooLowS = 14,
    RanksLocked = 17,
    RankInUse = 18,
    IgnoringYouS = 19,
    ForceRosterUpdate = 20,
    WithdrawLimit = 25,
    NotEnoughMoney = 26,
    BankFull = 28,
    ItemNotFound = 29,
    TooMuchMoney = 31,
    BankWrongTab = 32,
}

/// C++ `GuildEventLogTypes` (`Guild.h:190-198`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuildEventLogType {
    InvitePlayer = 1,
    JoinGuild = 2,
    PromotePlayer = 3,
    DemotePlayer = 4,
    UninvitePlayer = 5,
    LeaveGuild = 6,
}

/// C++ `EMBLEM_PRICE = 10 * GOLD` (`Guild.h:84`, 100,000 copper).
pub const GUILD_EMBLEM_COST_COPPER_LIKE_CPP: u64 = 100_000;

/// C++ `GuildEmblemError` (`Guild.h:200-208`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuildEmblemError {
    Success = 0,
    InvalidTabardColors = 1,
    NoGuild = 2,
    NotGuildMaster = 3,
    NotEnoughMoney = 4,
    InvalidVendor = 5,
}

/// C++ `EmblemInfo` (`Guild.h:242-265`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildEmblemInfo {
    pub style: u32,
    pub color: u32,
    pub border_style: u32,
    pub border_color: u32,
    pub background_color: u32,
}

impl GuildEmblemInfo {
    /// C++ `EmblemInfo::ValidateEmblemColors` / basic range validation.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.style < 200
            && self.color < 64
            && self.border_style < 16
            && self.border_color < 64
            && self.background_color < 64
    }
}

/// Per-tab guild bank permissions for one guild rank.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildBankTabRight {
    pub flags: i8,
    pub withdraw_item_limit: u32,
}

/// One rank entry inside a guild (`guild_rank` table).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildRankInfo {
    pub rank_id: GuildRankId,
    pub rank_order: GuildRankOrder,
    pub name: String,
    pub rights: u32,
    pub bank_money_per_day: u32,
    pub tab_rights: [GuildBankTabRight; GUILD_BANK_MAX_TABS],
}

/// Roster and membership state for one guild member (`guild_member` table).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildMember {
    pub guid: ObjectGuid,
    pub account_id: u32,
    pub name: String,
    pub rank_id: GuildRankId,
    pub level: u8,
    pub class_id: u8,
    pub race_id: u8,
    pub gender: u8,
    pub area_id: u32,
    pub flags: u8,
    pub public_note: String,
    pub officer_note: String,
    pub logout_time: u64,
    pub achievement_points: i32,
    pub bank_withdraw_money: u64,
    pub bank_withdraw_tab_slots: [u32; GUILD_BANK_MAX_TABS],
}

impl GuildMember {
    #[must_use]
    pub fn is_online(&self) -> bool {
        (self.flags & member_flags::ONLINE) != 0
    }
}

/// Input snapshot used when creating a guild or admitting a member.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildMemberSeed {
    pub guid: ObjectGuid,
    pub account_id: u32,
    pub name: String,
    pub level: u8,
    pub class_id: u8,
    pub race_id: u8,
    pub gender: u8,
    pub area_id: u32,
    pub online: bool,
    pub now_unix: u64,
}

/// One record in the circular guild event log (`guild_eventlog` table).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildEventLogEntry {
    pub log_guid: u32,
    pub event_type: GuildEventLogType,
    pub player_guid1: ObjectGuid,
    pub player_guid2: ObjectGuid,
    pub new_rank: GuildRankId,
    pub timestamp: u64,
}

/// Pending invitation tracked by `GuildRegistry`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PendingGuildInvite {
    pub guild_id: GuildId,
    pub guild_name: String,
    pub inviter_guid: ObjectGuid,
    pub inviter_name: String,
    pub target_guid: ObjectGuid,
}

/// Result of a domain guild operation failure, carrying C++ command error metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildOpError {
    pub command: GuildCommandType,
    pub error: GuildCommandError,
    pub target_name: String,
}

impl GuildOpError {
    #[must_use]
    pub fn new(
        command: GuildCommandType,
        error: GuildCommandError,
        target_name: impl Into<String>,
    ) -> Self {
        Self {
            command,
            error,
            target_name: target_name.into(),
        }
    }
}

/// Outcome of `GuildRegistry::leave_guild`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GuildLeaveOutcome {
    Left {
        guild_id: GuildId,
        guild_name: String,
        leaver_name: String,
        remaining_members: Vec<ObjectGuid>,
    },
    Disbanded {
        guild_id: GuildId,
        guild_name: String,
        former_members: Vec<ObjectGuid>,
    },
}

/// Outcome of a rank promotion, demotion, or assignment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildRankChangeOutcome {
    pub guild_id: GuildId,
    pub actor_guid: ObjectGuid,
    pub target_guid: ObjectGuid,
    pub target_name: String,
    pub new_rank_id: GuildRankId,
    pub promoted: bool,
    pub member_guids: Vec<ObjectGuid>,
}

/// Outcome of a guild master transfer (`Guild::HandleSetLeader`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildLeaderTransferOutcome {
    pub guild_id: GuildId,
    pub old_leader_guid: ObjectGuid,
    pub old_leader_name: String,
    pub new_leader_guid: ObjectGuid,
    pub new_leader_name: String,
    pub old_leader_new_rank: GuildRankId,
    pub member_guids: Vec<ObjectGuid>,
}
