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
        let transition = self.lock_transition();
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
            let (guild_name, former_members) =
                self.remove_guild_internal_unlocked(&transition, guild_id);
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
        let _transition = self.lock_transition();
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

    /// C++ `GUILD_MASTER_DETHRONE_INACTIVE_DAYS` (`Guild.h`, 90 days in seconds).
    pub const DETHRONE_INACTIVE_SECS: u64 = 90 * 86_400;

    /// Replace an inactive Guild Master (`Guild::HandleSetNewGuildMaster(session, "", true)`).
    ///
    /// Only a member at rank order 1 (the rank immediately below Guild Master)
    /// may self-promote, and only when the current leader has been offline for
    /// at least 90 days (`DETHRONE_INACTIVE_SECS`).
    pub fn replace_guild_master(
        &self,
        actor_guid: ObjectGuid,
        now_unix_secs: u64,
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
        let old_leader_guid = guild.leader_guid;
        let Some(actor) = guild.member(&actor_guid).cloned() else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeLeader,
                GuildCommandError::PlayerNotInGuild,
                "",
            ));
        };
        let actor_rank_order = guild
            .rank_by_id(actor.rank_id)
            .map(|r| r.rank_order)
            .unwrap_or(u8::MAX);
        let Some(old_leader) = guild.member(&old_leader_guid).cloned() else {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeLeader,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        };
        let inactive_secs = now_unix_secs.saturating_sub(old_leader.logout_time);
        if actor_rank_order != 1
            || old_leader.is_online()
            || inactive_secs < Self::DETHRONE_INACTIVE_SECS
        {
            return Err(GuildOpError::new(
                GuildCommandType::ChangeLeader,
                GuildCommandError::PermissionsOrLeaderLeave,
                "",
            ));
        }
        let old_leader_new_rank = guild
            .rank_by_order(1)
            .map_or_else(|| guild.lowest_rank_id(), |r| r.rank_id);
        guild.leader_guid = actor_guid;
        if let Some(old) = guild.members.get_mut(&old_leader_guid) {
            old.rank_id = old_leader_new_rank;
        }
        if let Some(new_m) = guild.members.get_mut(&actor_guid) {
            new_m.rank_id = GUILD_RANK_GUILD_MASTER;
        }
        Ok(GuildLeaderTransferOutcome {
            guild_id,
            old_leader_guid,
            old_leader_name: old_leader.name,
            new_leader_guid: actor_guid,
            new_leader_name: actor.name,
            old_leader_new_rank,
            member_guids: guild.member_guids(),
        })
    }

    /// Disband the guild (`Guild::HandleDisband` — leader-only).
    pub fn disband_guild(
        &self,
        actor_guid: ObjectGuid,
    ) -> Result<(GuildId, String, Vec<ObjectGuid>), GuildOpError> {
        let transition = self.lock_transition();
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
        let (name, members) = self.remove_guild_internal_unlocked(&transition, guild_id);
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

    /// Update a member's AFK/DND flags (`Guild.cpp:2311-2326`), preserving `ONLINE`/`MOBILE`.
    pub fn set_member_away_flags_like_cpp(
        &self,
        member_guid: ObjectGuid,
        is_afk: bool,
        is_dnd: bool,
    ) -> Option<u8> {
        let guild_id = self.guild_id_for_player(&member_guid)?;
        let mut guild = self.guilds.get_mut(&guild_id)?;
        let member = guild.members.get_mut(&member_guid)?;
        member.flags = (member.flags & !(member_flags::AFK | member_flags::DND))
            | if is_afk { member_flags::AFK } else { 0 }
            | if is_dnd { member_flags::DND } else { 0 };
        Some(member.flags)
    }
}

#[cfg(test)]
mod dethrone_tests {
    use super::*;

    fn test_seed(low: i64, name: &str, now_unix: u64) -> GuildMemberSeed {
        GuildMemberSeed {
            guid: ObjectGuid::create_player(0, low),
            account_id: low as u32,
            name: name.to_owned(),
            level: 80,
            class_id: 2,
            race_id: 1,
            gender: 0,
            area_id: 1519,
            online: true,
            now_unix,
        }
    }

    #[test]
    fn replace_guild_master_enforces_rank_order_1_and_90_day_inactivity() {
        let reg = GuildRegistry::new();
        let t0 = 1_700_000_000u64;
        let gm_seed = test_seed(1, "Uther", t0);
        let officer_seed = test_seed(2, "Tirion", t0);
        let initiate_seed = test_seed(3, "Novice", t0);
        let gm = gm_seed.guid;
        let officer = officer_seed.guid;
        let initiate = initiate_seed.guid;

        let guild = reg
            .create_guild("Silver Hand", gm_seed, t0)
            .expect("create");
        let guild_id = guild.id;
        reg.invite_member(gm, officer, "Tirion", true, t0).unwrap();
        reg.accept_invite(officer_seed).unwrap();
        reg.assign_member_rank(gm, officer, 1, t0).unwrap();
        reg.invite_member(gm, initiate, "Novice", true, t0).unwrap();
        reg.accept_invite(initiate_seed).unwrap();

        // GM still online -> rejected.
        assert!(
            reg.replace_guild_master(officer, t0 + GuildRegistry::DETHRONE_INACTIVE_SECS + 10)
                .is_err()
        );

        // GM logs out at t0.
        reg.update_member_presence(gm, false, 80, 1519, t0);
        // Only 89 days offline -> rejected.
        assert!(reg.replace_guild_master(officer, t0 + 89 * 86_400).is_err());
        // Initiate (rank order != 1) after 91 days -> rejected.
        assert!(
            reg.replace_guild_master(initiate, t0 + 91 * 86_400)
                .is_err()
        );

        // Officer (rank order == 1) after 90 days -> succeeds!
        let out = reg
            .replace_guild_master(officer, t0 + GuildRegistry::DETHRONE_INACTIVE_SECS)
            .expect("dethrone");
        assert_eq!(out.old_leader_guid, gm);
        assert_eq!(out.new_leader_guid, officer);
        assert_eq!(reg.get_by_id(guild_id).unwrap().leader_guid, officer);
    }

    #[test]
    fn set_member_away_flags_preserves_online_and_mobile() {
        let reg = GuildRegistry::new();
        let seed = test_seed(10, "Bolvar", 1_700_000_000);
        let gm = seed.guid;
        let guild = reg.create_guild("Stormwind", seed, 1_700_000_000).unwrap();
        let base = member_flags::ONLINE | member_flags::MOBILE;
        if let Some(mut g) = reg.guilds.get_mut(&guild.id) {
            g.members.get_mut(&gm).unwrap().flags = base;
        }
        let set = |g, afk, dnd| reg.set_member_away_flags_like_cpp(g, afk, dnd);
        assert_eq!(set(ObjectGuid::create_player(0, 99), true, false), None);
        assert_eq!(set(gm, true, false), Some(base | member_flags::AFK));
        assert_eq!(set(gm, false, true), Some(base | member_flags::DND));
        assert_eq!(set(gm, false, false), Some(base));
    }
}
