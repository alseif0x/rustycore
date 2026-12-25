// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Trade slot/status, petition, and duel handler bodies for [`TradeHandlerCxLikeCpp`].

use super::*;

impl<'a> TradeHandlerCxLikeCpp<'a> {
    /// CMSG_CLEAR_TRADE_ITEM.
    pub async fn handle_clear_trade_item(&mut self, pkt: WorldPacket) {
        let mut pkt = pkt;
        let packet = match ClearTradeItem::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "ClearTradeItem parse failed: {error}"
                );
                return;
            }
        };
        self.clear_represented_trade_item_like_cpp(packet.trade_slot);
    }

    /// CMSG_SET_TRADE_ITEM.
    pub async fn handle_set_trade_item(&mut self, pkt: WorldPacket) {
        let mut pkt = pkt;
        let packet = match SetTradeItem::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "SetTradeItem parse failed: {error}"
                );
                return;
            }
        };
        self.set_represented_trade_item_like_cpp(
            packet.trade_slot,
            packet.pack_slot,
            packet.item_slot_in_pack,
        );
    }

    /// CMSG_SET_TRADE_GOLD.
    pub async fn handle_set_trade_gold(&mut self, pkt: WorldPacket) {
        let mut pkt = pkt;
        let packet = match SetTradeGold::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "SetTradeGold parse failed: {error}"
                );
                return;
            }
        };
        self.set_represented_trade_gold_like_cpp(packet.coinage);
    }

    /// CMSG_UNACCEPT_TRADE.
    pub async fn handle_unaccept_trade(&mut self, pkt: WorldPacket) {
        let mut pkt = pkt;
        if let Err(error) = UnacceptTrade::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "UnacceptTrade parse failed: {error}"
            );
            return;
        }
        self.unaccept_represented_trade_like_cpp();
    }

    /// CMSG_BEGIN_TRADE.
    pub async fn handle_begin_trade(&mut self, pkt: WorldPacket) {
        let mut pkt = pkt;
        if let Err(error) = BeginTrade::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "BeginTrade parse failed: {error}"
            );
            return;
        }
        self.begin_represented_trade_like_cpp();
    }

    /// CMSG_BUSY_TRADE.
    pub async fn handle_busy_trade(&mut self, pkt: WorldPacket) {
        let mut pkt = pkt;
        if let Err(error) = BusyTrade::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "BusyTrade parse failed: {error}"
            );
            return;
        }
        self.cancel_with_status_like_cpp(TRADE_STATUS_PLAYER_BUSY_LIKE_CPP);
    }

    /// CMSG_IGNORE_TRADE.
    pub async fn handle_ignore_trade(&mut self, pkt: WorldPacket) {
        let mut pkt = pkt;
        if let Err(error) = IgnoreTrade::read(&mut pkt) {
            warn!(
                account = self.hub.shared().core.account_id,
                "IgnoreTrade parse failed: {error}"
            );
            return;
        }
        self.cancel_with_status_like_cpp(TRADE_STATUS_PLAYER_IGNORED_LIKE_CPP);
    }

    /// CMSG_CANCEL_TRADE.
    pub async fn handle_cancel_trade(&mut self, _pkt: WorldPacket) {
        // C++ calls Player::TradeCancel(true) for a present player; TradeCancel
        // itself is a no-op when no active TradeData exists.
        self.cancel_with_status_like_cpp(TRADE_STATUS_CANCELLED_LIKE_CPP);
    }

    /// CMSG_SIGN_PETITION (`PetitionsHandler.cpp:224-300`).
    pub async fn handle_sign_petition(&mut self, mut pkt: WorldPacket) {
        let packet = match SignPetition::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "SignPetition parse failed: {error}"
                );
                return;
            }
        };

        #[cfg(any(test, feature = "test-fixtures"))]
        self.social
            .record_represented_sign_petition_for_test_like_cpp(
                crate::RepresentedSignPetitionLikeCpp {
                    petition_guid: packet.petition_guid,
                    choice: packet.choice,
                },
            );
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let _ = packet.choice;

        let (Some(signer_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.clone(),
        ) else {
            return;
        };
        let Some(petition) = reg.get_petition(&packet.petition_guid) else {
            return;
        };
        let owner_guid = petition.owner_guid;
        if owner_guid == signer_guid {
            return;
        }
        let signer_race = self.hub.shared().player_race_like_cpp();
        if wow_world_core::session::state::hub_support::player_team_for_race_cpp(signer_race)
            != wow_world_core::session::state::hub_support::player_team_for_race_cpp(
                petition.owner_race,
            )
        {
            self.hub.shared().core.send_packet_realm(
                &wow_packet::packets::misc::GuildCommandResult {
                    command: wow_social::guild::GuildCommandType::CreateGuild as i32,
                    result: wow_social::guild::GuildCommandError::NotAllied as i32,
                    name: String::new(),
                },
            );
            return;
        }
        let signer_name = self.hub.shared().player_name_like_cpp().unwrap_or_default();
        if reg.guild_id_for_player(&signer_guid).is_some() {
            self.hub.shared().core.send_packet_realm(
                &wow_packet::packets::misc::GuildCommandResult {
                    command: wow_social::guild::GuildCommandType::InvitePlayer as i32,
                    result: wow_social::guild::GuildCommandError::AlreadyInGuildS as i32,
                    name: signer_name,
                },
            );
            return;
        }
        if reg.pending_invite_for(&signer_guid).is_some() {
            self.hub.shared().core.send_packet_realm(
                &wow_packet::packets::misc::GuildCommandResult {
                    command: wow_social::guild::GuildCommandType::InvitePlayer as i32,
                    result: wow_social::guild::GuildCommandError::AlreadyInvitedToGuildS as i32,
                    name: signer_name,
                },
            );
            return;
        }
        if petition.signatures.len() >= wow_social::guild::MAX_PETITION_SIGNS_LIKE_CPP {
            return;
        }

        let account_id = self.hub.shared().core.account_id;
        if petition.is_signed_by_account(account_id) {
            let res_pkt = wow_packet::packets::guild::PetitionSignResults {
                item: packet.petition_guid,
                player: signer_guid,
                error: wow_social::guild::PetitionSignResult::AlreadySigned as u32,
            };
            self.hub.shared().core.send_packet_realm(&res_pkt);
            use wow_packet::ServerPacket;
            wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
                self.hub.shared().core,
                &[owner_guid],
                &res_pkt.to_bytes(),
            );
            return;
        }

        if let Some(port) = self.hub.shared().core.directory.guild_persistence.clone() {
            let outcome = port
                .insert_petition_signature_like_cpp(
                    owner_guid.counter() as u64,
                    packet.petition_guid.counter() as u64,
                    signer_guid.counter() as u64,
                    account_id,
                )
                .await;
            if outcome != wow_persistence::GuildPersistenceOutcomeLikeCpp::Committed {
                warn!(
                    petition = ?packet.petition_guid,
                    signer = ?signer_guid,
                    ?outcome,
                    "SignPetition: DB commit failed"
                );
                return;
            }
        }

        let area_id = self
            .hub
            .shared()
            .player_zone_area_like_cpp()
            .map_or(0, |(_, a)| a);
        let seed = wow_social::guild::GuildMemberSeed {
            guid: signer_guid,
            account_id,
            name: signer_name,
            level: self.hub.shared().player_level_like_cpp(),
            class_id: self.hub.shared().player_class_like_cpp(),
            race_id: signer_race,
            gender: self.hub.shared().player_gender_like_cpp(),
            area_id,
            online: true,
            now_unix: wow_core::GameTime::now().as_secs(),
        };
        let Ok((owner_guid, signs)) = reg.sign_petition(packet.petition_guid, seed) else {
            return;
        };

        let res_pkt = wow_packet::packets::guild::PetitionSignResults {
            item: packet.petition_guid,
            player: signer_guid,
            error: wow_social::guild::PetitionSignResult::Ok as u32,
        };
        let core = self.hub.shared().core;
        core.send_packet_realm(&res_pkt);
        use wow_packet::ServerPacket;
        wow_world_core::session::directory::send_realm_packet_to_guids_from_core_like_cpp(
            core,
            &[owner_guid],
            &res_pkt.to_bytes(),
        );
        // Update charter item signature counter (`Item::SetPetitionNumSignatures`,
        // `ItemData.Enchantment[0].Duration`) on the online charter owner so the client
        // tooltip stays synchronized with `petition_sign`.
        let updated_map_id = core
            .canonical_map_manager
            .as_ref()
            .and_then(|mgr| mgr.lock().ok())
            .and_then(|mut guard| {
                let mut found_map = None;
                guard.do_for_all_maps_mut(|managed| {
                    if found_map.is_some() {
                        return;
                    }
                    if let Some(owner_player) = managed.map_mut().get_typed_player_mut(owner_guid)
                        && let Some(item) = owner_player
                            .inventory_runtime_mut_like_cpp()
                            .item_objects_mut()
                            .get_mut(&packet.petition_guid)
                    {
                        item.set_petition_num_signatures(signs as u32);
                        found_map = Some(managed.map_id() as u16);
                    }
                });
                found_map
            });
        if let Some(map_id) = updated_map_id {
            let update_pkt = wow_packet::packets::update::UpdateObject::item_enchantment_update(
                packet.petition_guid,
                map_id,
                0,
                packet.petition_guid.counter() as i32,
                signs as u32,
                0,
                None,
            );
            let _ = wow_world_core::session::directory::send_online_packet_from_core_like_cpp(
                core,
                owner_guid,
                update_pkt.to_bytes(),
            );
        }
    }

    /// CMSG_DECLINE_PETITION — record the represented decline evidence.
    pub fn handle_decline_petition(&mut self, mut pkt: WorldPacket) {
        let packet = match DeclinePetition::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DeclinePetition parse failed: {error}"
                );
                return;
            }
        };

        #[cfg(any(test, feature = "test-fixtures"))]
        self.social
            .record_represented_decline_petition_for_test_like_cpp(
                crate::RepresentedDeclinePetitionLikeCpp {
                    petition_guid: packet.petition_guid,
                },
            );
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let _ = packet.petition_guid;
    }

    /// CMSG_QUERY_PETITION — record the evidence and answer not-found.
    pub fn handle_query_petition(&mut self, mut pkt: WorldPacket) {
        let packet = match QueryPetition::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "QueryPetition parse failed: {error}"
                );
                return;
            }
        };

        #[cfg(any(test, feature = "test-fixtures"))]
        self.social
            .record_represented_query_petition_for_test_like_cpp(
                crate::RepresentedQueryPetitionLikeCpp {
                    petition_id: packet.petition_id,
                    item_guid: packet.item_guid,
                },
            );
        #[cfg(not(any(test, feature = "test-fixtures")))]
        let _ = (packet.petition_id, packet.item_guid);

        if let Some(petition) = self
            .hub
            .shared()
            .core
            .directory
            .guild_registry
            .as_ref()
            .and_then(|reg| reg.get_petition(&packet.item_guid))
        {
            self.hub.shared().core.send_packet_realm(
                &wow_packet::packets::guild::QueryPetitionFoundResponse {
                    petition_id: petition.petition_id() as u32,
                    petitioner: petition.owner_guid,
                    min_signatures: wow_social::guild::DEFAULT_MIN_PETITION_SIGNS as i32,
                    max_signatures: wow_social::guild::DEFAULT_MIN_PETITION_SIGNS as i32,
                    title: petition.title,
                    body_text: String::new(),
                    static_type: 0,
                },
            );
            return;
        }

        self.hub
            .shared()
            .core
            .send_packet(&QueryPetitionResponse::not_found_like_cpp(packet.item_guid));
    }

    /// CMSG_CAN_DUEL — validate a duel request and answer the client.
    pub fn handle_can_duel(&mut self, mut pkt: WorldPacket) {
        let packet = match CanDuel::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "CanDuel parse failed: {error}"
                );
                return;
            }
        };

        self.social.handle_can_duel_like_cpp(
            &mut self.hub,
            packet.target_guid,
            packet.to_the_death,
        );
    }

    /// CMSG_DUEL_RESPONSE — accept or cancel a represented duel request.
    pub fn handle_duel_response(&mut self, mut pkt: WorldPacket) {
        let packet = match DuelResponse::read(&mut pkt) {
            Ok(packet) => packet,
            Err(error) => {
                warn!(
                    account = self.hub.shared().core.account_id,
                    "DuelResponse parse failed: {error}"
                );
                return;
            }
        };

        if packet.accepted && !packet.forfeited {
            let _ = self.handle_duel_accepted_like_cpp(packet.arbiter_guid);
        } else {
            self.social.handle_duel_cancelled_like_cpp(&mut self.hub);
        }
    }

    fn handle_duel_accepted_like_cpp(&mut self, arbiter_guid: ObjectGuid) -> bool {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return false;
        };
        if resolved_represented_duel_arbiter_guid_like_cpp(self.hub.shared(), self.social)
            != Some(Some(arbiter_guid))
        {
            return false;
        }

        let Some(duel) = self
            .social
            .represented_current_duel_info_like_cpp(&mut self.hub)
        else {
            return false;
        };
        if duel.state != PlayerDuelStateLikeCpp::Challenged {
            return false;
        }
        // C++ `WorldSession::HandleDuelAccepted` (`DuelHandler.cpp:61`):
        // the duel initiator cannot accept their own duel challenge.
        let is_initiator = self
            .hub
            .shared()
            .core
            .mutate_canonical_player_by_guid_like_cpp(player_guid, |player| {
                player
                    .duel_runtime_like_cpp()
                    .is_some_and(|rt| rt.initiator == player_guid)
            })
            .unwrap_or(false);
        if is_initiator {
            return false;
        }

        let opponent_guid = duel.opponent;
        let Some(opponent_duel) = self
            .social
            .represented_duel_opponent_info_like_cpp(&mut self.hub, opponent_guid)
        else {
            return false;
        };
        if opponent_duel.opponent != player_guid {
            return false;
        }

        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        if !wow_world_entities::begin_duel_countdown_from_core_like_cpp(
            self.hub.shared().core,
            player_guid,
            opponent_guid,
            now_secs,
        ) {
            set_represented_duel_state_like_cpp(
                &mut self.hub,
                player_guid,
                opponent_guid,
                PlayerDuelStateLikeCpp::Countdown,
            );
            set_represented_duel_state_like_cpp(
                &mut self.hub,
                opponent_guid,
                player_guid,
                PlayerDuelStateLikeCpp::Countdown,
            );
        }

        let packet_bytes = DuelCountdown {
            countdown_ms: duel_countdown_ms_like_cpp(),
        }
        .to_bytes();
        self.hub.shared().core.send_raw_packet(&packet_bytes);
        self.social
            .send_represented_duel_countdown_to_opponent_like_cpp(
                self.hub.shared(),
                opponent_guid,
                packet_bytes,
            );
        #[cfg(any(test, feature = "test-fixtures"))]
        self.social
            .record_represented_duel_accept_for_test_like_cpp(
                crate::RepresentedDuelAcceptedLikeCpp {
                    opponent_guid,
                    arbiter_guid,
                    countdown_ms: duel_countdown_ms_like_cpp(),
                },
            );
        true
    }
}

/// C++ `DUEL_COUNTDOWN` before `SMSG_DUEL_COUNTDOWN`.
fn duel_countdown_ms_like_cpp() -> u32 {
    crate::DUEL_COUNTDOWN_MS_LIKE_CPP
}
