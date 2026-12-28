// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Core guild handler operations (`GuildHandler.cpp`, Part-2 Wave P2.1b / L27).
//!
//! Operates directly against the canonical [`wow_social::guild::GuildRegistry`]
//! installed in `SessionCore::directory.guild_registry` and publishes every
//! response/broadcast on `CONNECTION_TYPE_REALM` (`Opcodes.cpp`).

use tracing::warn;
use wow_core::{GameTime, ObjectGuid, pack_local_wow_time_from_unix_seconds_like_cpp};
use wow_packet::packets::guild::{
    GUILD_BANK_MAX_TABS_WIRE, GuildAssignMemberRank, GuildDemoteMember, GuildEventDisbanded,
    GuildEventLogEntryWire, GuildEventLogQueryResults, GuildEventMotd, GuildEventNewLeader,
    GuildEventPlayerJoined, GuildEventPlayerLeft, GuildGetRanks, GuildInfoData, GuildInfoRank,
    GuildInvite, GuildInviteByName, GuildOfficerRemoveMember, GuildPermissionsQueryResults,
    GuildPromoteMember, GuildRankData, GuildRankTabPermissionsWire, GuildRanks, GuildRoster,
    GuildRosterMemberData, GuildSendRankChange, GuildSetGuildMaster, QueryGuildInfo,
    QueryGuildInfoResponse,
};
use wow_packet::packets::misc::GuildCommandResult;
use wow_packet::{ClientPacket, ServerPacket, WorldPacket};
use wow_social::guild::{
    GUILD_BANK_MAX_TABS, GUILD_RANK_GUILD_MASTER, GuildCommandError, GuildCommandType,
    GuildLeaveOutcome, GuildMemberSeed, GuildOpError, rank_rights,
};
use wow_world_core::session::directory::{
    guild_invite_target_by_name_from_core_like_cpp, send_realm_packet_to_guids_from_core_like_cpp,
};
use wow_world_core::session::state::hub_support::player_team_for_race_cpp;

use crate::guild_handlers::GuildHandlerCxLikeCpp;
use crate::guild_persistence::latest_event_log_row_like_cpp;

