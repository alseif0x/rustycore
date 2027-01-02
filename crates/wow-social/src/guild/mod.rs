// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical atomic Guild authority (`Guild` + `GuildRegistry`), anchored in
//! TrinityCore 3.4.3 `Guild.cpp` and `GuildMgr.cpp`.
//!
//! All `DashMap` locks are strictly leaf-scoped and never held across `.await`
//! or packet delivery.

mod bank;
mod bank_ops;
mod membership;
mod petition;
mod ranks_and_meta;
pub mod types;

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use dashmap::DashMap;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator};

pub use bank::*;
pub use bank_ops::BankToBankPlanLikeCpp;
pub use petition::*;
pub use types::*;

/// Canonical in-memory state of one guild.
#[derive(Clone, Debug)]
pub struct Guild {
    pub id: GuildId,
    pub name: String,
    pub leader_guid: ObjectGuid,
    pub emblem: GuildEmblemInfo,
    pub info_text: String,
    pub motd: String,
    pub created_date: u64,
    pub bank_money: u64,
    pub bank_tabs_count: u8,
    pub bank_tabs: Vec<GuildBankTabLikeCpp>,
    pub bank_money_log: VecDeque<GuildBankLogEntryLikeCpp>,
    pub ranks: Vec<GuildRankInfo>,
    pub members: BTreeMap<ObjectGuid, GuildMember>,
    pub event_log: VecDeque<GuildEventLogEntry>,
    next_event_log_guid: u32,
    next_bank_log_guid: u32,
}

impl Guild {
    /// Create a fresh guild with C++ 3.4.3 default ranks (`Guild::_CreateDefaultGuildRanks`).
    #[must_use]
    pub fn new_with_default_ranks(
        id: GuildId,
        name: String,
        leader: GuildMemberSeed,
        created_date: u64,
    ) -> Self {
        let mut guild = Self {
            id,
            name,
            leader_guid: leader.guid,
            emblem: GuildEmblemInfo::default(),
            info_text: String::new(),
            motd: String::new(),
            created_date,
            bank_money: 0,
            bank_tabs_count: 0,
            bank_tabs: Vec::new(),
            bank_money_log: VecDeque::new(),
            ranks: default_guild_ranks_like_cpp(),
            members: BTreeMap::new(),
            event_log: VecDeque::new(),
            next_event_log_guid: 1,
            next_bank_log_guid: 1,
        };
        let leader_member = member_from_seed(leader, GUILD_RANK_GUILD_MASTER);
        guild.members.insert(leader_member.guid, leader_member);
        guild
    }

    /// Reconstruct a guild loaded from MariaDB.
    #[must_use]
    #[allow(clippy::too_many_arguments)]
    pub fn from_loaded(
        id: GuildId,
        name: String,
        leader_guid: ObjectGuid,
        emblem: GuildEmblemInfo,
        info_text: String,
        motd: String,
        created_date: u64,
        bank_money: u64,
        bank_tabs_count: u8,
        mut ranks: Vec<GuildRankInfo>,
        members: BTreeMap<ObjectGuid, GuildMember>,
        event_log: VecDeque<GuildEventLogEntry>,
    ) -> Self {
        if ranks.is_empty() {
            ranks = default_guild_ranks_like_cpp();
        }
        ranks.sort_by_key(|r| r.rank_order);
        let next_event_log_guid = event_log
            .iter()
            .map(|e| e.log_guid)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        Self {
            id,
            name,
            leader_guid,
            emblem,
            info_text,
            motd,
            created_date,
            bank_money,
            bank_tabs_count,
            bank_tabs: Vec::new(),
            bank_money_log: VecDeque::new(),
            ranks,
            members,
            event_log,
            next_event_log_guid,
            next_bank_log_guid: 1,
        }
    }

    /// Construct the C++ 3.4.3 `ObjectGuid::Create<HighGuid::Guild>(id)`.
    #[must_use]
    pub fn guid(&self, realm_id: u16) -> ObjectGuid {
        ObjectGuid::create_guild(HighGuid::Guild, realm_id, self.id as i64)
    }

    #[must_use]
    pub fn member(&self, guid: &ObjectGuid) -> Option<&GuildMember> {
        self.members.get(guid)
    }

    #[must_use]
    pub fn is_leader(&self, guid: &ObjectGuid) -> bool {
        self.leader_guid == *guid
    }

