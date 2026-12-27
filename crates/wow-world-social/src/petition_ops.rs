// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild charter petition handlers (`PetitionsHandler.cpp`, Part-2 Waves P2.1d & P2.214 / #48).
//!
//! Covers `CMSG_PETITION_SHOW_LIST`, `CMSG_PETITION_BUY`, `CMSG_PETITION_SHOW_SIGNATURES`,
//! `CMSG_OFFER_PETITION`, `CMSG_TURN_IN_PETITION`, and `CMSG_PETITION_RENAME_GUILD`.
//! Every server response is sent on `CONNECTION_TYPE_REALM` (`Opcodes.cpp`), while
//! charter item creation/destruction and copper VALUES flow via `UpdateObject`.

use std::sync::atomic::{AtomicI64, Ordering};

use tracing::warn;
use wow_constants::{BuyResult, InventoryResult, NPCFlags1};
use wow_core::guid::HighGuid;
use wow_core::{GameTime, ObjectGuid};
use wow_entities::{
    INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_END, INVENTORY_SLOT_ITEM_START, Item,
    PlayerInventoryItem,
};
use wow_packet::packets::guild::{
    OfferPetition, PetitionBuy, PetitionRenameGuild, PetitionRenameGuildResponse, PetitionShowList,
    PetitionShowSignatures, PetitionSignatureWire, ServerPetitionShowList,
    ServerPetitionShowSignatures, TurnInPetition, TurnInPetitionResult,
};
use wow_packet::packets::item::{
    InventoryChangeFailure, ItemInstance, ItemPushResult, ItemPushResultDisplayType,
};
use wow_packet::packets::misc::BuyFailed;
use wow_packet::packets::update::{ItemCreateData, ItemEnchantmentValuesUpdate, UpdateObject};
use wow_packet::{ClientPacket, ServerPacket, WorldPacket};
use wow_persistence::{
    BuyGuildPetitionPersistRequestLikeCpp, GuildCreatePersistRequestLikeCpp,
    GuildEventLogPersistRowLikeCpp, GuildPersistenceOutcomeLikeCpp,
    TurnInGuildPetitionPersistRequestLikeCpp,
};
use wow_social::guild::{
    DEFAULT_GUILD_CHARTER_COST_COPPER, DEFAULT_MIN_PETITION_SIGNS, GUILD_CHARTER_ITEM_ID_LIKE_CPP,
    GuildCommandError, GuildCommandType, GuildEventLogType, GuildPetition, PetitionTurnResult,
    default_guild_ranks_like_cpp, is_valid_charter_name_like_cpp,
};
use wow_world_core::session::directory::{
    online_who_players_from_core_like_cpp, send_realm_packet_to_guids_from_core_like_cpp,
};
use wow_world_core::session::state::hub_support::player_team_for_race_cpp;

use crate::guild_handlers::GuildHandlerCxLikeCpp;
use crate::guild_persistence::guild_rank_persist_row_like_cpp;

/// Monotonic low-GUID allocator for freshly purchased guild charter items (`5863`).
static PETITION_CHARTER_ITEM_DB_GUID: AtomicI64 = AtomicI64::new(0x5000_0000);

fn next_petition_charter_db_guid_like_cpp() -> i64 {
    PETITION_CHARTER_ITEM_DB_GUID.fetch_add(1, Ordering::Relaxed)
}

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

fn find_charter_backpack_slot_like_cpp(player: &wow_entities::Player) -> Option<u8> {
    let inv = player.inventory_runtime_like_cpp();
    (INVENTORY_SLOT_ITEM_START..INVENTORY_SLOT_ITEM_END)
        .find(|slot| !inv.inventory_items().contains_key(slot))
}

fn locate_player_item_by_guid_like_cpp(
    player: &wow_entities::Player,
    item_guid: ObjectGuid,
) -> Option<(u8, u8)> {
    let inv = player.inventory_runtime_like_cpp();
    for (&slot, rec) in inv.inventory_items() {
        if rec.guid == item_guid {
            return Some((INVENTORY_SLOT_BAG_0, slot));
        }
    }
    let item = inv.item_objects().get(&item_guid)?;
    let contained_in = item.data().contained_in;
    for (&bag_slot, bag_rec) in inv.inventory_items() {
        if bag_rec.guid == contained_in {
            return Some((bag_slot, item.slot()));
        }
    }
    None
}

