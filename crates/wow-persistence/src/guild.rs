// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free persistence capability for the durable Guild lifecycle (Part-2 P2.1c / #48).
//!
//! C++ anchors (`/home/server/woltk-trinity-legacy`):
//! - `Guilds/GuildMgr.cpp` (`LoadGuilds`)
//! - `Guilds/Guild.cpp` (`Create`, `Disband`, `AddMember`, `DeleteMember`,
//!   `ChangeMemberRank`, `SwitchGuildLeader`, `SetMOTD`, `SetInfo`,
//!   `SetPublicNote`, `SetOfficerNote`, `CreateRank`, `DeleteRank`,
//!   `SwapRanks`, `SaveRankToDB`, `SetEmblem`, `LogGuildEvent`)

use crate::PersistenceFutureLikeCpp;

/// Hydrated row from `guild`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGuildRowLikeCpp {
    pub guild_id: u64,
    pub name: String,
    pub leader_guid_low: u64,
    pub emblem_style: i32,
    pub emblem_color: i32,
    pub border_style: i32,
    pub border_color: i32,
    pub background_color: i32,
    pub info_text: String,
    pub motd: String,
    pub created_date: u64,
    pub bank_money: u64,
}

/// Hydrated row from `guild_rank`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGuildRankRowLikeCpp {
    pub guild_id: u64,
    pub rank_id: u8,
    pub rank_order: u8,
    pub name: String,
    pub rights: u32,
    pub bank_money_per_day: u32,
}

/// Hydrated row from `guild_member LEFT JOIN characters`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGuildMemberRowLikeCpp {
    pub guild_id: u64,
    pub player_guid_low: u64,
    pub rank_id: u8,
    pub public_note: String,
    pub officer_note: String,
    pub name: String,
    pub level: u8,
    pub race_id: u8,
    pub class_id: u8,
    pub gender: u8,
    pub zone_id: u32,
    pub account_id: u32,
    pub logout_time: u64,
}

/// Hydrated row from `guild_bank_right`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGuildBankRightRowLikeCpp {
    pub guild_id: u64,
    pub tab_id: u8,
    pub rank_id: u8,
    pub rights: i8,
    pub slots_per_day: u32,
}

/// Hydrated row from `guild_eventlog`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGuildEventLogRowLikeCpp {
    pub guild_id: u64,
    pub log_guid: u32,
    pub event_type: u8,
    pub player_guid_1_low: u64,
    pub player_guid_2_low: u64,
    pub new_rank: u8,
    pub timestamp: u64,
}

/// Complete startup snapshot from `GuildMgr::LoadGuilds`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedGuildSnapshotLikeCpp {
    pub guilds: Vec<LoadedGuildRowLikeCpp>,
    pub ranks: Vec<LoadedGuildRankRowLikeCpp>,
    pub members: Vec<LoadedGuildMemberRowLikeCpp>,
    pub bank_rights: Vec<LoadedGuildBankRightRowLikeCpp>,
    pub event_logs: Vec<LoadedGuildEventLogRowLikeCpp>,
}

/// Persisted rank + 8 bank-tab rights payload (`INS_GUILD_RANK` + `INS_GUILD_BANK_RIGHT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuildRankPersistRowLikeCpp {
    pub rank_id: u8,
    pub rank_order: u8,
    pub name: String,
    pub rights: u32,
    pub bank_money_per_day: u32,
    pub tab_rights: [(i8, u32); 8],
}

/// Persisted guild event log row (`DEL_GUILD_EVENTLOG` + `INS_GUILD_EVENTLOG`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuildEventLogPersistRowLikeCpp {
    pub log_guid: u32,
    pub event_type: u8,
    pub player_guid_1_low: u64,
    pub player_guid_2_low: u64,
    pub new_rank: u8,
    pub timestamp: u64,
}

/// Atomic guild creation payload (`Guild::Create`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuildCreatePersistRequestLikeCpp {
    pub guild_id: u64,
    pub name: String,
    pub leader_guid_low: u64,
    pub created_date: u64,
    pub ranks: Vec<GuildRankPersistRowLikeCpp>,
}

/// Classified transactional outcome for Guild mutations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuildPersistenceOutcomeLikeCpp {
    Committed,
    DefinitelyRolledBack { reason: String },
    CommitOutcomeUnknown { reason: String },
}

/// SQLx-free durable Guild persistence capability.
pub trait GuildPersistencePortLikeCpp: Send + Sync {
    fn load_all_guilds_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedGuildSnapshotLikeCpp, String>>;

    fn create_guild_like_cpp(
        &self,
        request: GuildCreatePersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn disband_guild_like_cpp(
        &self,
        guild_id: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn add_member_like_cpp(
        &self,
        guild_id: u64,
        member_guid_low: u64,
        rank_id: u8,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn remove_member_like_cpp(
        &self,
        guild_id: u64,
        member_guid_low: u64,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_member_rank_like_cpp(
        &self,
        guild_id: u64,
        member_guid_low: u64,
        new_rank: u8,
        event_log: Option<GuildEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_leader_like_cpp(
        &self,
        guild_id: u64,
        old_leader_guid_low: u64,
        old_leader_new_rank: u8,
        new_leader_guid_low: u64,
        new_leader_rank: u8,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_motd_like_cpp(
        &self,
        guild_id: u64,
        motd: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_info_text_like_cpp(
        &self,
        guild_id: u64,
        info_text: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_member_note_like_cpp(
        &self,
        member_guid_low: u64,
        note: String,
        is_public: bool,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn add_rank_like_cpp(
        &self,
        guild_id: u64,
        rank: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn delete_rank_like_cpp(
        &self,
        guild_id: u64,
        rank_id: u8,
        reordered_ranks: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn shift_rank_orders_like_cpp(
        &self,
        guild_id: u64,
        reordered_ranks: Vec<(u8, u8)>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_rank_permissions_like_cpp(
        &self,
        guild_id: u64,
        rank: GuildRankPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_emblem_like_cpp(
        &self,
        guild_id: u64,
        style: i32,
        color: i32,
        border_style: i32,
        border_color: i32,
        background_color: i32,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;
}