    #[must_use]
    pub fn rank_by_id(&self, rank_id: GuildRankId) -> Option<&GuildRankInfo> {
        self.ranks.iter().find(|r| r.rank_id == rank_id)
    }

    #[must_use]
    pub fn rank_by_order(&self, rank_order: GuildRankOrder) -> Option<&GuildRankInfo> {
        self.ranks.iter().find(|r| r.rank_order == rank_order)
    }

    #[must_use]
    pub fn has_rank_right(&self, guid: &ObjectGuid, right: u32) -> bool {
        if self.is_leader(guid) {
            return true;
        }
        let Some(member) = self.members.get(guid) else {
            return false;
        };
        self.rank_by_id(member.rank_id)
            .is_some_and(|rank| (rank.rights & right) != 0)
    }

    #[must_use]
    pub fn lowest_rank_id(&self) -> GuildRankId {
        self.ranks
            .iter()
            .max_by_key(|r| r.rank_order)
            .map_or(GUILD_RANK_GUILD_MASTER, |r| r.rank_id)
    }

    #[must_use]
    pub fn member_guids(&self) -> Vec<ObjectGuid> {
        self.members.keys().copied().collect()
    }

    #[must_use]
    pub fn online_member_guids(&self) -> Vec<ObjectGuid> {
        self.members
            .values()
            .filter(|m| m.is_online())
            .map(|m| m.guid)
            .collect()
    }

    #[must_use]
    pub fn unique_account_count(&self) -> usize {
        self.members
            .values()
            .map(|m| m.account_id)
            .collect::<HashSet<_>>()
            .len()
    }

    pub fn append_event_log(
        &mut self,
        event_type: GuildEventLogType,
        player_guid1: ObjectGuid,
        player_guid2: ObjectGuid,
        new_rank: GuildRankId,
        timestamp: u64,
    ) -> GuildEventLogEntry {
        let entry = GuildEventLogEntry {
            log_guid: self.next_event_log_guid,
            event_type,
            player_guid1,
            player_guid2,
            new_rank,
            timestamp,
        };
        self.next_event_log_guid = self.next_event_log_guid.wrapping_add(1).max(1);
        if self.event_log.len() >= GUILD_EVENTLOG_MAX_RECORDS {
            self.event_log.pop_front();
        }
        self.event_log.push_back(entry.clone());
        entry
    }

    fn allocate_rank_id(&self) -> Option<GuildRankId> {
        for candidate in 0..=u8::try_from(GUILD_RANKS_MAX_COUNT).ok()? {
            if !self.ranks.iter().any(|r| r.rank_id == candidate) {
                return Some(candidate);
            }
        }
        None
    }

    fn reindex_rank_orders(&mut self) {
        self.ranks.sort_by_key(|r| r.rank_order);
        for (idx, rank) in self.ranks.iter_mut().enumerate() {
            rank.rank_order = idx as GuildRankOrder;
        }
    }
}

/// Default 5 guild ranks matching C++ `Guild::_CreateDefaultGuildRanks`.
#[must_use]
pub fn default_guild_ranks_like_cpp() -> Vec<GuildRankInfo> {
    let gm_tabs = [GuildBankTabRight {
        flags: bank_rights::FULL,
        withdraw_item_limit: GUILD_WITHDRAW_SLOT_UNLIMITED,
    }; GUILD_BANK_MAX_TABS];
    let default_tabs = [GuildBankTabRight::default(); GUILD_BANK_MAX_TABS];
    let base_chat = rank_rights::GCHAT_LISTEN | rank_rights::GCHAT_SPEAK;
    let officer_rights = base_chat
        | rank_rights::OFFCHAT_LISTEN
        | rank_rights::OFFCHAT_SPEAK
        | rank_rights::INVITE
        | rank_rights::REMOVE
        | rank_rights::PROMOTE
        | rank_rights::DEMOTE
        | rank_rights::SET_MOTD
        | rank_rights::EDIT_PUBLIC_NOTE
        | rank_rights::VIEW_OFF_NOTE
        | rank_rights::EDIT_OFF_NOTE
        | rank_rights::MODIFY_GUILD_INFO
        | rank_rights::CREATE_GUILD_EVENT;

    vec![
        GuildRankInfo {
            rank_id: 0,
            rank_order: 0,
            name: "Guild Master".to_owned(),
            rights: rank_rights::ALL,
            bank_money_per_day: GUILD_WITHDRAW_MONEY_UNLIMITED,
            tab_rights: gm_tabs,
        },
        GuildRankInfo {
            rank_id: 1,
            rank_order: 1,
            name: "Officer".to_owned(),
            rights: officer_rights,
            bank_money_per_day: 0,
            tab_rights: default_tabs,
        },
        GuildRankInfo {
            rank_id: 2,
            rank_order: 2,
            name: "Veteran".to_owned(),
            rights: base_chat,
            bank_money_per_day: 0,
            tab_rights: default_tabs,
        },
        GuildRankInfo {
            rank_id: 3,
            rank_order: 3,
            name: "Member".to_owned(),
            rights: base_chat,
            bank_money_per_day: 0,
            tab_rights: default_tabs,
        },
        GuildRankInfo {
            rank_id: 4,
            rank_order: 4,
            name: "Initiate".to_owned(),
            rights: base_chat,
            bank_money_per_day: 0,
            tab_rights: default_tabs,
        },
    ]
}

