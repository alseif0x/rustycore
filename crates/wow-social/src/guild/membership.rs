// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use wow_core::ObjectGuid;

use super::*;

impl GuildRegistry {
    /// Member voluntarily leaves the guild (`Guild::HandleLeaveMember`).
    /// Disbands the guild when the Guild Master is the sole remaining member.
    pub fn leave_guild(
        &self,
        player_guid: ObjectGuid,
        now_unix: u64,
    ) -> Result<GuildLeaveOutcome, GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&player_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::LeaveGuild,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };

        let should_disband = {
            let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
                GuildOpError::new(
                    GuildCommandType::LeaveGuild,
                    GuildCommandError::PlayerNotInGuild,
                    "",
                )
            })?;
            if guild.is_leader(&player_guid) {
                if guild.members.len() > 1 {
                    return Err(GuildOpError::new(
                        GuildCommandType::LeaveGuild,
                        GuildCommandError::PermissionsOrLeaderLeave,
                        "",
                    ));
                }
                true
            } else {
                let leaver_name = guild
                    .members
                    .remove(&player_guid)
                    .map(|m| m.name)
                    .unwrap_or_default();
                guild.append_event_log(
                    GuildEventLogType::LeaveGuild,
                    player_guid,
                    ObjectGuid::EMPTY,
                    0,
                    now_unix,
                );
                let remaining_members = guild.member_guids();
                let guild_name = guild.name.clone();
                drop(guild);
                self.player_guild.remove(&player_guid);
                return Ok(GuildLeaveOutcome::Left {
                    guild_id,
                    guild_name,
                    leaver_name,
                    remaining_members,
                });
            }
        };

        if should_disband {
            let (guild_name, former_members) = self.remove_guild_internal(guild_id);
            return Ok(GuildLeaveOutcome::Disbanded {
                guild_id,
                guild_name,
                former_members,
            });
        }
        unreachable!("handled in branch above")
    }

    /// Officer removes a lower-ranked member (`Guild::HandleRemoveMember`).
    pub fn remove_member(
        &self,
        actor_guid: ObjectGuid,
        target_guid: ObjectGuid,
        now_unix: u64,
    ) -> Result<(GuildId, String, String, Vec<ObjectGuid>), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::RemovePlayer,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::RemovePlayer,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.has_rank_right(&actor_guid, rank_rights::REMOVE) {
            return Err(GuildOpError::new(
                GuildCommandType::RemovePlayer,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let Some(target) = guild.member(&target_guid).cloned() else {
            return Err(GuildOpError::new(
                GuildCommandType::RemovePlayer,
                GuildCommandError::PlayerNotInGuildS,
                "",
            ));
        };
        if guild.is_leader(&target_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::RemovePlayer,
                GuildCommandError::PermissionsOrLeaderLeave,
                &target.name,
            ));
        }
        let Some(actor) = guild.member(&actor_guid).cloned() else {
            return Err(GuildOpError::new(
                GuildCommandType::RemovePlayer,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let actor_order = guild
            .rank_by_id(actor.rank_id)
            .map_or(u8::MAX, |r| r.rank_order);
        let target_order = guild.rank_by_id(target.rank_id).map_or(0, |r| r.rank_order);
        if target_order <= actor_order {
            return Err(GuildOpError::new(
                GuildCommandType::RemovePlayer,
                GuildCommandError::RankTooHighS,
                &target.name,
            ));
        }

        let recipients = guild.member_guids();
        guild.members.remove(&target_guid);
        guild.append_event_log(
            GuildEventLogType::UninvitePlayer,
            actor_guid,
            target_guid,
            0,
            now_unix,
        );
        drop(guild);
        self.player_guild.remove(&target_guid);
        Ok((guild_id, actor.name, target.name, recipients))
    }

    /// Promote (`promote == true`) or demote (`promote == false`) a member by one rank order.
    pub fn change_member_rank_step(
        &self,
        actor_guid: ObjectGuid,
        target_guid: ObjectGuid,
        promote: bool,
        now_unix: u64,
    ) -> Result<GuildRankChangeOutcome, GuildOpError> {
        let command = if promote {
            GuildCommandType::PromotePlayer
        } else {
            GuildCommandType::DemotePlayer
        };
        let required_right = if promote {
            rank_rights::PROMOTE
        } else {
            rank_rights::DEMOTE
        };
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                command,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self
            .guilds
            .get_mut(&guild_id)
            .ok_or_else(|| GuildOpError::new(command, GuildCommandError::PlayerNotInGuild, ""))?;
        if !guild.has_rank_right(&actor_guid, required_right) {
            return Err(GuildOpError::new(
                command,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let Some(actor) = guild.member(&actor_guid).cloned() else {
            return Err(GuildOpError::new(
                command,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let Some(target) = guild.member(&target_guid).cloned() else {
            return Err(GuildOpError::new(
                command,
                GuildCommandError::PlayerNotInGuildS,
                "",
            ));
        };
        let actor_order = guild
            .rank_by_id(actor.rank_id)
            .map_or(u8::MAX, |r| r.rank_order);
        let target_order = guild.rank_by_id(target.rank_id).map_or(0, |r| r.rank_order);
        if actor_guid == target_guid || target_order <= actor_order {
            return Err(GuildOpError::new(
                command,
                GuildCommandError::RankTooHighS,
                &target.name,
            ));
        }
        let new_order = if promote {
            if target_order <= actor_order.saturating_add(1) {
                return Err(GuildOpError::new(
                    command,
                    GuildCommandError::RankTooHighS,
                    &target.name,
                ));
            }
            target_order - 1
        } else {
            let max_order = guild.ranks.len().saturating_sub(1) as u8;
            if target_order >= max_order {
                return Err(GuildOpError::new(
                    command,
                    GuildCommandError::RankTooLowS,
                    &target.name,
                ));
            }
            target_order + 1
        };
        let Some(new_rank_id) = guild.rank_by_order(new_order).map(|r| r.rank_id) else {
            return Err(GuildOpError::new(
                command,
                GuildCommandError::Internal,
                &target.name,
            ));
        };
        if let Some(m) = guild.members.get_mut(&target_guid) {
            m.rank_id = new_rank_id;
        }
        guild.append_event_log(
            if promote {
                GuildEventLogType::PromotePlayer
            } else {
                GuildEventLogType::DemotePlayer
            },
            actor_guid,
            target_guid,
            new_rank_id,
            now_unix,
        );
        Ok(GuildRankChangeOutcome {
            guild_id,
            actor_guid,
            target_guid,
            target_name: target.name,
            new_rank_id,
            promoted: promote,
            member_guids: guild.member_guids(),
        })
    }

    /// Assign an explicit rank order (`CMSG_GUILD_ASSIGN_MEMBER_RANK`).
    pub fn assign_member_rank(
        &self,
        actor_guid: ObjectGuid,
        target_guid: ObjectGuid,
        new_rank_order: GuildRankOrder,
        now_unix: u64,
    ) -> Result<GuildRankChangeOutcome, GuildOpError> {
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
        let Some(actor) = guild.member(&actor_guid).cloned() else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let Some(target) = guild.member(&target_guid).cloned() else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PlayerNotInGuildS,
                "",
            ));
        };
        let actor_order = guild
            .rank_by_id(actor.rank_id)
            .map_or(u8::MAX, |r| r.rank_order);
        let current_order = guild.rank_by_id(target.rank_id).map_or(0, |r| r.rank_order);
        let promoted = new_rank_order < current_order;
        let required_right = if promoted {
            rank_rights::PROMOTE
        } else {
            rank_rights::DEMOTE
        };
        if !guild.has_rank_right(&actor_guid, required_right) {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        if actor_guid == target_guid
            || current_order <= actor_order
            || new_rank_order <= actor_order
            || new_rank_order == 0
        {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RankTooHighS,
                &target.name,
            ));
        }
        let Some(new_rank_id) = guild.rank_by_order(new_rank_order).map(|r| r.rank_id) else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeRank,
                GuildCommandError::RankTooLowS,
                &target.name,
            ));
        };
        if let Some(m) = guild.members.get_mut(&target_guid) {
            m.rank_id = new_rank_id;
        }
        guild.append_event_log(
            if promoted {
                GuildEventLogType::PromotePlayer
            } else {
                GuildEventLogType::DemotePlayer
            },
            actor_guid,
            target_guid,
            new_rank_id,
            now_unix,
        );
        Ok(GuildRankChangeOutcome {
            guild_id,
            actor_guid,
            target_guid,
            target_name: target.name,
            new_rank_id,
            promoted,
            member_guids: guild.member_guids(),
        })
    }

    /// Transfer guild leadership by target member name (`Guild::HandleSetLeader`).
    pub fn set_guild_master(
        &self,
        actor_guid: ObjectGuid,
        new_master_name: &str,
    ) -> Result<GuildLeaderTransferOutcome, GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeLeader,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let mut guild = self.guilds.get_mut(&guild_id).ok_or_else(|| {
            GuildOpError::new(
                GuildCommandType::ChangeLeader,
                GuildCommandError::PlayerNotInGuild,
                "",
            )
        })?;
        if !guild.is_leader(&actor_guid) {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeLeader,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let Some(target) = guild
            .members
            .values()
            .find(|m| m.name.eq_ignore_ascii_case(new_master_name))
            .cloned()
        else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeLeader,
                GuildCommandError::PlayerNotInGuildS,
                new_master_name,
            ));
        };
        if target.guid == actor_guid {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeLeader,
                GuildCommandError::PermissionsOrLeaderLeave,
                &target.name,
            ));
        }
        let old_leader_name = guild
            .member(&actor_guid)
            .map(|m| m.name.clone())
            .unwrap_or_default();
        // C++ `Guild::_SetLeader`: old leader moves to rank order 1 (Officer), new leader gets GuildMaster (0).
        let old_leader_new_rank = guild
            .rank_by_order(1)
            .map_or_else(|| guild.lowest_rank_id(), |r| r.rank_id);
        guild.leader_guid = target.guid;
        if let Some(old) = guild.members.get_mut(&actor_guid) {
            old.rank_id = old_leader_new_rank;
        }
        if let Some(new_m) = guild.members.get_mut(&target.guid) {
            new_m.rank_id = GUILD_RANK_GUILD_MASTER;
        }
        Ok(GuildLeaderTransferOutcome {
            guild_id,
            old_leader_guid: actor_guid,
            old_leader_name,
            new_leader_guid: target.guid,
            new_leader_name: target.name,
            old_leader_new_rank,
            member_guids: guild.member_guids(),
        })
    }

    /// Disband the guild (`Guild::HandleDisband` — leader-only).
    pub fn disband_guild(
        &self,
        actor_guid: ObjectGuid,
    ) -> Result<(GuildId, String, Vec<ObjectGuid>), GuildOpError> {
        let Some(guild_id) = self.guild_id_for_player(&actor_guid) else {
            return Err(GuildOpError::new(
                GuildCommandType::LeaveGuild,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let is_leader = self
            .guilds
            .get(&guild_id)
            .is_some_and(|g| g.is_leader(&actor_guid));
        if !is_leader {
            return Err(GuildOpError::new(
                GuildCommandType::LeaveGuild,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let (name, members) = self.remove_guild_internal(guild_id);
        Ok((guild_id, name, members))
    }

    /// Update a member's online/offline status and level/area metadata.
    pub fn update_member_presence(
        &self,
        player_guid: ObjectGuid,
        online: bool,
        level: u8,
        area_id: u32,
        now_unix: u64,
    ) -> Option<(GuildId, String, Vec<ObjectGuid>)> {
        let guild_id = self.guild_id_for_player(&player_guid)?;
        let mut guild = self.guilds.get_mut(&guild_id)?;
        let member = guild.members.get_mut(&player_guid)?;
        if online {
            member.flags |= member_flags::ONLINE;
        } else {
            member.flags &= !member_flags::ONLINE;
            member.logout_time = now_unix;
        }
        member.level = level;
        member.area_id = area_id;
        let name = member.name.clone();
        let recipients = guild.online_member_guids();
        Some((guild_id, name, recipients))
    }
}
