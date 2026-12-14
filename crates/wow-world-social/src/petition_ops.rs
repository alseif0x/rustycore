// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild charter petition handlers (`PetitionsHandler.cpp`, Part-2 Wave P2.1d / #48).
//!
//! Covers `CMSG_PETITION_SHOW_LIST`, `CMSG_PETITION_BUY`, `CMSG_PETITION_SHOW_SIGNATURES`,
//! `CMSG_OFFER_PETITION`, `CMSG_TURN_IN_PETITION`, and `CMSG_PETITION_RENAME_GUILD`.
//! Every server response is sent on `CONNECTION_TYPE_REALM` (`Opcodes.cpp`).

use tracing::warn;
use wow_core::guid::HighGuid;
use wow_core::{GameTime, ObjectGuid};
use wow_packet::packets::guild::{
    OfferPetition, PetitionBuy, PetitionRenameGuild, PetitionRenameGuildResponse,
    PetitionShowList, PetitionShowSignatures, PetitionSignatureWire, ServerPetitionShowList,
    ServerPetitionShowSignatures, TurnInPetition, TurnInPetitionResult,
};
use wow_packet::{ClientPacket, ServerPacket, WorldPacket};
use wow_social::guild::{
    DEFAULT_GUILD_CHARTER_COST_COPPER, DEFAULT_MIN_PETITION_SIGNS, GuildCommandError,
    GuildCommandType, GuildPetition, PetitionTurnResult,
};
use wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp;

use crate::guild_handlers::GuildHandlerCxLikeCpp;
use crate::guild_persistence::{guild_create_persist_request_like_cpp, latest_event_log_row_like_cpp};

pub(crate) fn build_show_signatures_packet_like_cpp(
    petition: &GuildPetition,
) -> ServerPetitionShowSignatures {
    ServerPetitionShowSignatures {
        item: petition.item_guid,
        owner: petition.owner_guid,
        owner_account_id: ObjectGuid::create_global(
            HighGuid::WowAccount,
            0,
            i64::from(petition.owner_account_id),
        ),
        petition_id: petition.petition_id(),
        signatures: petition
            .signatures
            .iter()
            .map(|(_, signer, _)| PetitionSignatureWire {
                signer: *signer,
                choice: 0,
            })
            .collect(),
    }
}