impl GuildHandlerCxLikeCpp<'_> {
    /// `CMSG_PETITION_SHOW_LIST` (`PetitionsHandler.cpp:444-464`).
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
        if self.hub.shared().core.player_guid().is_none() {
            return;
        }
        if self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(
                req.petition_unit,
                NPCFlags1::PETITIONER.bits(),
                0,
            )
            .is_none()
        {
            return;
        }
        self.hub
            .shared()
            .core
            .send_packet_realm(&ServerPetitionShowList {
                unit: req.petition_unit,
                price: DEFAULT_GUILD_CHARTER_COST_COPPER,
            });
    }

    /// `CMSG_PETITION_BUY` (`PetitionsHandler.cpp:37-114`).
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

        // 1. Petitioner NPC check (`PetitionsHandler.cpp:42-47`).
        if self
            .hub
            .shared()
            .represented_npc_can_interact_with_like_cpp(req.unit, NPCFlags1::PETITIONER.bits(), 0)
            .is_none()
        {
            return;
        }

        // 2. Remove Feign Death (`PetitionsHandler.cpp:50-51`).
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

        // 3. Guild membership & name validation (`PetitionsHandler.cpp:57-70`).
        if reg.guild_id_for_player(&player_guid).is_some() {
            return;
        }
        if reg.get_by_name(&req.title).is_some() {
            self.send_guild_command_result(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameExistsS,
                &req.title,
            );
            return;
        }
        if !is_valid_charter_name_like_cpp(&req.title) {
            self.send_guild_command_result(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameInvalid,
                &req.title,
            );
            return;
        }

        // 4. Item template `5863` lookup (`PetitionsHandler.cpp:72-77`).
        let has_charter_template = self
            .hub
            .shared()
            .catalogs
            .item_store()
            .is_some_and(|store| store.get(GUILD_CHARTER_ITEM_ID_LIKE_CPP).is_some())
            || self
                .hub
                .shared()
                .catalogs
                .item_storage_template(GUILD_CHARTER_ITEM_ID_LIKE_CPP)
                .is_some();
        if !has_charter_template {
            self.hub.shared().core.send_packet(&BuyFailed {
                vendor_guid: ObjectGuid::EMPTY,
                muid: GUILD_CHARTER_ITEM_ID_LIKE_CPP as i32,
                reason: BuyResult::CantFindItem,
            });
            return;
        }

        // 5. Money & backpack slot verification (`PetitionsHandler.cpp:79-91`).
        let cost = u64::from(DEFAULT_GUILD_CHARTER_COST_COPPER);
        let Some((current_money, free_slot)) =
            self.hub.shared().core.with_owned_player_like_cpp(|player| {
                (player.money(), find_charter_backpack_slot_like_cpp(player))
            })
        else {
            return;
        };
        if current_money < cost {
            self.hub.shared().core.send_packet(&BuyFailed {
                vendor_guid: req.unit,
                muid: GUILD_CHARTER_ITEM_ID_LIKE_CPP as i32,
                reason: BuyResult::NotEnoughtMoney,
            });
            return;
        }
        let Some(dest_slot) = free_slot else {
            self.hub
                .shared()
                .core
                .send_packet_realm(&InventoryChangeFailure::error(InventoryResult::InvFull));
            return;
        };

        let account_id = self.hub.shared().core.account_id;
        let realm_id = self.hub.shared().core.realm_id;
        let race = self.hub.shared().player_race_like_cpp();
        let new_money = current_money - cost;
        let charter_db_guid = next_petition_charter_db_guid_like_cpp();
        let item_guid = ObjectGuid::create_item(realm_id, charter_db_guid);
        let stale_petition_guids_low: Vec<u64> = reg
            .get_petition_by_owner(&player_guid)
            .into_iter()
            .map(|p| p.item_guid.counter() as u64)
            .collect();

        // 6. COMMIT-fenced DB persistence strictly outside locks.
        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .buy_guild_petition_like_cpp(BuyGuildPetitionPersistRequestLikeCpp {
                    owner_guid_low: player_guid.counter() as u64,
                    petition_guid_low: charter_db_guid as u64,
                    item_entry: GUILD_CHARTER_ITEM_ID_LIKE_CPP,
                    bag_db_guid: 0,
                    slot: dest_slot,
                    new_money,
                    name: req.title.clone(),
                    stale_petition_guids_low,
                })
                .await;
            if outcome != GuildPersistenceOutcomeLikeCpp::Committed {
                warn!(
                    player = ?player_guid,
                    ?outcome,
                    "PetitionBuy: atomic DB commit failed; aborting without mutating player"
                );
                return;
            }
        }

        // 7. Apply canonical Player money deduction + item `5863` creation (`PetitionsHandler.cpp:93-100`).
        let petition_id = charter_db_guid as u32;
        let stored = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| {
                player.set_money(new_money);
                let mut charter = Item::new(0);
                charter.object_mut().create(item_guid);
                charter
                    .object_mut()
                    .set_entry(GUILD_CHARTER_ITEM_ID_LIKE_CPP);
                charter.set_owner_guid(player_guid);
                charter.set_contained_in(player_guid);
                charter.set_slot(dest_slot);
                charter.set_count(1);
                charter.set_petition_id(petition_id);
                let inv = player.inventory_runtime_mut_like_cpp();
                inv.store_item_object_like_cpp(charter);
                inv.store_item_in_slot_like_cpp(
                    dest_slot,
                    PlayerInventoryItem {
                        guid: item_guid,
                        entry_id: GUILD_CHARTER_ITEM_ID_LIKE_CPP,
                        db_guid: charter_db_guid as u64,
                        inventory_type: None,
                    },
                );
            })
            .is_some();
        if !stored {
            return;
        }

        // 8. Register petition in canonical `GuildRegistry` (also clears any stale owner petition).
        if let Err(err) = reg.add_petition(item_guid, player_guid, account_id, race, req.title) {
            self.send_guild_op_error(err);
            return;
        }

        // 9. Publish item create + money/slot VALUES + `SMSG_ITEM_PUSH_RESULT` outside locks.
        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        let mut enchantments = [ItemEnchantmentValuesUpdate::default(); 13];
        enchantments[0].id = petition_id as i32;
        let create_data = ItemCreateData {
            item_guid,
            entry_id: GUILD_CHARTER_ITEM_ID_LIKE_CPP as i32,
            owner_guid: player_guid,
            contained_in: player_guid,
            stack_count: 1,
            dynamic_flags: 0,
            durability: 0,
            max_durability: 0,
            random_properties_seed: 0,
            random_properties_id: 0,
            enchantments,
            gems: Vec::new(),
            context: 0,
            container_slots: 0,
            container_item_guids: [ObjectGuid::EMPTY; 36],
        };
        let core = self.hub.shared().core;
        core.send_packet(&UpdateObject::create_stored_items(
            vec![create_data],
            map_id,
        ));
        core.send_packet(&UpdateObject::player_money_update(
            player_guid,
            map_id,
            new_money,
            Some((dest_slot, item_guid)),
        ));
        core.send_packet_realm(&ItemPushResult {
            player_guid,
            slot: INVENTORY_SLOT_BAG_0,
            slot_in_bag: i32::from(dest_slot),
            item: ItemInstance {
                item_id: GUILD_CHARTER_ITEM_ID_LIKE_CPP as i32,
                ..Default::default()
            },
            quantity: 1,
            quantity_in_inventory: 1,
            item_guid,
            pushed: true,
            display_text: ItemPushResultDisplayType::Normal,
            created: false,
            ..Default::default()
        });
    }

    /// `CMSG_PETITION_SHOW_SIGNATURES` (`PetitionsHandler.cpp:116-132`).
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

    /// `CMSG_OFFER_PETITION` (`PetitionsHandler.cpp:322-353`).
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
        let Some(target) = online_who_players_from_core_like_cpp(core)
            .into_iter()
            .find(|p| p.guid == req.target_player)
        else {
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
        let owner_race = self.hub.shared().player_race_like_cpp();
        if player_team_for_race_cpp(owner_race) != player_team_for_race_cpp(target.race) {
            self.send_guild_command_result(
                GuildCommandType::CreateGuild,
                GuildCommandError::NotAllied,
                "",
            );
            return;
        }
        let owner_name = self.hub.shared().player_name_like_cpp().unwrap_or_default();
        if reg.guild_id_for_player(&req.target_player).is_some() {
            self.send_guild_command_result(
                GuildCommandType::InvitePlayer,
                GuildCommandError::AlreadyInGuildS,
                &owner_name,
            );
            return;
        }
        if reg.pending_invite_for(&req.target_player).is_some() {
            self.send_guild_command_result(
                GuildCommandType::InvitePlayer,
                GuildCommandError::AlreadyInvitedToGuildS,
                &owner_name,
            );
            return;
        }
        let sig_pkt = build_show_signatures_packet_like_cpp(&petition);
        send_realm_packet_to_guids_from_core_like_cpp(
            self.hub.shared().core,
            &[req.target_player],
            &sig_pkt.to_bytes(),
        );
    }

    /// `CMSG_PETITION_RENAME_GUILD` (`PetitionsHandler.cpp:188-222`).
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
        let (Some(player_guid), Some(reg)) = (
            self.hub.shared().core.player_guid(),
            self.hub.shared().core.directory.guild_registry.clone(),
        ) else {
            return;
        };

        // Player must hold the charter item (`PetitionsHandler.cpp:190-192`).
        let holds_charter = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                locate_player_item_by_guid_like_cpp(player, req.petition_guid).is_some()
            })
            .unwrap_or(false);
        if !holds_charter {
            return;
        }
        let Some(petition) = reg.get_petition(&req.petition_guid) else {
            return;
        };
        if petition.owner_guid != player_guid {
            return;
        }
        if reg.get_by_name(&req.new_guild_name).is_some() {
            self.send_guild_command_result(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameExistsS,
                &req.new_guild_name,
            );
            return;
        }
        if !is_valid_charter_name_like_cpp(&req.new_guild_name) {
            self.send_guild_command_result(
                GuildCommandType::CreateGuild,
                GuildCommandError::NameInvalid,
                &req.new_guild_name,
            );
            return;
        }

        if let Some(port) = self.guild_persistence_port() {
            let outcome = port
                .update_petition_name_like_cpp(
                    req.petition_guid.counter() as u64,
                    req.new_guild_name.clone(),
                )
                .await;
            if outcome != GuildPersistenceOutcomeLikeCpp::Committed {
                warn!(
                    petition = ?req.petition_guid,
                    ?outcome,
                    "PetitionRenameGuild: DB commit failed"
                );
                return;
            }
        }

        match reg.rename_petition(player_guid, req.petition_guid, &req.new_guild_name) {
            Ok(new_guild_name) => {
                self.hub
                    .shared()
                    .core
                    .send_packet_realm(&PetitionRenameGuildResponse {
                        petition_guid: req.petition_guid,
                        new_guild_name,
                    });
            }
            Err(err) => self.send_guild_op_error(err),
        }
    }

    /// `CMSG_TURN_IN_PETITION` (`PetitionsHandler.cpp:355-442`).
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

        // Player must physically hold the charter item (`PetitionsHandler.cpp:358-360`).
        let Some((charter_bag, charter_slot)) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                locate_player_item_by_guid_like_cpp(player, req.item)
            })
            .flatten()
        else {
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
        let guild_id = reg.allocate_guild_id_like_cpp();
        let default_ranks = default_guild_ranks_like_cpp();
        let initiate_rank_id = default_ranks.last().map_or(4, |r| r.rank_id);
        let eligible_signers: Vec<_> = petition
            .signatures
            .iter()
            .filter(|(_, signer_guid, _)| reg.guild_id_for_player(signer_guid).is_none())
            .cloned()
            .collect();

        // Atomic COMMIT fence: charter delete + petition delete + guild + ranks + members.
        if let Some(port) = self.guild_persistence_port() {
            let persist_req = TurnInGuildPetitionPersistRequestLikeCpp {
                petition_guid_low: req.item.counter() as u64,
                guild_create: GuildCreatePersistRequestLikeCpp {
                    guild_id,
                    name: petition.title.clone(),
                    leader_guid_low: player_guid.counter() as u64,
                    created_date: now,
                    ranks: default_ranks
                        .iter()
                        .map(guild_rank_persist_row_like_cpp)
                        .collect(),
                },
                signers: eligible_signers
                    .iter()
                    .enumerate()
                    .map(|(idx, (_, signer_guid, _))| {
                        (
                            signer_guid.counter() as u64,
                            initiate_rank_id,
                            Some(GuildEventLogPersistRowLikeCpp {
                                log_guid: (idx as u32) + 1,
                                event_type: GuildEventLogType::JoinGuild as u8,
                                player_guid_1_low: signer_guid.counter() as u64,
                                player_guid_2_low: 0,
                                new_rank: initiate_rank_id,
                                timestamp: now,
                            }),
                        )
                    })
                    .collect(),
            };
            let outcome = port.turn_in_guild_petition_like_cpp(persist_req).await;
            if outcome != GuildPersistenceOutcomeLikeCpp::Committed {
                warn!(
                    guild_id,
                    petition = ?req.item,
                    ?outcome,
                    "TurnInPetition: atomic DB commit failed; aborting without mutating state"
                );
                return;
            }
        }

        // Destroy charter item on canonical Player (`PetitionsHandler.cpp:408`).
        let coinage = self
            .hub
            .shared()
            .core
            .with_owned_player_mut_like_cpp(|player| {
                let inv = player.inventory_runtime_mut_like_cpp();
                if charter_bag == INVENTORY_SLOT_BAG_0 {
                    inv.remove_item_from_slot_like_cpp(charter_slot);
                }
                inv.remove_item_object_like_cpp(req.item);
                player.money()
            })
            .unwrap_or(0);
        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        self.hub
            .shared()
            .core
            .send_packet(&UpdateObject::destroy_objects(vec![req.item], map_id));
        if charter_bag == INVENTORY_SLOT_BAG_0 {
            self.hub
                .shared()
                .core
                .send_packet(&UpdateObject::player_money_update(
                    player_guid,
                    map_id,
                    coinage,
                    Some((charter_slot, ObjectGuid::EMPTY)),
                ));
        }

        // Create guild & register leader (`PetitionsHandler.cpp:411-422`).
        let leader_seed = self.current_member_seed_like_cpp(player_guid);
        let guild =
            match reg.create_guild_with_id_like_cpp(guild_id, &petition.title, leader_seed, now) {
                Ok(guild) => guild,
                Err(err) => {
                    self.send_guild_op_error(err);
                    return;
                }
            };
        self.set_canonical_player_guild_id(guild.id);
        self.send_guild_command_result(
            GuildCommandType::CreateGuild,
            GuildCommandError::Success,
            &guild.name,
        );

        // Admit all charter signers & sync online signers' canonical `guild_id`.
        let mut admitted_guids = Vec::new();
        for (_, signer_guid, signer_seed) in &eligible_signers {
            if reg
                .invite_member(player_guid, *signer_guid, &signer_seed.name, true, now)
                .is_ok()
                && reg.accept_invite(signer_seed.clone()).is_ok()
            {
                admitted_guids.push(*signer_guid);
            }
        }
        let realm_id = self.hub.shared().core.realm_id();
        if !admitted_guids.is_empty()
            && let Some(mgr) = self.hub.shared().core.canonical_map_manager.as_ref()
            && let Ok(mut guard) = mgr.lock()
        {
            guard.do_for_all_maps_mut(|managed| {
                for &signer_guid in &admitted_guids {
                    if let Some(player) = managed.map_mut().get_typed_player_mut(signer_guid) {
                        crate::guild::apply_player_in_guild_with_realm_like_cpp(
                            player, realm_id, guild.id,
                        );
                    }
                }
            });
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
