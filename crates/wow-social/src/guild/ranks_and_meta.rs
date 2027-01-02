// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use wow_core::ObjectGuid;

use super::*;

impl GuildRegistry {
    /// Update guild MOTD (`Guild::HandleSetMOTD`).
    pub fn update_motd(
        &self,
        actor_guid: ObjectGuid,
        motd: &str,
    ) -> Result<(GuildId, String, Vec<ObjectGuid>), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::EditMotd,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::EditMotd,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.has_rank_right(&actor_guid, rank_rights::SET_MOTD) {
            return Err(GuildOpError::new(
                GuildCommandType::EditMotd,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let truncated = truncate_utf8(motd, GUILD_MOTD_MAX_BYTES).to_owned();
        guild.motd = truncated.clone();
        Ok((guild_id, truncated, guild.member_guids()))
    }

    /// Update guild info text (`Guild::HandleSetInfo`).
    pub fn update_info_text(
        &self,
        actor_guid: ObjectGuid,
        info_text: &str,
    ) -> Result<(GuildId, String), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::EditPublicNote,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::EditPublicNote,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.has_rank_right(&actor_guid, rank_rights::MODIFY_GUILD_INFO) {
            return Err(GuildOpError::new(
                GuildCommandType::EditPublicNote,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let truncated = truncate_utf8(info_text, GUILD_INFO_MAX_BYTES).to_owned();
        guild.info_text = truncated.clone();
        Ok((guild_id, truncated))
    }

    /// Update public or officer note for a guild member (`Guild::HandleSetMemberNote`).
    pub fn set_member_note(
        &self,
        actor_guid: ObjectGuid,
        target_guid: ObjectGuid,
        note: &str,
        is_public: bool,
    ) -> Result<(GuildId, String, Vec<ObjectGuid>), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::EditPublicNote,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::EditPublicNote,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        let required_right = if is_public {
            rank_rights::EDIT_PUBLIC_NOTE
        } else {
            rank_rights::EDIT_OFF_NOTE
        };
        if !guild.has_rank_right(&actor_guid, required_right) {
            return Err(GuildOpError::new(
                GuildCommandType::EditPublicNote,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let truncated = truncate_utf8(note, GUILD_NOTE_MAX_BYTES).to_owned();
        let Some(member) = guild.members.get_mut(&target_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::EditPublicNote,
                GuildCommandError::PlayerNotInGuildS,
                "",
            ));
        };
        if is_public {
            member.public_note = truncated.clone();
        } else {
            member.officer_note = truncated.clone();
        }
        let recipients = if is_public {
            guild.member_guids()
        } else {
            guild
                .members
                .keys()
                .copied()
                .filter(|g| guild.has_rank_right(g, rank_rights::VIEW_OFF_NOTE))
                .collect()
        };
        Ok((guild_id, truncated, recipients))
    }

    /// Add a new guild rank (`Guild::HandleAddNewRank`, leader-only, max 10).
    pub fn add_rank(
        &self,
        actor_guid: ObjectGuid,
        name: &str,
    ) -> Result<(GuildId, GuildRankInfo, Vec<ObjectGuid>), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.is_leader(&actor_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        if guild.ranks.len() >= GUILD_RANKS_MAX_COUNT {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RanksLocked,
                "",
            ));
        }
        let trimmed = truncate_utf8(name.trim(), GUILD_RANK_NAME_MAX_BYTES).to_owned();
        if trimmed.is_empty() {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::NameInvalid,
                "",
            ));
        }
        let Some(rank_id) = guild.allocate_rank_id() else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RanksLocked,
                "",
            ));
        };
        let rank_order = guild.ranks.len() as GuildRankOrder;
        let rank = GuildRankInfo {
            rank_id,
            rank_order,
            name: trimmed,
            rights: rank_rights::GCHAT_LISTEN | rank_rights::GCHAT_SPEAK,
            bank_money_per_day: 0,
            tab_rights: [GuildBankTabRight::default(); GUILD_BANK_MAX_TABS],
        };
        guild.ranks.push(rank.clone());
        Ok((guild_id, rank, guild.member_guids()))
    }

    /// Delete an unused guild rank (`Guild::HandleDeleteRank`, leader-only, min 2).
    pub fn delete_rank(
        &self,
        actor_guid: ObjectGuid,
        rank_order: GuildRankOrder,
    ) -> Result<(GuildId, GuildRankId, Vec<ObjectGuid>), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.is_leader(&actor_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        if rank_order == 0 || guild.ranks.len() <= GUILD_RANKS_MIN_COUNT {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RanksLocked,
                "",
            ));
        }
        let Some(rank_id) = guild.rank_by_order(rank_order).map(|r| r.rank_id) else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RanksLocked,
                "",
            ));
        };
        if guild.members.values().any(|m| m.rank_id == rank_id) {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RankInUse,
                "",
            ));
        }
        guild.ranks.retain(|r| r.rank_id != rank_id);
        guild.reindex_rank_orders();
        Ok((guild_id, rank_id, guild.member_guids()))
    }

    /// Shift a rank up or down in rank order (`Guild::HandleShiftRank`).
    pub fn shift_rank(
        &self,
        actor_guid: ObjectGuid,
        rank_order: GuildRankOrder,
        shift_up: bool,
    ) -> Result<(GuildId, Vec<GuildRankInfo>, Vec<ObjectGuid>), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.is_leader(&actor_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let idx = usize::from(rank_order);
        if idx == 0 || idx >= guild.ranks.len() {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RanksLocked,
                "",
            ));
        }
        let other = if shift_up {
            if idx <= 1 {
                return Err(GuildOpError::new(
                    GuildCommandType::ChangeRank,
                    GuildCommandError::RanksLocked,
                    "",
                ));
            }
            idx - 1
        } else {
            if idx + 1 >= guild.ranks.len() {
                return Err(GuildOpError::new(
                    GuildCommandType::ChangeRank,
                    GuildCommandError::RanksLocked,
                    "",
                ));
            }
            idx + 1
        };
        guild.ranks.swap(idx, other);
        for (order, rank) in guild.ranks.iter_mut().enumerate() {
            rank.rank_order = order as GuildRankOrder;
        }
        Ok((guild_id, guild.ranks.clone(), guild.member_guids()))
    }

    /// Update a rank's name, rights, gold limit, and bank tab rights (`Guild::HandleSetRankInfo`).
    #[allow(clippy::too_many_arguments)]
    pub fn set_rank_permissions(
        &self,
        actor_guid: ObjectGuid,
        rank_id: GuildRankId,
        name: &str,
        rights: u32,
        bank_money_per_day: u32,
        tab_rights: [GuildBankTabRight; GUILD_BANK_MAX_TABS],
    ) -> Result<(GuildId, GuildRankInfo, Vec<ObjectGuid>), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.is_leader(&actor_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let Some(rank) = guild.ranks.iter_mut().find(|r| r.rank_id == rank_id) else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RanksLocked,
                "",
            ));
        };
        let trimmed = truncate_utf8(name.trim(), GUILD_RANK_NAME_MAX_BYTES);
        if !trimmed.is_empty() {
            rank.name = trimmed.to_owned();
        }
        if rank.rank_id == GUILD_RANK_GUILD_MASTER {
            rank.rights = rank_rights::ALL;
            rank.bank_money_per_day = GUILD_WITHDRAW_MONEY_UNLIMITED;
        } else {
            rank.rights = rights;
            rank.bank_money_per_day = bank_money_per_day;
            rank.tab_rights = tab_rights;
        }
        let updated = rank.clone();
        Ok((guild_id, updated, guild.member_guids()))
    }

    /// Update guild emblem (`Guild::HandleSetEmblem`).
    pub fn set_emblem(
        &self,
        actor_guid: ObjectGuid,
        emblem: GuildEmblemInfo,
    ) -> Result<(GuildId, Vec<ObjectGuid>), GuildEmblemError> {
        if !emblem.is_valid() {
            return Err(GuildEmblemError::InvalidTabardColors);
        }
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildEmblemError::NoGuild);
        };
        let mut guild = self
            .guilds
            .get_mut(&guild_id)
            .ok_or(GuildEmblemError::NoGuild)?;
        if !guild.is_leader(&actor_guid) {
            return Err(GuildEmblemError::NotGuildMaster);
        }
        guild.emblem = emblem;
        Ok((guild_id, guild.member_guids()))
    }

    /// Rename a guild by current name (`cs_guild.cpp:HandleGuildRenameCommand`).
    pub fn rename_guild_by_name_like_cpp(
        &self,
        old_name: &str,
        new_name: &str,
    ) -> Result<GuildId, GuildOpError> {
        let trimmed_new = new_name.trim();
        if trimmed_new.is_empty() || trimmed_new.len() > GUILD_NAME_MAX_BYTES {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameInvalid,
                trimmed_new,
            ));
        }
        let _transition = self.lock_transition();
        let old_key = old_name.trim().to_ascii_lowercase();
        let new_key = trimmed_new.to_ascii_lowercase();
        let Some(guild_id) = self.name_index.get(&old_key).map(|e| *e.value()) else {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::PlayerNotInGuild,
                old_name,
            ));
        };
        if old_key != new_key && self.name_index.contains_key(&new_key) {
            return Err(GuildOpError::new(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameExistsS,
                trimmed_new,
            ));
        }
        if let Some(mut guild) = self.guilds.get_mut(&guild_id) {
            guild.name = trimmed_new.to_owned();
        }
        if old_key != new_key {
            self.name_index.remove(&old_key);
            self.name_index.insert(new_key, guild_id);
        }
        Ok(guild_id)
    }

    /// Look up a guild ID by case-insensitive guild name.
    #[must_use]
    pub fn guild_id_by_name_like_cpp(&self, name: &str) -> Option<GuildId> {
        self.name_index
            .get(&name.trim().to_ascii_lowercase())
            .map(|e| *e.value())
    }
}