impl GuildHandlerCxLikeCpp<'_> {
    /// `CMSG_PETITION_SHOW_LIST` (`PetitionsHandler.cpp:HandlePetitionShowList`).
    pub async fn handle_petition_show_list(&mut self, mut pkt: WorldPacket) {
        let req = match PetitionShowList::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetitionShowList parse failed: {error}"
                );
                return;
            }
        };
        let core = self.hub.shared().core;
        if core.player_guid().is_none() {
            return;
        }
        core.send_packet_realm(&ServerPetitionShowList {
            unit: req.petition_unit,
            price: DEFAULT_GUILD_CHARTER_COST_COPPER,
        });
    }

    /// `CMSG_PETITION_BUY` (`PetitionsHandler.cpp:HandlePetitionBuy`).
    pub async fn handle_petition_buy(&mut self, mut pkt: WorldPacket) {
        let req = match PetitionBuy::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetitionBuy parse failed: {error}"
                );
                return;
            }
        };
        let (Some(player_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.clone(),
        ) else {
            return;
        };
        let account_id = self.hub.shared().core.account_id;
        let realm_id = self.hub.shared().core.realm_id;
        let race = self.hub.shared().player_race_like_cpp();

        // Mint a deterministic charter item GUID if the player does not already hold one.
        let charter_low = GameTime::now()
            .as_secs()
            .saturating_mul(1_000)
            .wrapping_add(u64::from(account_id))
            .max(1);
        let item_guid = ObjectGuid::create_item(realm_id, charter_low as i64);

        match reg.add_petition(item_guid, player_guid, account_id, race, req.title) {
            Ok(petition) => {
                let sig_pkt = build_show_signatures_packet_like_cpp(&petition);
                self.hub.shared().core.send_packet_realm(&sig_pkt);
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_PETITION_SHOW_SIGNATURES` (`PetitionsHandler.cpp:HandlePetitionShowSignatures`).
    pub async fn handle_petition_show_signatures(&mut self, mut pkt: WorldPacket) {
        let req = match PetitionShowSignatures::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetitionShowSignatures parse failed: {error}"
                );
                return;
            }
        };
        let core = self.hub.shared().core;
        let Some(player_guid) = core.player_guid() else {
            return;
        };
        let Some(reg) = core.directory.guild_registry.as_ref() else {
            return;
        };
        if reg.guild_id_for_player(&player_guid).is_some() {
            return;
        }
        let Some(petition) = reg.get_petition(&req.item) else {
            return;
        };
        core.send_packet_realm(&build_show_signatures_packet_like_cpp(&petition));
    }

    /// `CMSG_OFFER_PETITION` (`PetitionsHandler.cpp:HandleOfferPetition`).
    pub async fn handle_offer_petition(&mut self, mut pkt: WorldPacket) {
        let req = match OfferPetition::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "OfferPetition parse failed: {error}"
                );
                return;
            }
        };
        let core = self.hub.shared().core;
        let Some(owner_guid) = core.player_guid() else {
            return;
        };
        let Some(reg) = core.directory.guild_registry.as_ref() else {
            return;
        };
        let Some(petition) = reg.get_petition(&req.item_guid) else {
            return;
        };
        if petition.owner_guid != owner_guid {
            return;
        }
        if reg.guild_id_for_player(&req.target_player).is_some() {
            self.send_guild_command_result(
                GuildCommandType::InvitePlayer,
                GuildCommandError::AlreadyInGuildS,
                "",
            );
            return;
        }
        if reg.pending_invite_for(&req.target_player).is_some() {
            self.send_guild_command_result(
                GuildCommandType::InvitePlayer,
                GuildCommandError::AlreadyInvitedToGuildS,
                "",
            );
            return;
        }
        let sig_pkt = build_show_signatures_packet_like_cpp(&petition);
        send_realm_packet_to_guids_from_core_like_cpp(
            core,
            &[req.target_player],
            &sig_pkt.to_bytes(),
        );
    }

    /// `CMSG_PETITION_RENAME_GUILD` (`PetitionsHandler.cpp:HandlePetitionRenameGuild`).
    pub async fn handle_petition_rename_guild(&mut self, mut pkt: WorldPacket) {
        let req = match PetitionRenameGuild::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "PetitionRenameGuild parse failed: {error}"
                );
                return;
            }
        };
        let core = self.hub.shared().core;
        let Some(player_guid) = core.player_guid() else {
            return;
        };
        let Some(reg) = core.directory.guild_registry.as_ref() else {
            return;
        };
        match reg.rename_petition(player_guid, req.petition_guid, &req.new_guild_name) {
            Ok(new_guild_name) => {
                core.send_packet_realm(&PetitionRenameGuildResponse {
                    petition_guid: req.petition_guid,
                    new_guild_name,
                });
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_TURN_IN_PETITION` (`PetitionsHandler.cpp:HandleTurnInPetition`).
    pub async fn handle_turn_in_petition(&mut self, mut pkt: WorldPacket) {
        let req = match TurnInPetition::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "TurnInPetition parse failed: {error}"
                );
                return;
            }
        };
        let (Some(player_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.clone(),
        ) else {
            return;
        };
        let Some(petition) = reg.get_petition(&req.item) else {
            return;
        };
        if petition.owner_guid != player_guid {
            return;
        }
        if reg.guild_id_for_player(&player_guid).is_some() {
            self.hub
                .shared()
                .core
                .send_packet_realm(&TurnInPetitionResult {
                    result: PetitionTurnResult::AlreadyInGuild as u32,
                });
            return;
        }
        if reg.get_by_name(&petition.title).is_some() {
            self.send_guild_command_result(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameExistsS,
                &petition.title,
            );
            return;
        }
        if petition.signatures.len() < DEFAULT_MIN_PETITION_SIGNS {
            self.hub
                .shared()
                .core
                .send_packet_realm(&TurnInPetitionResult {
                    result: PetitionTurnResult::NeedMoreSignatures as u32,
                });
            return;
        }

        let now = GameTime::now().as_secs();
        let leader_seed = self.current_member_seed_like_cpp(player_guid);
        let guild = match reg.create_guild(&petition.title, leader_seed, now) {
            Ok(guild) => guild,
            Err(err) => {
                self.send_guild_op_error(err);
                return;
            }
        };
        self.set_canonical_player_guild_id(guild.id);
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .create_guild_like_cpp(guild_create_persist_request_like_cpp(&guild))
                .await;
            if outcome != wow_persistence::GuildPersistenceOutcomeLikeCpp::Committed {
                warn!(guild_id = guild.id, ?outcome, "Guild create persistence warning");
            }
        }
        self.send_guild_command_result(
            GuildCommandType::CreateGuild,
            GuildCommandError::Success,
            &guild.name,
        );

        // Admit all charter signers as initial guild members (C++ `HandleTurnInPetition`).
        for (_, signer_guid, signer_seed) in &petition.signatures {
            if reg
                .invite_member(player_guid, *signer_guid, &signer_seed.name, true, now)
                .is_ok()
                && let Ok((gid, member, _)) = reg.accept_invite(signer_seed.clone())
            {
                let ev = reg
                    .get_by_id(gid)
                    .as_ref()
                    .and_then(latest_event_log_row_like_cpp);
                self.persist_add_member(gid, member.guid, member.rank_id, ev)
                    .await;
            }
        }

        reg.remove_petition(&req.item);
        self.hub
            .shared()
            .core
            .send_packet_realm(&TurnInPetitionResult {
                result: PetitionTurnResult::Ok as u32,
            });
    }
}