fn member_from_seed(seed: GuildMemberSeed, rank_id: GuildRankId) -> GuildMember {
    GuildMember {
        guid: seed.guid,
        account_id: seed.account_id,
        name: seed.name,
        rank_id,
        level: seed.level,
        class_id: seed.class_id,
        race_id: seed.race_id,
        gender: seed.gender,
        area_id: seed.area_id,
        flags: if seed.online {
            member_flags::ONLINE
        } else {
            member_flags::NONE
        },
        public_note: String::new(),
        officer_note: String::new(),
        logout_time: seed.now_unix,
        achievement_points: 0,
        bank_withdraw_money: 0,
        bank_withdraw_tab_slots: [0; GUILD_BANK_MAX_TABS],
    }
}

/// Process-wide atomic guild registry (`GuildMgr` equivalent).
pub struct GuildRegistry {
    next_guild_id: AtomicU64,
    next_fallback_item_guid: AtomicI64,
    item_guid_generator: OnceLock<Arc<ObjectGuidGenerator>>,
    transition_lock: Mutex<()>,
    guilds: DashMap<GuildId, Guild>,
    player_guild: DashMap<ObjectGuid, GuildId>,
    name_index: DashMap<String, GuildId>,
    guild_invites: DashMap<ObjectGuid, PendingGuildInvite>,
    guild_petitions: DashMap<ObjectGuid, GuildPetition>,
}

impl Default for GuildRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for GuildRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuildRegistry")
            .field("next_guild_id", &self.next_guild_id)
            .field("next_fallback_item_guid", &self.next_fallback_item_guid)
            .field(
                "has_item_guid_generator",
                &self.item_guid_generator.get().is_some(),
            )
            .field("guilds", &self.guilds)
            .field("player_guild", &self.player_guild)
            .field("name_index", &self.name_index)
            .field("guild_invites", &self.guild_invites)
            .field("guild_petitions", &self.guild_petitions)
            .finish()
    }
}

