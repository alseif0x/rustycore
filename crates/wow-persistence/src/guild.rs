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

/// Hydrated row from `guild_bank_tab`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGuildBankTabRowLikeCpp {
    pub guild_id: u64,
    pub tab_id: u8,
    pub name: String,
    pub icon: String,
    pub text: String,
}

/// Hydrated row from `guild_bank_item LEFT JOIN item_instance`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGuildBankItemRowLikeCpp {
    pub guild_id: u64,
    pub tab_id: u8,
    pub slot_id: u8,
    pub item_guid_low: u64,
    pub item_entry: u32,
    pub count: u32,
}

/// Hydrated row from `guild_bank_eventlog`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedGuildBankEventLogRowLikeCpp {
    pub guild_id: u64,
    pub log_guid: u32,
    pub tab_id: u8,
    pub event_type: u8,
    pub player_guid_low: u64,
    pub item_or_money: u64,
    pub item_stack_count: u16,
    pub dest_tab_id: u8,
    pub timestamp: u64,
}

/// Hydrated row from `guild_member_withdraw`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoadedGuildMemberWithdrawRowLikeCpp {
    pub player_guid_low: u64,
    pub tab_slots: [u32; 8],
    pub money: u64,
}

/// Persisted guild bank event log row (`DEL_GUILD_BANK_EVENTLOG` + `INS_GUILD_BANK_EVENTLOG`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuildBankEventLogPersistRowLikeCpp {
    pub log_guid: u32,
    pub tab_id: u8,
    pub event_type: u8,
    pub player_guid_low: u64,
    pub item_or_money: u64,
    pub item_stack_count: u16,
    pub dest_tab_id: u8,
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
    pub bank_tabs: Vec<LoadedGuildBankTabRowLikeCpp>,
    pub bank_items: Vec<LoadedGuildBankItemRowLikeCpp>,
    pub bank_event_logs: Vec<LoadedGuildBankEventLogRowLikeCpp>,
    pub member_withdraws: Vec<LoadedGuildMemberWithdrawRowLikeCpp>,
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

/// Hydrated row from `petition LEFT JOIN characters`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedPetitionRowLikeCpp {
    pub petition_guid_low: u64,
    pub owner_guid_low: u64,
    pub owner_account_id: u32,
    pub owner_race: u8,
    pub name: String,
}

/// Hydrated row from `petition_sign LEFT JOIN characters`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedPetitionSignatureRowLikeCpp {
    pub petition_guid_low: u64,
    pub owner_guid_low: u64,
    pub player_guid_low: u64,
    pub player_account_id: u32,
    pub name: String,
    pub level: u8,
    pub race_id: u8,
    pub class_id: u8,
    pub gender: u8,
    pub zone_id: u32,
    pub logout_time: u64,
}

/// Complete startup snapshot from `PetitionMgr::LoadPetitions` + `LoadSignatures`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedPetitionSnapshotLikeCpp {
    pub petitions: Vec<LoadedPetitionRowLikeCpp>,
    pub signatures: Vec<LoadedPetitionSignatureRowLikeCpp>,
}

/// Atomic guild charter purchase payload (`HandlePetitionBuy`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuyGuildPetitionPersistRequestLikeCpp {
    pub owner_guid_low: u64,
    pub petition_guid_low: u64,
    pub item_entry: u32,
    pub bag_db_guid: u64,
    pub slot: u8,
    pub new_money: u64,
    pub name: String,
    pub stale_petition_guids_low: Vec<u64>,
}

/// Atomic guild charter turn-in payload (`HandleTurnInPetition`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnInGuildPetitionPersistRequestLikeCpp {
    pub petition_guid_low: u64,
    pub guild_create: GuildCreatePersistRequestLikeCpp,
    pub signers: Vec<(u64, u8, Option<GuildEventLogPersistRowLikeCpp>)>,
}

/// Atomic Tabard Designer emblem + 10g cost payload (`Guild::HandleSetEmblem`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveGuildEmblemPersistRequestLikeCpp {
    pub guild_id: u64,
    pub player_guid_low: u64,
    pub new_money: u64,
    pub style: i32,
    pub color: i32,
    pub border_style: i32,
    pub border_color: i32,
    pub background_color: i32,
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

    fn buy_guild_bank_tab_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        event_log: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_guild_bank_tab_info_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        name: String,
        icon: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_guild_bank_tab_text_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        text: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn update_guild_bank_money_like_cpp(
        &self,
        guild_id: u64,
        new_bank_money: u64,
        member_withdraw_money: Option<(u64, u64)>,
        event_log: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn upsert_guild_bank_item_like_cpp(
        &self,
        guild_id: u64,
        tab_id: u8,
        slot_id: u8,
        item_guid_low: Option<u64>,
        member_withdraw_tabs: Option<(u64, [u32; 8])>,
        event_log: Option<GuildBankEventLogPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    fn reset_guild_member_withdrawals_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp>;

    /// Load all persisted guild petitions and signatures (`PetitionMgr::LoadPetitions` + `LoadSignatures`).
    fn load_all_petitions_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedPetitionSnapshotLikeCpp, String>> {
        Box::pin(async { Ok(LoadedPetitionSnapshotLikeCpp::default()) })
    }

    /// Atomically persist charter purchase (`UPD_CHAR_MONEY` + `INS_ITEM_INSTANCE` +
    /// `REP_CHAR_INVENTORY_ITEM` + stale cleanup + `INS_PETITION`).
    fn buy_guild_petition_like_cpp(
        &self,
        _request: BuyGuildPetitionPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }

    /// Delete one petition and all its signatures (`PetitionMgr::RemovePetition`).
    fn delete_petition_by_guid_like_cpp(
        &self,
        _petition_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }

    /// Delete all petitions and signatures owned by `owner_guid_low` (`PetitionMgr::RemovePetitionsByOwner`).
    fn delete_petitions_by_owner_like_cpp(
        &self,
        _owner_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }

    /// Insert one petition signature (`Petition::AddSignature`).
    fn insert_petition_signature_like_cpp(
        &self,
        _owner_guid_low: u64,
        _petition_guid_low: u64,
        _signer_guid_low: u64,
        _signer_account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }

    /// Delete all petition signatures cast by `signer_guid_low` (`PetitionMgr::RemoveSignaturesBySigner`).
    fn delete_signatures_by_signer_like_cpp(
        &self,
        _signer_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }

    /// Rename one persisted petition (`Petition::UpdateName`).
    fn update_petition_name_like_cpp(
        &self,
        _petition_guid_low: u64,
        _new_name: String,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }

    /// Atomically commit guild creation, initial signer memberships, charter item deletion,
    /// and petition/signature removal (`HandleTurnInPetition`).
    fn turn_in_guild_petition_like_cpp(
        &self,
        _request: TurnInGuildPetitionPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }

    /// Atomically commit `UPD_CHAR_MONEY` and `UPD_GUILD_EMBLEM_INFO` (`Guild::HandleSetEmblem`).
    fn save_guild_emblem_with_money_like_cpp(
        &self,
        _request: SaveGuildEmblemPersistRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, GuildPersistenceOutcomeLikeCpp> {
        Box::pin(async { GuildPersistenceOutcomeLikeCpp::Committed })
    }
}
