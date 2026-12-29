// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild metadata, note, rank, and emblem handlers with MariaDB persistence (Part-2 P2.1c).

use tracing::warn;
use wow_packet::packets::guild::{
    GUILD_BANK_MAX_TABS_WIRE, GuildAddRank, GuildDeleteRank, GuildEventMotd, GuildEventRankChanged,
    GuildEventRanksUpdated, GuildMemberUpdateNote, GuildSetMemberNote, GuildSetRankPermissions,
    GuildShiftRank, GuildUpdateInfoText, GuildUpdateMotdText, PlayerSaveGuildEmblem,
    SaveGuildEmblem,
};
use wow_packet::{ClientPacket, WorldPacket};
use wow_social::guild::{
    GUILD_BANK_MAX_TABS, GuildBankTabRight, GuildEmblemError, GuildEmblemInfo,
};

use crate::guild_handlers::GuildHandlerCxLikeCpp;
use crate::guild_persistence::guild_rank_persist_row_like_cpp;

impl GuildHandlerCxLikeCpp<'_> {
    /// `CMSG_GUILD_UPDATE_MOTD_TEXT` (`GuildHandler.cpp:HandleGuildUpdateMotdText`).
    pub async fn handle_guild_update_motd_text(&mut self, mut pkt: WorldPacket) {
        let req = match GuildUpdateMotdText::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildUpdateMotdText parse failed: {error}"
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
        match reg.update_motd(actor_guid, &req.motd_text) {
            Ok((guild_id, motd_text, recipients)) => {
                self.persist_motd(guild_id, motd_text.clone()).await;
                self.broadcast_guild_realm_packet(&recipients, &GuildEventMotd { motd_text });
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_UPDATE_INFO_TEXT` (`GuildHandler.cpp:HandleGuildUpdateInfoText`).
    pub async fn handle_guild_update_info_text(&mut self, mut pkt: WorldPacket) {
        let req = match GuildUpdateInfoText::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildUpdateInfoText parse failed: {error}"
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
        match reg.update_info_text(actor_guid, &req.info_text) {
            Ok((guild_id, info_text)) => {
                self.persist_info_text(guild_id, info_text).await;
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_SET_MEMBER_NOTE` (`GuildHandler.cpp:HandleGuildSetMemberNote`).
    pub async fn handle_guild_set_member_note(&mut self, mut pkt: WorldPacket) {
        let req = match GuildSetMemberNote::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildSetMemberNote parse failed: {error}"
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
        match reg.set_member_note(actor_guid, req.notee_guid, &req.note, req.is_public) {
            Ok((guild_id, note, recipients)) => {
                self.persist_member_note(guild_id, req.notee_guid, note.clone(), req.is_public)
                    .await;
                self.broadcast_guild_realm_packet(
                    &recipients,
                    &GuildMemberUpdateNote {
                        member: req.notee_guid,
                        note,
                        is_public: req.is_public,
                    },
                );
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_ADD_RANK` (`GuildHandler.cpp:HandleGuildAddRank`).
    pub async fn handle_guild_add_rank(&mut self, mut pkt: WorldPacket) {
        let req = match GuildAddRank::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildAddRank parse failed: {error}"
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
        match reg.add_rank(actor_guid, &req.name) {
            Ok((guild_id, rank, recipients)) => {
                self.persist_add_rank(guild_id, guild_rank_persist_row_like_cpp(&rank))
                    .await;
                self.broadcast_guild_realm_packet(&recipients, &GuildEventRanksUpdated);
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_DELETE_RANK` (`GuildHandler.cpp:HandleGuildDeleteRank`).
    pub async fn handle_guild_delete_rank(&mut self, mut pkt: WorldPacket) {
        let req = match GuildDeleteRank::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildDeleteRank parse failed: {error}"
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
        let Ok(order) = u8::try_from(req.rank_order) else {
            return;
        };
        match reg.delete_rank(actor_guid, order) {
            Ok((guild_id, rank_id, recipients)) => {
                let reordered = reg
                    .get_by_id(guild_id)
                    .map(|g| {
                        g.ranks
                            .iter()
                            .map(|r| (r.rank_id, r.rank_order))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                self.persist_delete_rank(guild_id, rank_id, reordered).await;
                self.broadcast_guild_realm_packet(&recipients, &GuildEventRanksUpdated);
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_SHIFT_RANK` (`GuildHandler.cpp:HandleGuildShiftRank`).
    pub async fn handle_guild_shift_rank(&mut self, mut pkt: WorldPacket) {
        let req = match GuildShiftRank::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildShiftRank parse failed: {error}"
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
        let Ok(order) = u8::try_from(req.rank_order) else {
            return;
        };
        match reg.shift_rank(actor_guid, order, req.shift_up) {
            Ok((guild_id, ranks, recipients)) => {
                let reordered = ranks
                    .iter()
                    .map(|r| (r.rank_id, r.rank_order))
                    .collect::<Vec<_>>();
                self.persist_shift_ranks(guild_id, reordered).await;
                self.broadcast_guild_realm_packet(&recipients, &GuildEventRanksUpdated);
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_GUILD_SET_RANK_PERMISSIONS` (`GuildHandler.cpp:HandleGuildSetRankPermissions`).
    pub async fn handle_guild_set_rank_permissions(&mut self, mut pkt: WorldPacket) {
        let req = match GuildSetRankPermissions::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "GuildSetRankPermissions parse failed: {error}"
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
        let Ok(rank_id) = u8::try_from(req.rank_id) else {
            return;
        };
        let mut tab_rights = [GuildBankTabRight::default(); GUILD_BANK_MAX_TABS];
        for i in 0..GUILD_BANK_MAX_TABS_WIRE {
            tab_rights[i] = GuildBankTabRight {
                flags: req.tab_flags[i] as i8,
                withdraw_item_limit: req.tab_withdraw_item_limit[i],
            };
        }
        match reg.set_rank_permissions(
            actor_guid,
            rank_id,
            &req.rank_name,
            req.flags,
            req.withdraw_gold_limit,
            tab_rights,
        ) {
            Ok((guild_id, rank, recipients)) => {
                let rank_id = u32::from(rank.rank_id);
                self.persist_rank_permissions(guild_id, guild_rank_persist_row_like_cpp(&rank))
                    .await;
                self.broadcast_guild_realm_packet(&recipients, &GuildEventRankChanged { rank_id });
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_SAVE_GUILD_EMBLEM` (`GuildHandler.cpp:185-213`, `Guild.cpp:1486-1504`).
    pub async fn handle_save_guild_emblem(&mut self, mut pkt: WorldPacket) {
        let req = match SaveGuildEmblem::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "SaveGuildEmblem parse failed: {error}"
                );
                return;
            }
        };
        let Some(actor_guid) = self.hub.shared().core.player_guid() else {
            return;
        };

        // 1. Tabard Designer NPC interaction check (`GuildHandler.cpp:194, 212`).
        if self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                req.vendor,
                wow_constants::NPCFlags1::TABARD_DESIGNER.bits(),
                0,
            )
            .is_none()
        {
            self.hub
                .shared()
                .core
                .send_packet_realm(&PlayerSaveGuildEmblem {
                    error: GuildEmblemError::InvalidVendor as i32,
                });
            return;
        }

        // 2. Clear Feign Death (`GuildHandler.cpp:197-198`).
        let _ = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player
                    .unit_mut()
                    .subsystems_mut()
                    .auras
                    .remove_auras_by_type_like_cpp(66);
            });

        // 3. Validate tabard colors (`GuildHandler.cpp:200-204`).
        let (Ok(style), Ok(color), Ok(border_style), Ok(border_color), Ok(background_color)) = (
            u32::try_from(req.style),
            u32::try_from(req.color),
            u32::try_from(req.border_style),
            u32::try_from(req.border_color),
            u32::try_from(req.background_color),
        ) else {
            self.hub
                .shared()
                .core
                .send_packet_realm(&PlayerSaveGuildEmblem {
                    error: GuildEmblemError::InvalidTabardColors as i32,
                });
            return;
        };
        let emblem = GuildEmblemInfo {
            style,
            color,
            border_style,
            border_color,
            background_color,
        };
        if !emblem.is_valid() {
            self.hub
                .shared()
                .core
                .send_packet_realm(&PlayerSaveGuildEmblem {
                    error: GuildEmblemError::InvalidTabardColors as i32,
                });
            return;
        }

        // 4. Guild membership & Guild Master check (`GuildHandler.cpp:206-209`, `Guild.cpp:1489-1490`).
        let Some(reg) = self.hub.shared().core.directory.guild_registry.clone() else {
            self.hub
                .shared()
                .core
                .send_packet_realm(&PlayerSaveGuildEmblem {
                    error: GuildEmblemError::NoGuild as i32,
                });
            return;
        };
        let Some(guild) = reg.get_by_player(&actor_guid) else {
            self.hub
                .shared()
                .core
                .send_packet_realm(&PlayerSaveGuildEmblem {
                    error: GuildEmblemError::NoGuild as i32,
                });
            return;
        };
        if !guild.is_leader(&actor_guid) {
            self.hub
                .shared()
                .core
                .send_packet_realm(&PlayerSaveGuildEmblem {
                    error: GuildEmblemError::NotGuildMaster as i32,
                });
            return;
        }

        // 5. `EMBLEM_PRICE` (10g = 100,000 copper) check (`Guild.cpp:1491-1492`).
        let cost = wow_social::guild::GUILD_EMBLEM_COST_COPPER_LIKE_CPP;
        let current_money = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| player.money())
            .unwrap_or(0);
        if current_money < cost {
            self.hub
                .shared()
                .core
                .send_packet_realm(&PlayerSaveGuildEmblem {
                    error: GuildEmblemError::NotEnoughMoney as i32,
                });
            return;
        }
        let new_money = current_money - cost;

        // 6. COMMIT-fenced DB persistence (`UPD_CHAR_MONEY` + `UPD_GUILD_EMBLEM_INFO`).
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .save_guild_emblem_with_money_like_cpp(
                    wow_persistence::SaveGuildEmblemPersistRequestLikeCpp {
                        guild_id: guild.id,
                        player_guid_low: actor_guid.counter() as u64,
                        new_money,
                        style: emblem.style as i32,
                        color: emblem.color as i32,
                        border_style: emblem.border_style as i32,
                        border_color: emblem.border_color as i32,
                        background_color: emblem.background_color as i32,
                    },
                )
                .await;
            if outcome != wow_persistence::GuildPersistenceOutcomeLikeCpp::Committed {
                warn!(
                    guild_id = guild.id,
                    ?outcome,
                    "SaveGuildEmblem: atomic DB commit failed"
                );
                return;
            }
        }

        // 7. Deduct copper, update canonical guild emblem, emit money VALUES + result + `QueryGuildInfoResponse`.
        let _ = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| player.set_money(new_money));
        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        self.hub.shared().core.send_packet(
            &wow_packet::packets::update::UpdateObject::player_money_update(
                actor_guid, map_id, new_money, None,
            ),
        );

        let error = match reg.set_emblem(actor_guid, emblem) {
            Ok((_, _)) => GuildEmblemError::Success,
            Err(e) => e,
        };
        let core = self.hub.shared().core;
        core.send_packet_realm(&PlayerSaveGuildEmblem {
            error: error as i32,
        });
        if error == GuildEmblemError::Success
            && let Some(updated_guild) = reg.get_by_id(guild.id)
        {
            let vrealm = core.virtual_realm_address();
            let realm_id = core.realm_id();
            let guild_guid = updated_guild.guid(realm_id);
            core.send_packet_realm(&wow_packet::packets::guild::QueryGuildInfoResponse {
                guild_guid,
                info: Some(wow_packet::packets::guild::GuildInfoData {
                    guild_guid,
                    virtual_realm_address: vrealm,
                    guild_name: updated_guild.name.clone(),
                    ranks: updated_guild
                        .ranks
                        .iter()
                        .map(|r| wow_packet::packets::guild::GuildInfoRank {
                            rank_id: u32::from(r.rank_id),
                            rank_order: u32::from(r.rank_order),
                            rank_name: r.name.clone(),
                        })
                        .collect(),
                    emblem_style: updated_guild.emblem.style,
                    emblem_color: updated_guild.emblem.color,
                    border_style: updated_guild.emblem.border_style,
                    border_color: updated_guild.emblem.border_color,
                    background_color: updated_guild.emblem.background_color,
                }),
            });
        }
    }

    /// `CMSG_GUILD_REPLACE_GUILD_MASTER` (`GuildHandler.cpp:584-588`).
    pub async fn handle_guild_replace_guild_master(&mut self, mut pkt: WorldPacket) {
        if let Err(error) = wow_packet::packets::guild::GuildReplaceGuildMaster::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "GuildReplaceGuildMaster parse failed: {error}"
            );
            return;
        }
        let (Some(actor_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.clone(),
        ) else {
            return;
        };
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        match reg.replace_guild_master(actor_guid, now_secs) {
            Ok(out) => {
                self.persist_leader_change(
                    out.guild_id,
                    out.old_leader_guid,
                    out.old_leader_new_rank,
                    out.new_leader_guid,
                    wow_social::guild::GUILD_RANK_GUILD_MASTER,
                )
                .await;
                let vrealm = self.hub.shared().core.virtual_realm_address();
                self.broadcast_guild_realm_packet(
                    &out.member_guids,
                    &wow_packet::packets::guild::GuildEventNewLeader {
                        self_promoted: true,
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
}