impl GuildRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_guild_id: AtomicU64::new(1),
            next_fallback_item_guid: AtomicI64::new(1),
            item_guid_generator: OnceLock::new(),
            transition_lock: Mutex::new(()),
            guilds: DashMap::new(),
            player_guild: DashMap::new(),
            name_index: DashMap::new(),
            guild_invites: DashMap::new(),
            guild_petitions: DashMap::new(),
        }
    }

    pub(super) fn lock_transition(&self) -> MutexGuard<'_, ()> {
        self.transition_lock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Install the process-wide DB-seeded `HighGuid::Item` GUID generator
    /// (`ObjectMgr::GetGenerator<HighGuid::Item>`) for guild bank split items.
    pub fn set_item_guid_generator_like_cpp(&self, generator: Arc<ObjectGuidGenerator>) {
        assert_eq!(
            generator.high_guid(),
            HighGuid::Item,
            "guild bank item GUID allocator must use HighGuid::Item"
        );
        let _ = self.item_guid_generator.set(generator);
    }

    pub(super) fn advance_fallback_item_guid_like_cpp(&self, item_guid: ObjectGuid) {
        let next = item_guid.counter().saturating_add(1).max(1);
        self.next_fallback_item_guid
            .fetch_max(next, Ordering::AcqRel);
    }

    /// Allocate a fresh item `ObjectGuid` for guild bank stack splits using the
    /// DB-seeded `ObjectGuidGenerator` when installed, or the hydrated high-water
    /// fallback counter otherwise.
    #[must_use]
    pub fn allocate_bank_item_guid_like_cpp(&self, realm_id: u16) -> ObjectGuid {
        let counter = if let Some(generator) = self.item_guid_generator.get() {
            generator.generate()
        } else {
            self.next_fallback_item_guid
                .fetch_add(1, Ordering::AcqRel)
                .max(1)
        };
        ObjectGuid::create_item(realm_id, counter)
    }

    #[must_use]
    pub fn guild_count(&self) -> usize {
        self.guilds.len()
    }

    #[must_use]
    pub fn get_by_id(&self, guild_id: GuildId) -> Option<Guild> {
        self.guilds.get(&guild_id).map(|g| g.clone())
    }

    #[must_use]
    pub fn guild_id_for_player(&self, player_guid: &ObjectGuid) -> Option<GuildId> {
        self.player_guild.get(player_guid).map(|g| *g)
    }

    #[must_use]
    pub fn get_by_player(&self, player_guid: &ObjectGuid) -> Option<Guild> {
        let guild_id = self.guild_id_for_player(player_guid)?;
        self.get_by_id(guild_id)
    }

    #[must_use]
    pub fn get_by_name(&self, name: &str) -> Option<Guild> {
        let guild_id = *self.name_index.get(&name.to_ascii_lowercase())?;
        self.get_by_id(guild_id)
    }

    #[must_use]
    pub fn pending_invite_for(&self, player_guid: &ObjectGuid) -> Option<PendingGuildInvite> {
        self.guild_invites.get(player_guid).map(|i| i.clone())
    }

    /// Insert a guild loaded from MariaDB at startup, advancing `next_guild_id`.
    pub fn insert_loaded_guild(&self, guild: Guild) {
        let _transition = self.lock_transition();
        let next_needed = guild.id.saturating_add(1);
        self.next_guild_id.fetch_max(next_needed, Ordering::AcqRel);
        for tab in &guild.bank_tabs {
            for item in tab.slots.values() {
                self.advance_fallback_item_guid_like_cpp(item.item_guid);
            }
        }
        let key = guild.name.to_ascii_lowercase();
        self.name_index.insert(key, guild.id);
        for member_guid in guild.members.keys() {
            self.player_guild.insert(*member_guid, guild.id);
        }
        self.guilds.insert(guild.id, guild);
    }

    /// Reserve the next monotonic guild id without mutating registry indexes yet
    /// (used for COMMIT-fenced guild creation on petition turn-in).
    #[must_use]
    pub fn allocate_guild_id_like_cpp(&self) -> GuildId {
        self.next_guild_id.fetch_add(1, Ordering::AcqRel).max(1)
    }

    /// Create a new guild with C++ 3.4.3 default ranks (`Guild::Create`).
    pub fn create_guild(
        &self,
        name: &str,
        leader: GuildMemberSeed,
        created_date: u64,
    ) -> Result<Guild, GuildOpError> {
        let guild_id = self.allocate_guild_id_like_cpp();
        self.create_guild_with_id_like_cpp(guild_id, name, leader, created_date)
    }

    /// Create a new guild using a pre-allocated `guild_id` after COMMIT succeeds.
    pub fn create_guild_with_id_like_cpp(
        &self,
        guild_id: GuildId,
        name: &str,
        leader: GuildMemberSeed,
        created_date: u64,
    ) -> Result<Guild, GuildOpError> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed.len() > GUILD_NAME_MAX_BYTES {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameInvalid,
                trimmed,
            ));
        }
        let _transition = self.lock_transition();
        if self.player_guild.contains_key(&leader.guid) {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::AlreadyInGuild,
                "",
            ));
        }
        let lower = trimmed.to_ascii_lowercase();
        if self.name_index.contains_key(&lower) {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameExistsS,
                trimmed,
            ));
        }
        self.next_guild_id
            .fetch_max(guild_id.saturating_add(1), Ordering::AcqRel);
        let guild =
            Guild::new_with_default_ranks(guild_id, trimmed.to_owned(), leader, created_date);
        self.name_index.insert(lower, guild_id);
        self.player_guild.insert(guild.leader_guid, guild_id);
        self.guild_invites.remove(&guild.leader_guid);
        self.guilds.insert(guild_id, guild.clone());
        Ok(guild)
    }

    /// Issue a pending guild invite (`Guild::HandleInviteMember`).
    pub fn invite_member(
        &self,
        inviter_guid: ObjectGuid,
        target_guid: ObjectGuid,
        target_name: &str,
        target_same_faction: bool,
        now_unix: u64,
    ) -> Result<PendingGuildInvite, GuildOpError> {
        let _transition = self.lock_transition();
        let Some(guild_id) = self.guild_id_for_player(&inviter_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::InvitePlayer,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        if !target_same_faction {
            return Err(GuildOpError::new(
                GuildCommandType::InvitePlayer,
                GuildCommandError::NotAllied,
                target_name,
            ));
        }
        if self.player_guild.contains_key(&target_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::InvitePlayer,
                GuildCommandError::AlreadyInGuildS,
                target_name,
            ));
        }
        if self.guild_invites.contains_key(&target_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::InvitePlayer,
                GuildCommandError::AlreadyInvitedToGuildS,
                target_name,
            ));
        }

        let invite = {
            let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
                GuildOpError::new(
                    GuildCommandType::InvitePlayer,
                    GuildCommandError::PlayerNotInGuild,
                    "",
                )
            })?;
            if !guild.has_rank_right(&inviter_guid, rank_rights::INVITE) {
                return Err(GuildOpError::new(
                    GuildCommandType::InvitePlayer,
                    GuildCommandError::PermissionsOrLeaderLeave,
                    "",
                ));
            }
            let inviter_name = guild
                .member(&inviter_guid)
                .map(|m| m.name.clone())
                .unwrap_or_default();
            guild.append_event_log(
                GuildEventLogType::InvitePlayer,
                inviter_guid,
                target_guid,
                0,
                now_unix,
            );
            PendingGuildInvite {
                guild_id,
                guild_name: guild.name.clone(),
                inviter_guid,
                inviter_name,
                target_guid,
            }
        };
        self.guild_invites.insert(target_guid, invite.clone());
        Ok(invite)
    }

    /// Accept the target's pending guild invitation (`Guild::HandleAcceptMember`).
    pub fn accept_invite(
        &self,
        member_seed: GuildMemberSeed,
    ) -> Result<(GuildId, GuildMember, Vec<ObjectGuid>), GuildOpError> {
        let _transition = self.lock_transition();
        let target_guid = member_seed.guid;
        if self.player_guild.contains_key(&target_guid) {
            self.guild_invites.remove(&target_guid);
            return Err(GuildOpError::new(
                GuildCommandType::InvitePlayer,
                GuildCommandError::AlreadyInGuild,
                "",
            ));
        }
        let Some((_, invite)) = self.guild_invites.remove(&target_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::InvitePlayer,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let Some(mut guild) = self.guilds.get_mut(&invite.guild_id) else {
            return Err(GuildOpError::new(
                GuildCommandType::InvitePlayer,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let rank_id = guild.lowest_rank_id();
        let now_unix = member_seed.now_unix;
        let member = member_from_seed(member_seed, rank_id);
        guild.members.insert(target_guid, member.clone());
        guild.append_event_log(
            GuildEventLogType::JoinGuild,
            target_guid,
            ObjectGuid::EMPTY,
            rank_id,
            now_unix,
        );
        let recipients = guild.member_guids();
        drop(guild);
        self.player_guild.insert(target_guid, invite.guild_id);
        Ok((invite.guild_id, member, recipients))
    }

    /// Decline or clear a pending guild invitation (`HandleGuildDeclineInvitation`).
    pub fn decline_invite(&self, target_guid: &ObjectGuid) -> Option<PendingGuildInvite> {
        let _transition = self.lock_transition();
        self.guild_invites.remove(target_guid).map(|(_, inv)| inv)
    }

    #[allow(dead_code)]
    fn remove_guild_internal(&self, guild_id: GuildId) -> (String, Vec<ObjectGuid>) {
        let transition = self.lock_transition();
        self.remove_guild_internal_unlocked(&transition, guild_id)
    }

    pub(super) fn remove_guild_internal_unlocked(
        &self,
        _transition: &MutexGuard<'_, ()>,
        guild_id: GuildId,
    ) -> (String, Vec<ObjectGuid>) {
        let Some((_, guild)) = self.guilds.remove(&guild_id) else {
            return (String::new(), Vec::new());
        };
        self.name_index.remove(&guild.name.to_ascii_lowercase());
        let members = guild.member_guids();
        for guid in &members {
            self.player_guild.remove(guid);
        }
        self.guild_invites.retain(|_, inv| inv.guild_id != guild_id);
        (guild.name, members)
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(test)]
mod tests;