impl GuildHandlerCxLikeCpp<'_> {
    pub(crate) fn send_guild_command_result(
        &self,
        cmd: GuildCommandType,
        err: GuildCommandError,
        name: &str,
    ) {
        self.hub
            .shared()
            .core
            .send_packet_realm(&GuildCommandResult {
                name: name.to_owned(),
                result: err as i32,
                command: cmd as i32,
            });
    }

    pub(crate) fn send_guild_op_error(&self, err: GuildOpError) {
        self.send_guild_command_result(err.command, err.error, &err.target_name);
    }

    pub(crate) fn broadcast_guild_realm_packet(
        &self,
        recipients: &[ObjectGuid],
        pkt: &impl ServerPacket,
    ) {
        let bytes = pkt.to_bytes();
        let core = self.hub.shared().core;
        if !send_realm_packet_to_guids_from_core_like_cpp(core, recipients, &bytes)
            && let Some(self_guid) = core.player_guid()
            && recipients.contains(&self_guid)
        {
            core.send_raw_packet_realm(&bytes);
        }
    }

    pub(crate) fn current_member_seed_like_cpp(&self, guid: ObjectGuid) -> GuildMemberSeed {
        let hub = self.hub.shared();
        let area_id = hub.player_zone_area_like_cpp().map_or(0, |(_, area)| area);
        GuildMemberSeed {
            guid,
            account_id: hub.core.account_id,
            name: hub.player_name_like_cpp().unwrap_or_default(),
            level: hub.player_level_like_cpp(),
            class_id: hub.player_class_like_cpp(),
            race_id: hub.player_race_like_cpp(),
            gender: hub.player_gender_like_cpp(),
            area_id,
            online: true,
            now_unix: GameTime::now().as_secs(),
        }
    }

    pub(crate) fn set_canonical_player_guild_id(&mut self, guild_id: u64) {
        let realm_id = self.hub.shared().core.realm_id();
        let update = self.hub.core.with_owned_player_mut_like_cpp(|player| {
            crate::guild::apply_player_in_guild_with_realm_like_cpp(player, realm_id, guild_id);
            player.values_update(false)
        });
        if let Some(update) = update {
            self.hub
                .shared()
                .core
                .send_player_values_update_like_cpp(&update);
        }
    }

    /// `CMSG_QUERY_GUILD_INFO` (`GuildHandler.cpp:HandleGuildQueryOpcode`, `STATUS_AUTHED`).
    pub async fn handle_query_guild_info(&mut self, mut pkt: WorldPacket) {
        let req = match QueryGuildInfo::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "QueryGuildInfo parse failed: {error}"
                );
                return;
            }
        };
        let core = self.hub.shared().core;
        let vrealm = core.virtual_realm_address();
        let realm_id = core.realm_id();
        let guild_id = req.guild_guid.counter() as u64;
        let info = core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_by_id(guild_id))
            .map(|guild| GuildInfoData {
                guild_guid: guild.guid(realm_id),
                virtual_realm_address: vrealm,
                guild_name: guild.name.clone(),
                ranks: guild
                    .ranks
                    .iter()
                    .map(|r| GuildInfoRank {
                        rank_id: u32::from(r.rank_id),
                        rank_order: u32::from(r.rank_order),
                        rank_name: r.name.clone(),
                    })
                    .collect(),
                emblem_style: guild.emblem.style,
                emblem_color: guild.emblem.color,
                border_style: guild.emblem.border_style,
                border_color: guild.emblem.border_color,
                background_color: guild.emblem.background_color,
            });
        core.send_packet_realm(&QueryGuildInfoResponse {
            guild_guid: req.guild_guid,
            info,
        });
    }

    /// `CMSG_GUILD_GET_ROSTER` (`GuildHandler.cpp:HandleGuildGetRoster`).
    pub async fn handle_guild_get_roster(&mut self, _pkt: WorldPacket) {
        let core = self.hub.shared().core;
        let Some(player_guid) = core.player_guid() else {
            return;
        };
        let Some(guild) = core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_by_player(&player_guid))
        else {
            return;
        };
        let can_view_off_note = guild.has_rank_right(&player_guid, rank_rights::VIEW_OFF_NOTE);
        let vrealm = core.virtual_realm_address();
        let now = GameTime::now().as_secs();
        let member_data = guild
            .members
            .values()
            .map(|m| {
                let last_save = if m.is_online() {
                    0.0
                } else {
                    now.saturating_sub(m.logout_time) as f32 / 86_400.0
                };
                GuildRosterMemberData {
                    guid: m.guid,
                    rank_id: i32::from(m.rank_id),
                    area_id: m.area_id as i32,
                    personal_achievement_points: m.achievement_points,
                    guild_reputation: 0,
                    last_save,
                    virtual_realm_address: vrealm,
                    status: m.flags,
                    level: m.level,
                    class_id: m.class_id,
                    gender: m.gender,
                    guild_club_member_id: 0,
                    race_id: m.race_id,
                    name: m.name.clone(),
                    note: m.public_note.clone(),
                    officer_note: if can_view_off_note {
                        m.officer_note.clone()
                    } else {
                        String::new()
                    },
                    ..Default::default()
                }
            })
            .collect();
        core.send_packet_realm(&GuildRoster {
            num_accounts: guild.unique_account_count() as i32,
            create_date: pack_local_wow_time_from_unix_seconds_like_cpp(
                guild.created_date as i64,
                0,
            ),
            guild_flags: 0,
            welcome_text: guild.motd.clone(),
            info_text: guild.info_text.clone(),
            member_data,
        });
    }

    /// `CMSG_GUILD_GET_RANKS` (`GuildHandler.cpp:HandleGuildGetRanks`).
    pub async fn handle_guild_get_ranks(&mut self, mut pkt: WorldPacket) {
        let req = match GuildGetRanks::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildGetRanks parse failed: {error}"
                );
                return;
            }
        };
        let core = self.hub.shared().core;
        let guild_id = req.guild_guid.counter() as u64;
        let Some(guild) = core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_by_id(guild_id))
        else {
            return;
        };
        let ranks = guild
            .ranks
            .iter()
            .map(|r| {
                let mut tab_flags = [0u32; GUILD_BANK_MAX_TABS_WIRE];
                let mut tab_withdraw_item_limit = [0u32; GUILD_BANK_MAX_TABS_WIRE];
                for i in 0..GUILD_BANK_MAX_TABS_WIRE {
                    tab_flags[i] = i32::from(r.tab_rights[i].flags) as u32;
                    tab_withdraw_item_limit[i] = r.tab_rights[i].withdraw_item_limit;
                }
                GuildRankData {
                    rank_id: r.rank_id,
                    rank_order: i32::from(r.rank_order),
                    flags: r.rights,
                    withdraw_gold_limit: r.bank_money_per_day,
                    tab_flags,
                    tab_withdraw_item_limit,
                    rank_name: r.name.clone(),
                }
            })
            .collect();
        core.send_packet_realm(&GuildRanks { ranks });
    }

    /// `CMSG_GUILD_EVENT_LOG_QUERY` (`GuildHandler.cpp:HandleGuildEventLogQuery`).
    pub async fn handle_guild_event_log_query(&mut self, _pkt: WorldPacket) {
        let core = self.hub.shared().core;
        let Some(player_guid) = core.player_guid() else {
            return;
        };
        let Some(guild) = core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_by_player(&player_guid))
        else {
            return;
        };
        let now = GameTime::now().as_secs();
        let entries = guild
            .event_log
            .iter()
            .map(|e| GuildEventLogEntryWire {
                player_guid: e.player_guid1,
                other_guid: e.player_guid2,
                transaction_type: e.event_type as u8,
                rank_id: e.new_rank,
                transaction_date: now.saturating_sub(e.timestamp) as u32,
            })
            .collect();
        core.send_packet_realm(&GuildEventLogQueryResults { entries });
    }

    /// `CMSG_GUILD_PERMISSIONS_QUERY` (`GuildHandler.cpp:HandleGuildPermissionsQuery`).
    pub async fn handle_guild_permissions_query(&mut self, _pkt: WorldPacket) {
        let core = self.hub.shared().core;
        let Some(player_guid) = core.player_guid() else {
            return;
        };
        let Some(guild) = core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_by_player(&player_guid))
        else {
            return;
        };
        let Some(member) = guild.member(&player_guid) else {
            return;
        };
        let Some(rank) = guild.rank_by_id(member.rank_id) else {
            return;
        };
        let tabs = (0..usize::from(guild.bank_tabs_count).min(GUILD_BANK_MAX_TABS))
            .map(|i| GuildRankTabPermissionsWire {
                flags: i32::from(rank.tab_rights[i].flags),
                withdraw_item_limit: rank.tab_rights[i].withdraw_item_limit as i32,
            })
            .collect();
        core.send_packet_realm(&GuildPermissionsQueryResults {
            rank_id: u32::from(rank.rank_id),
            flags: rank.rights as i32,
            withdraw_gold_limit: rank.bank_money_per_day as i32,
            num_tabs: i32::from(guild.bank_tabs_count),
            tabs,
        });
    }

    /// `CMSG_GUILD_INVITE_BY_NAME` (`GuildHandler.cpp:HandleGuildInviteByName`).
    pub async fn handle_guild_invite_by_name(&mut self, mut pkt: WorldPacket) {
        let req = match GuildInviteByName::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildInviteByName parse failed: {error}"
                );
                return;
            }
        };
        let core = self.hub.shared().core;
        let Some(inviter_guid) = core.player_guid() else {
            return;
        };
        let Some(reg) = core.directory.guild_registry.as_ref().cloned() else {
            self.send_guild_command_result(
                GuildCommandType::InvitePlayer,
                GuildCommandError::PlayerNotInGuild,
                "",
            );
            return;
        };
        let Some(target) = guild_invite_target_by_name_from_core_like_cpp(core, &req.name) else {
            self.send_guild_command_result(
                GuildCommandType::InvitePlayer,
                GuildCommandError::PlayerNotFoundS,
                &req.name,
            );
            return;
        };
        if target.auto_decline_guild_invites
            || target.has_ignore_like_cpp(
                inviter_guid,
                wow_world_core::account_mute_registry::account_guid_from_core_like_cpp(core),
            )
        {
            self.send_guild_command_result(
                GuildCommandType::InvitePlayer,
                GuildCommandError::IgnoringYouS,
                &target.name,
            );
            return;
        }
        let inviter_team = player_team_for_race_cpp(self.hub.shared().player_race_like_cpp());
        let target_team = player_team_for_race_cpp(target.race);
        let same_faction = inviter_team == target_team;
        let invite = match reg.invite_member(
            inviter_guid,
            target.guid,
            &target.name,
            same_faction,
            GameTime::now().as_secs(),
        ) {
            Ok(invite) => invite,
            Err(err) => {
                self.send_guild_op_error(err);
                return;
            }
        };
        let vrealm = core.virtual_realm_address();
        let realm_id = core.realm_id();
        if let Some(guild) = reg.get_by_id(invite.guild_id) {
            let invite_pkt = GuildInvite {
                inviter_name: invite.inviter_name,
                guild_name: guild.name.clone(),
                old_guild_name: String::new(),
                inviter_virtual_realm_address: vrealm,
                guild_virtual_realm_address: vrealm,
                guild_guid: guild.guid(realm_id),
                old_guild_virtual_realm_address: 0,
                old_guild_guid: ObjectGuid::EMPTY,
                emblem_style: guild.emblem.style,
                emblem_color: guild.emblem.color,
                border_style: guild.emblem.border_style,
                border_color: guild.emblem.border_color,
                background: guild.emblem.background_color,
                achievement_points: 0,
            };
            send_realm_packet_to_guids_from_core_like_cpp(
                core,
                &[target.guid],
                &invite_pkt.to_bytes(),
            );
        }
        self.send_guild_command_result(
            GuildCommandType::InvitePlayer,
            GuildCommandError::Success,
            &target.name,
        );
    }

    /// Live `GuildRegistry`-backed accept path invoked by `handle_accept_guild_invite`.
    pub(crate) async fn accept_guild_invite_in_registry_like_cpp(&mut self) -> bool {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return false;
        };
        let Some(reg) = self
            .hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .cloned()
        else {
            return false;
        };
        let seed = self.current_member_seed_like_cpp(player_guid);
        match reg.accept_invite(seed) {
            Ok((guild_id, member, recipients)) => {
                self.set_canonical_player_guild_id(guild_id);
                let guild_snap = reg.get_by_id(guild_id);
                let ev = guild_snap.as_ref().and_then(latest_event_log_row_like_cpp);
                self.persist_add_member(guild_id, member.guid, member.rank_id, ev)
                    .await;
                let vrealm = self.hub.shared().core.virtual_realm_address();
                self.broadcast_guild_realm_packet(
                    &recipients,
                    &GuildEventPlayerJoined {
                        guid: member.guid,
                        virtual_realm_address: vrealm,
                        name: member.name,
                    },
                );
                if let Some(guild) = guild_snap
                    && !guild.motd.is_empty()
                {
                    self.hub.shared().core.send_packet_realm(&GuildEventMotd {
                        motd_text: guild.motd,
                    });
                }
                self.send_guild_achievements_all_data_like_cpp(guild_id);
                true
            }
            Err(err) => {
                self.send_guild_op_error(err);
                true
            }
        }
    }

    /// Clear any pending invite in `GuildRegistry` when declining.
    pub(crate) fn decline_guild_invite_in_registry_like_cpp(&self) {
        let core = self.hub.shared().core;
        if let (Some(guid), Some(reg)) =
            (core.player_guid(), core.directory.guild_registry.as_ref())
        {
            let _ = reg.decline_invite(&guid);
        }
    }

    /// `CMSG_GUILD_AUTO_DECLINE_INVITATION` (`GuildHandler.cpp:HandleGuildAutoDeclineInvitation`).
    pub async fn handle_guild_auto_decline_invitation(&mut self, _pkt: WorldPacket) {
        self.decline_guild_invite_in_registry_like_cpp();
        let _ = self
            .hub
            .core
            .with_owned_player_mut_like_cpp(|player| player.clear_guild_invitation_like_cpp());
    }

    /// `CMSG_GUILD_LEAVE` (`GuildHandler.cpp:HandleGuildLeave`).
    pub async fn handle_guild_leave(&mut self, _pkt: WorldPacket) {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(reg) = self
            .hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .cloned()
        else {
            self.send_guild_command_result(
                GuildCommandType::LeaveGuild,
                GuildCommandError::PlayerNotInGuild,
                "",
            );
            return;
        };
        match reg.leave_guild(player_guid, GameTime::now().as_secs()) {
            Ok(GuildLeaveOutcome::Left {
                guild_id,
                guild_name,
                leaver_name,
                remaining_members,
            }) => {
                self.set_canonical_player_guild_id(0);
                wow_world_core::session::global_guild_achievement_registry_like_cpp()
                    .clear_member_tracking_like_cpp(player_guid);
                let ev = reg
                    .get_by_id(guild_id)
                    .as_ref()
                    .and_then(latest_event_log_row_like_cpp);
                self.persist_remove_member(guild_id, player_guid, ev).await;
                let vrealm = self.hub.shared().core.virtual_realm_address();
                let mut recipients = remaining_members;
                recipients.push(player_guid);
                self.broadcast_guild_realm_packet(
                    &recipients,
                    &GuildEventPlayerLeft {
                        leaver_guid: player_guid,
                        leaver_virtual_realm_address: vrealm,
                        leaver_name,
                        removed: false,
                        remover_guid: ObjectGuid::EMPTY,
                        remover_virtual_realm_address: 0,
                        remover_name: String::new(),
                    },
                );
                self.send_guild_command_result(
                    GuildCommandType::LeaveGuild,
                    GuildCommandError::Success,
                    &guild_name,
                );
            }
            Ok(GuildLeaveOutcome::Disbanded {
                guild_id,
                former_members,
                ..
            }) => {
                self.set_canonical_player_guild_id(0);
                let ach_reg = wow_world_core::session::global_guild_achievement_registry_like_cpp();
                for &member_guid in &former_members {
                    ach_reg.clear_member_tracking_like_cpp(member_guid);
                }
                ach_reg.remove_guild_like_cpp(guild_id);
                self.persist_disband_guild(guild_id).await;
                self.broadcast_guild_realm_packet(&former_members, &GuildEventDisbanded);
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_OFFICER_REMOVE_MEMBER` (`GuildHandler.cpp:HandleGuildOfficerRemoveMember`).
    pub async fn handle_guild_officer_remove_member(&mut self, mut pkt: WorldPacket) {
        let req = match GuildOfficerRemoveMember::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildOfficerRemoveMember parse failed: {error}"
                );
                return;
            }
        };
        let Some(actor_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(reg) = self
            .hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .cloned()
        else {
            return;
        };
        match reg.remove_member(actor_guid, req.removee, GameTime::now().as_secs()) {
            Ok((guild_id, remover_name, removed_name, recipients)) => {
                let ev = reg
                    .get_by_id(guild_id)
                    .as_ref()
                    .and_then(latest_event_log_row_like_cpp);
                self.persist_remove_member(guild_id, req.removee, ev).await;
                let vrealm = self.hub.shared().core.virtual_realm_address();
                self.broadcast_guild_realm_packet(
                    &recipients,
                    &GuildEventPlayerLeft {
                        leaver_guid: req.removee,
                        leaver_virtual_realm_address: vrealm,
                        leaver_name: removed_name.clone(),
                        removed: true,
                        remover_guid: actor_guid,
                        remover_virtual_realm_address: vrealm,
                        remover_name,
                    },
                );
                self.send_guild_command_result(
                    GuildCommandType::RemovePlayer,
                    GuildCommandError::Success,
                    &removed_name,
                );
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_PROMOTE_MEMBER` (`GuildHandler.cpp:HandleGuildPromoteMember`).
    pub async fn handle_guild_promote_member(&mut self, mut pkt: WorldPacket) {
        let req = match GuildPromoteMember::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildPromoteMember parse failed: {error}"
                );
                return;
            }
        };
        self.apply_rank_step(req.promotee, true).await;
    }

    /// `CMSG_GUILD_DEMOTE_MEMBER` (`GuildHandler.cpp:HandleGuildDemoteMember`).
    pub async fn handle_guild_demote_member(&mut self, mut pkt: WorldPacket) {
        let req = match GuildDemoteMember::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildDemoteMember parse failed: {error}"
                );
                return;
            }
        };
        self.apply_rank_step(req.demotee, false).await;
    }

    async fn apply_rank_step(&self, target_guid: ObjectGuid, promote: bool) {
        let (Some(actor_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.clone(),
        ) else {
            return;
        };
        match reg.change_member_rank_step(
            actor_guid,
            target_guid,
            promote,
            GameTime::now().as_secs(),
        ) {
            Ok(out) => {
                let ev = reg
                    .get_by_id(out.guild_id)
                    .as_ref()
                    .and_then(latest_event_log_row_like_cpp);
                self.persist_member_rank(out.guild_id, out.target_guid, out.new_rank_id, ev)
                    .await;
                self.broadcast_guild_realm_packet(
                    &out.member_guids,
                    &GuildSendRankChange {
                        officer: out.actor_guid,
                        other: out.target_guid,
                        rank_id: u32::from(out.new_rank_id),
                        promote: out.promoted,
                    },
                );
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_ASSIGN_MEMBER_RANK` (`GuildHandler.cpp:HandleGuildAssignRank`).
    pub async fn handle_guild_assign_member_rank(&mut self, mut pkt: WorldPacket) {
        let req = match GuildAssignMemberRank::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildAssignMemberRank parse failed: {error}"
                );
                return;
            }
        };
        let (Some(actor_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.clone(),
        ) else {
            return;
        };
        let Ok(rank_order) = u8::try_from(req.rank_order) else {
            return;
        };
        match reg.assign_member_rank(
            actor_guid,
            req.member,
            rank_order,
            GameTime::now().as_secs(),
        ) {
            Ok(out) => {
                let ev = reg
                    .get_by_id(out.guild_id)
                    .as_ref()
                    .and_then(latest_event_log_row_like_cpp);
                self.persist_member_rank(out.guild_id, out.target_guid, out.new_rank_id, ev)
                    .await;
                self.broadcast_guild_realm_packet(
                    &out.member_guids,
                    &GuildSendRankChange {
                        officer: out.actor_guid,
                        other: out.target_guid,
                        rank_id: u32::from(out.new_rank_id),
                        promote: out.promoted,
                    },
                );
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_SET_GUILD_MASTER` (`GuildHandler.cpp:HandleGuildSetGuildMaster`).
    pub async fn handle_guild_set_guild_master(&mut self, mut pkt: WorldPacket) {
        let req = match GuildSetGuildMaster::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildSetGuildMaster parse failed: {error}"
                );
                return;
            }
        };
        let (Some(actor_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.clone(),
        ) else {
            return;
        };
        match reg.set_guild_master(actor_guid, &req.new_master_name) {
            Ok(out) => {
                let old_rank = reg
                    .get_by_id(out.guild_id)
                    .and_then(|g| g.member(&out.old_leader_guid).map(|m| m.rank_id))
                    .unwrap_or(1);
                self.persist_leader_change(
                    out.guild_id,
                    out.old_leader_guid,
                    old_rank,
                    out.new_leader_guid,
                    GUILD_RANK_GUILD_MASTER,
                )
                .await;
                let vrealm = self.hub.shared().core.virtual_realm_address();
                self.broadcast_guild_realm_packet(
                    &out.member_guids,
                    &GuildEventNewLeader {
                        self_promoted: false,
                        old_leader_guid: out.old_leader_guid,
                        old_leader_virtual_realm_address: vrealm,
                        old_leader_name: out.old_leader_name,
                        new_leader_guid: out.new_leader_guid,
                        new_leader_virtual_realm_address: vrealm,
                        new_leader_name: out.new_leader_name,
                    },
                );
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_DELETE` (`GuildHandler.cpp:HandleGuildDelete`).
    pub async fn handle_guild_delete(&mut self, _pkt: WorldPacket) {
        let Some(actor_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let Some(reg) = self
            .hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .cloned()
        else {
            return;
        };
        match reg.disband_guild(actor_guid) {
            Ok((guild_id, _, members)) => {
                self.set_canonical_player_guild_id(0);
                let ach_reg = wow_world_core::session::global_guild_achievement_registry_like_cpp();
                for &member_guid in &members {
                    ach_reg.clear_member_tracking_like_cpp(member_guid);
                }
                ach_reg.remove_guild_like_cpp(guild_id);
                self.persist_disband_guild(guild_id).await;
                self.broadcast_guild_realm_packet(&members, &GuildEventDisbanded);
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }
}
