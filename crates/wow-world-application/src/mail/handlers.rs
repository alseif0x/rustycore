// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! All 8 C++ `MailHandler.cpp` client handlers on [`PlayerHandlerCxLikeCpp`] (#37).

use super::*;
use crate::player_handlers::PlayerHandlerCxLikeCpp;

impl<'a> PlayerHandlerCxLikeCpp<'a> {
    fn send_mail_result_like_cpp(
        &self,
        mail_id: u64,
        command: i32,
        error_code: i32,
        bag_result: i32,
        attach_id: u64,
        qty_in_inventory: i32,
    ) {
        self.publication_like_cpp()
            .send_packet_realm(&MailCommandResult {
                mail_id,
                command,
                error_code,
                bag_result,
                attach_id,
                qty_in_inventory,
            });
    }

    /// C++ `WorldSession::CanOpenMailBox` (`MailHandler.cpp:43-59`).
    fn can_open_mailbox_like_cpp(&self, mailbox_guid: ObjectGuid) -> bool {
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return false;
        };
        if mailbox_guid == player_guid {
            return self
                .hub
                .shared()
                .core
                .with_owned_player_like_cpp(Player::is_game_master_like_cpp)
                .unwrap_or(false);
        }
        if mailbox_guid.is_game_object() {
            let Some(manager) = self.hub.shared().core.canonical_map_manager.as_ref() else {
                return false;
            };
            let map_key = self
                .hub
                .shared()
                .core
                .current_canonical_player_map_key_like_cpp()
                .unwrap_or_else(|| {
                    wow_map::MapKey::new(u32::from(self.hub.shared().core.player_map_id_like_cpp()), 0)
                });
            let Ok(manager) = manager.lock() else {
                return false;
            };
            let Some(map) = manager.find_map(map_key.map_id, map_key.instance_id) else {
                return false;
            };
            let Some(player) = map.map().get_typed_player(player_guid) else {
                return false;
            };
            if !player.unit().world().object().is_in_world() {
                return false;
            }
            let Some(go) = map.map().get_typed_game_object(mailbox_guid) else {
                return false;
            };
            if u32::try_from(go.data().type_id).ok() != Some(GAMEOBJECT_TYPE_MAILBOX) {
                return false;
            }
            let dist = player
                .unit()
                .world()
                .position()
                .distance(&go.world().position());
            return dist <= INTERACTION_DISTANCE_MAILBOX_LIKE_CPP;
        }
        if mailbox_guid.is_any_type_creature() {
            return self
                .hub
                .shared()
                .trainer_npc_interaction_access_like_cpp()
                .represented_npc_can_interact_with_like_cpp(
                    mailbox_guid,
                    NPCFlags1::MAILBOX.bits(),
                    0,
                )
                .is_some();
        }
        false
    }

    fn publish_inventory_and_money_changes_like_cpp(
        &self,
        removed: &[(ObjectGuid, u8, u8)],
        stored: &[Item],
        merged: &[(ObjectGuid, u32)],
        coinage: Option<u64>,
    ) {
        let map_id = self.hub.shared().core.player_map_id_like_cpp();
        let publication = self.publication_like_cpp();

        if !removed.is_empty() {
            publication.send_packet(&UpdateObject::destroy_objects(
                removed.iter().map(|(guid, _, _)| *guid).collect(),
                map_id,
            ));
        }
        if !stored.is_empty() {
            let creates = stored
                .iter()
                .map(|item| {
                    let container_slots = self
                        .hub
                        .shared()
                        .catalogs
                        .item_storage_template(item.object().entry())
                        .map_or(0, |t| u32::from(t.container_slots));
                    item_create_data_from_item_like_cpp(item, container_slots)
                })
                .collect();
            publication.send_packet(&UpdateObject::create_stored_items(creates, map_id));
        }
        for (guid, count) in merged {
            publication.send_packet(&UpdateObject::item_stack_count_update(
                *guid, map_id, *count,
            ));
        }

        let mut inv_slot_changes = Vec::new();
        let mut visible_item_changes = Vec::new();
        let mut bag_slot_changes = Vec::new();
        for (_, bag, slot) in removed {
            if *bag == INVENTORY_SLOT_BAG_0 {
                inv_slot_changes.push((*slot, ObjectGuid::EMPTY));
                if *slot < EQUIPMENT_SLOT_END_LIKE_CPP {
                    visible_item_changes.push((*slot, 0i32, 0u16, 0u16));
                }
            } else {
                bag_slot_changes.push((*bag, *slot));
            }
        }
        for item in stored {
            if item.bag_slot() == INVENTORY_SLOT_BAG_0 {
                inv_slot_changes.push((item.slot(), item.object().guid()));
            } else {
                bag_slot_changes.push((item.bag_slot(), item.slot()));
            }
        }

        let access = self.hub.shared().core.owned_inventory_access_like_cpp();
        self.inventory
            .send_player_values_update_from_entity_bridge_with_access_like_cpp(
                &access,
                &publication,
                self.hub.shared().catalogs.items.store.as_ref(),
                self.hub.shared().catalogs.items.stats_store.as_ref(),
                &inv_slot_changes,
                &visible_item_changes,
                &[],
                &[],
                coinage,
            );
        for (bag, slot) in bag_slot_changes {
            self.inventory
                .send_bag_slot_values_update_like_cpp(self.hub.shared(), bag, slot);
        }
    }

    fn plan_store_mail_item_like_cpp(
        &self,
        player: &Player,
        item: &Item,
    ) -> Result<TradeStorePlanLikeCpp, (InventoryResult, u32)> {
        let catalogs = self.hub.shared().catalogs;
        let template_fn = |entry: u32| -> Option<ItemStorageTemplate> {
            catalogs.item_storage_template(entry)
        };
        let limit_fn = |category_id: u32| -> Option<ItemLimitCategoryTemplate> {
            catalogs
                .items
                .limit_category_store
                .as_ref()
                .and_then(|store| store.get(category_id))
                .map(|entry| ItemLimitCategoryTemplate {
                    id: entry.id,
                    quantity: entry.quantity,
                    flags: entry.flags,
                })
        };
        let trade_catalogs = TradeStoreCatalogsLikeCpp {
            template: &template_fn,
            limit_category: &limit_fn,
        };
        let mut plans = plan_trade_receive_like_cpp(player, &[], std::slice::from_ref(item), &trade_catalogs)?;
        plans
            .pop()
            .ok_or((InventoryResult::InternalBagError, item.object().entry()))
    }

    /// `CMSG_SEND_MAIL` (`MailHandler.cpp:61-315`).
    pub async fn handle_send_mail(&mut self, mut pkt: WorldPacket) {
        let req = match SendMail::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "SendMail parse failed: {error}"
                );
                return;
            }
        };

        if !self.can_open_mailbox_like_cpp(req.mailbox) {
            return;
        }
        let Some(sender_guid) = self.hub.shared().core.player_guid() else {
            return;
        };

        if req.target.trim().is_empty() {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                mail_response_result::MAIL_ERR_RECIPIENT_NOT_FOUND,
                0,
                0,
                0,
            );
            return;
        }

        if req.subject.len() > MAX_MAIL_SUBJECT_LEN_LIKE_CPP
            || req.body.len() > MAX_MAIL_BODY_LEN_LIKE_CPP
            || req.send_money < 0
            || req.cod < 0
            || (req.send_money > 0 && req.cod > 0)
            || (req.cod > 0 && req.attachments.is_empty())
        {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                0,
                0,
                0,
            );
            return;
        }

        if req.attachments.len() > MAX_CLIENT_MAIL_ITEMS_LIKE_CPP {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                mail_response_result::MAIL_ERR_TOO_MANY_ATTACHMENTS,
                0,
                0,
                0,
            );
            return;
        }

        let normalized_target = normalize_player_name_like_cpp(&req.target);
        let mail_port = self.lifecycle.player_mail_persistence_port_like_cpp();
        let realm_id = self.hub.shared().core.realm_id();

        let (receiver_guid, receiver_account_id, receiver_race, receiver_mail_count) =
            if let Some(online) =
                wow_world_core::session::directory::online_mail_recipient_by_name_from_core_like_cpp(
                    self.hub.shared().core,
                    &normalized_target,
                )
            {
                (
                    online.guid,
                    online.account_id,
                    online.race,
                    online.mail_count,
                )
            } else if let Some(port) = mail_port.as_ref() {
                match port
                    .lookup_recipient_by_name_like_cpp(normalized_target.clone())
                    .await
                {
                    Ok(Some(row)) => (
                        ObjectGuid::create_player(realm_id, row.guid_low as i64),
                        row.account_id,
                        row.race,
                        row.mail_count as usize,
                    ),
                    Ok(None) => {
                        self.send_mail_result_like_cpp(
                            0,
                            mail_response_type::MAIL_SEND,
                            mail_response_result::MAIL_ERR_RECIPIENT_NOT_FOUND,
                            0,
                            0,
                            0,
                        );
                        return;
                    }
                    Err(error) => {
                        tracing::warn!("lookup_recipient_by_name failed: {error}");
                        self.send_mail_result_like_cpp(
                            0,
                            mail_response_type::MAIL_SEND,
                            mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                            0,
                            0,
                            0,
                        );
                        return;
                    }
                }
            } else {
                self.send_mail_result_like_cpp(
                    0,
                    mail_response_type::MAIL_SEND,
                    mail_response_result::MAIL_ERR_RECIPIENT_NOT_FOUND,
                    0,
                    0,
                    0,
                );
                return;
            };

        if receiver_guid == sender_guid {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                mail_response_result::MAIL_ERR_CANNOT_SEND_TO_SELF,
                0,
                0,
                0,
            );
            return;
        }

        let sender_account_id = self.hub.shared().core.account_id;
        let same_account = sender_account_id == receiver_account_id;

        let Some((sender_money, sender_race, sender_is_gm)) =
            self.hub
                .shared()
                .core
                .with_owned_player_like_cpp(|player| {
                    (
                        player.money(),
                        player.unit().data().race,
                        player.is_game_master_like_cpp(),
                    )
                })
        else {
            return;
        };

        if !sender_is_gm
            && race_is_alliance_like_cpp(sender_race) != race_is_alliance_like_cpp(receiver_race)
        {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                mail_response_result::MAIL_ERR_NOT_YOUR_TEAM,
                0,
                0,
                0,
            );
            return;
        }

        if receiver_mail_count >= MAX_MAILBOX_CAPACITY_LIKE_CPP {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                mail_response_result::MAIL_ERR_RECIPIENT_CAP_REACHED,
                0,
                0,
                0,
            );
            return;
        }

        let send_money = req.send_money as u64;
        let cod = req.cod as u64;
        let postage = MAIL_POSTAGE_COST_COPPER_LIKE_CPP
            .saturating_mul(req.attachments.len().max(1) as u64);
        let Some(req_money) = send_money.checked_add(postage) else {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                mail_response_result::MAIL_ERR_NOT_ENOUGH_MONEY,
                0,
                0,
                0,
            );
            return;
        };
        if sender_money < req_money {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                mail_response_result::MAIL_ERR_NOT_ENOUGH_MONEY,
                0,
                0,
                0,
            );
            return;
        }

        // Validate every attachment on the sender's canonical Player before mutating anything.
        let mut seen_guids = HashSet::with_capacity(req.attachments.len());
        let mut attachment_guids = Vec::with_capacity(req.attachments.len());
        for att in &req.attachments {
            if att.item_guid.is_empty() || !seen_guids.insert(att.item_guid) {
                self.send_mail_result_like_cpp(
                    0,
                    mail_response_type::MAIL_SEND,
                    mail_response_result::MAIL_ERR_MAIL_ATTACHMENT_INVALID,
                    0,
                    0,
                    0,
                );
                return;
            }
            attachment_guids.push(att.item_guid);
        }

        let validation_err: Option<(i32, i32)> = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let runtime = player.inventory_runtime_like_cpp();
                for guid in &attachment_guids {
                    let Some(item) = runtime.item_objects().get(guid) else {
                        return Some((
                            mail_response_result::MAIL_ERR_EQUIP_ERROR,
                            InventoryResult::ItemNotFound as i32,
                        ));
                    };
                    if item.is_equipped() {
                        return Some((
                            mail_response_result::MAIL_ERR_EQUIP_ERROR,
                            InventoryResult::CantSwap as i32,
                        ));
                    }
                    if let Some(bag) = player
                        .inventory()
                        .bags
                        .get(usize::from(item.slot()))
                        .and_then(Option::as_ref)
                        && item.bag_slot() == INVENTORY_SLOT_BAG_0
                        && bag.bag_guid == *guid
                        && bag.slots[..usize::from(bag.bag_size)]
                            .iter()
                            .any(Option::is_some)
                    {
                        return Some((
                            mail_response_result::MAIL_ERR_EQUIP_ERROR,
                            InventoryResult::DestroyNonemptyBag as i32,
                        ));
                    }
                    let template = self
                        .hub
                        .shared()
                        .catalogs
                        .item_storage_template(item.object().entry());
                    let is_bta = template.is_some_and(|t| {
                        t.flags.contains(ItemFlags::IS_BOUND_TO_ACCOUNT)
                    });
                    if item.is_soul_bound() && !(is_bta && same_account) {
                        return Some((
                            mail_response_result::MAIL_ERR_EQUIP_ERROR,
                            InventoryResult::MailBoundItem as i32,
                        ));
                    }
                    if template.is_some_and(|t| t.flags.contains(ItemFlags::CONJURED)) {
                        return Some((
                            mail_response_result::MAIL_ERR_EQUIP_ERROR,
                            InventoryResult::MailBoundItem as i32,
                        ));
                    }
                    if cod > 0 && item.is_wrapped() {
                        return Some((mail_response_result::MAIL_ERR_CANT_SEND_WRAPPED_COD, 0));
                    }
                }
                None
            })
            .flatten();

        if let Some((err_code, bag_err)) = validation_err {
            self.send_mail_result_like_cpp(
                0,
                mail_response_type::MAIL_SEND,
                err_code,
                bag_err,
                0,
                0,
            );
            return;
        }

        let deliver_delay_secs = if same_account
            || sender_is_gm
            || (attachment_guids.is_empty() && send_money == 0)
        {
            0
        } else {
            MAIL_DEFAULT_DELIVERY_DELAY_SECS_LIKE_CPP
        };

        let mail_id = match allocate_mail_id_like_cpp(mail_port.as_ref()).await {
            Ok(id) => id,
            Err(error) => {
                tracing::warn!("allocate_mail_id failed: {error}");
                self.send_mail_result_like_cpp(
                    0,
                    mail_response_type::MAIL_SEND,
                    mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                    0,
                    0,
                    0,
                );
                return;
            }
        };

        let now = GameTime::now().as_secs() as i64;
        let deliver_time = now.saturating_add(deliver_delay_secs as i64);
        let expire_time = deliver_time.saturating_add(if cod > 0 {
            MAIL_EXPIRE_COD_SECS_LIKE_CPP as i64
        } else {
            MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP as i64
        });
        let checked = if req.body.is_empty() {
            mail_check_mask::MAIL_CHECK_MASK_NONE
        } else {
            mail_check_mask::MAIL_CHECK_MASK_HAS_BODY
        };
        let stationery = if req.stationery_id != 0 {
            req.stationery_id
        } else if sender_is_gm {
            mail_stationery::MAIL_STATIONERY_GM
        } else {
            mail_stationery::MAIL_STATIONERY_DEFAULT
        };
        let sender_money_after = sender_money - req_money;
        let sender_low = sender_guid.counter() as u64;
        let receiver_low = receiver_guid.counter() as u64;

        // Commit-before-apply persistence fence.
        if let Some(port) = mail_port.as_ref() {
            let mail_row = MailInsertRowLikeCpp {
                mail_id,
                message_type: mail_message_type::MAIL_NORMAL,
                stationery: stationery as i8,
                mail_template_id: 0,
                sender: sender_low,
                receiver: receiver_low,
                subject: req.subject.clone(),
                body: req.body.clone(),
                has_items: !attachment_guids.is_empty(),
                expire_time,
                deliver_time,
                money: send_money,
                cod,
                checked: checked as u8,
            };
            let item_transfers = attachment_guids
                .iter()
                .map(|guid| MailSendItemTransferLikeCpp {
                    item_guid: guid.counter() as u64,
                    from_owner_guid: sender_low,
                    to_owner_guid: receiver_low,
                    delete_from_sender_inventory: true,
                })
                .collect();
            let persist_req = MailSendPersistenceRequestLikeCpp {
                mail: mail_row,
                items: item_transfers,
                sender_money_after: Some((sender_low, sender_money_after)),
            };
            match port.persist_send_mail_like_cpp(persist_req).await {
                MailPersistenceOutcomeLikeCpp::Committed => {}
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    tracing::warn!("persist_send_mail failed: {reason}");
                    self.send_mail_result_like_cpp(
                        0,
                        mail_response_type::MAIL_SEND,
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                        0,
                        0,
                    );
                    return;
                }
            }
        }

        // Apply committed state on sender's canonical Player.
        let mut removed_positions = Vec::with_capacity(attachment_guids.len());
        let mut attached_items = Vec::with_capacity(attachment_guids.len());
        let mut mail_item_records = Vec::with_capacity(attachment_guids.len());

        let applied = self
            .hub
            .core
            .with_owned_player_mut_like_cpp(|player| {
                for guid in &attachment_guids {
                    if let Some(mut taken) = player.trade_take_item_like_cpp(*guid) {
                        removed_positions.push((*guid, taken.bag, taken.slot));
                        taken.item.set_owner_guid(receiver_guid);
                        taken.item.set_contained_in(receiver_guid);
                        mail_item_records.push(PlayerMailItemRecord {
                            item_guid: taken.item.object().guid().counter() as u64,
                            item_entry: taken.item.object().entry(),
                        });
                        attached_items.push(taken.item);
                    }
                }
                player.set_money(sender_money_after);
            })
            .is_some();

        if !applied {
            return;
        }

        self.publish_inventory_and_money_changes_like_cpp(
            &removed_positions,
            &[],
            &[],
            Some(sender_money_after),
        );

        let mail_record = PlayerMailRecord {
            mail_id,
            message_type: mail_message_type::MAIL_NORMAL,
            sender: sender_low,
            receiver: receiver_low,
            template_id: None,
            deliver_time: deliver_time.max(0) as u64,
            expire_time: expire_time.max(0) as u64,
            checked_flags: checked,
            stationery_id: stationery,
            subject: req.subject,
            body: req.body,
            money: send_money,
            cod,
            items: mail_item_records,
            state: mail_state::MAIL_STATE_UNCHANGED,
        };

        let _ = wow_world_core::session::directory::deliver_online_mail_from_core_like_cpp(
            self.hub.shared().core,
            receiver_guid,
            mail_record,
            attached_items,
            deliver_delay_secs as f32,
        );

        self.send_mail_result_like_cpp(
            0,
            mail_response_type::MAIL_SEND,
            mail_response_result::MAIL_OK,
            0,
            0,
            0,
        );
    }

    /// `CMSG_MAIL_GET_LIST` (`MailHandler.cpp:317-370`).
    pub async fn handle_get_mail_list(&mut self, mut pkt: WorldPacket) {
        let req = match MailGetList::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "MailGetList parse failed: {error}"
                );
                return;
            }
        };

        if !self.can_open_mailbox_like_cpp(req.mailbox) {
            return;
        }

        let now = GameTime::now().as_secs() as i64;
        let realm_id = self.hub.shared().core.realm_id();

        let response = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let mut total_num_records: i32 = 0;
                let mut mails = Vec::new();
                for mail in player.mails_like_cpp() {
                    if mail.state == mail_state::MAIL_STATE_DELETED {
                        continue;
                    }
                    if mail.deliver_time as i64 > now {
                        continue;
                    }
                    total_num_records += 1;
                    if mails.len() >= MAIL_LIST_MAX_DISPLAY_LIKE_CPP {
                        continue;
                    }

                    let (sender_character, alt_sender_id) =
                        if mail.message_type == mail_message_type::MAIL_NORMAL {
                            (
                                ObjectGuid::create_player(realm_id, mail.sender as i64),
                                0u32,
                            )
                        } else {
                            (ObjectGuid::EMPTY, mail.sender as u32)
                        };

                    let mut attachments = Vec::with_capacity(mail.items.len());
                    for (pos, rec) in mail.items.iter().enumerate() {
                        if let Some(item) = player.mail_item_like_cpp(rec.item_guid) {
                            attachments.push(item_to_mail_attached_item_like_cpp(
                                pos as u8,
                                item,
                                rec.item_entry,
                            ));
                        } else {
                            attachments.push(MailAttachedItem {
                                position: pos as u8,
                                attach_id: rec.item_guid,
                                item: ItemInstance {
                                    item_id: rec.item_entry as i32,
                                    ..Default::default()
                                },
                                count: 1,
                                unlocked: true,
                                ..Default::default()
                            });
                        }
                    }

                    let days_left =
                        (mail.expire_time as i64 - now) as f32 / (MAIL_DAY_SECS_LIKE_CPP as f32);

                    mails.push(MailListEntry {
                        mail_id: mail.mail_id,
                        sender_type: mail.message_type,
                        sender_character,
                        alt_sender_id,
                        cod: mail.cod,
                        stationery_id: mail.stationery_id,
                        sent_money: mail.money,
                        flags: mail.checked_flags as i32,
                        days_left,
                        mail_template_id: mail.template_id.unwrap_or(0) as i32,
                        subject: mail.subject.clone(),
                        body: mail.body.clone(),
                        attachments,
                    });
                }
                MailListResult {
                    total_num_records,
                    mails,
                }
            })
            .unwrap_or_default();

        self.publication_like_cpp().send_packet_realm(&response);
    }

    /// `CMSG_MAIL_MARK_AS_READ` (`MailHandler.cpp:372-406`).
    pub async fn handle_mail_mark_as_read(&mut self, mut pkt: WorldPacket) {
        let req = match MailMarkAsRead::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "MailMarkAsRead parse failed: {error}"
                );
                return;
            }
        };

        if !self.can_open_mailbox_like_cpp(req.mailbox) {
            return;
        }

        let now = GameTime::now().as_secs() as i64;
        let Some(planned) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let mail = player.mail_by_id_like_cpp(req.mail_id)?;
                if mail.state == mail_state::MAIL_STATE_DELETED {
                    return None;
                }
                let new_checked = mail.checked_flags | mail_check_mask::MAIL_CHECK_MASK_READ;
                let mut new_expire = mail.expire_time as i64;
                if mail.template_id.unwrap_or(0) == 0
                    && mail.cod == 0
                    && mail.items.is_empty()
                    && mail.money == 0
                {
                    let three_days = now.saturating_add(MAIL_EXPIRE_COD_SECS_LIKE_CPP as i64);
                    if new_expire > three_days {
                        new_expire = three_days;
                    }
                }
                Some((
                    !mail.items.is_empty(),
                    new_expire,
                    mail.deliver_time as i64,
                    mail.money,
                    mail.cod,
                    new_checked,
                ))
            })
            .flatten()
        else {
            return;
        };

        let (has_items, new_expire, deliver_time, money, cod, new_checked) = planned;
        if let Some(port) = self.lifecycle.player_mail_persistence_port_like_cpp() {
            match port
                .persist_update_mail_state_like_cpp(
                    MailStateUpdatePersistenceRequestLikeCpp::Update {
                        mail_id: req.mail_id,
                        has_items,
                        expire_time: new_expire,
                        deliver_time,
                        money,
                        cod,
                        checked: new_checked as u8,
                    },
                )
                .await
            {
                MailPersistenceOutcomeLikeCpp::Committed => {}
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    tracing::warn!("persist_update_mail_state(mark_as_read) failed: {reason}");
                    return;
                }
            }
        }

        self.hub.core.with_owned_player_mut_like_cpp(|player| {
            if let Some(mail) = player.mail_by_id_mut_like_cpp(req.mail_id) {
                mail.checked_flags = new_checked;
                mail.expire_time = new_expire.max(0) as u64;
                mail.state = mail_state::MAIL_STATE_CHANGED;
            }
        });
    }

    /// `CMSG_MAIL_DELETE` (`MailHandler.cpp:408-437`).
    pub async fn handle_mail_delete(&mut self, mut pkt: WorldPacket) {
        let req = match MailDelete::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "MailDelete parse failed: {error}"
                );
                return;
            }
        };

        let Some(cod) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let mail = player.mail_by_id_like_cpp(req.mail_id)?;
                if mail.state == mail_state::MAIL_STATE_DELETED {
                    return None;
                }
                Some(mail.cod)
            })
            .flatten()
        else {
            return;
        };

        // C++ MailHandler.cpp:424 — cannot delete a COD mail; player must return or pay it.
        if cod > 0 {
            self.send_mail_result_like_cpp(
                req.mail_id,
                mail_response_type::MAIL_DELETED,
                mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                0,
                0,
                0,
            );
            return;
        }

        if let Some(port) = self.lifecycle.player_mail_persistence_port_like_cpp() {
            match port
                .persist_update_mail_state_like_cpp(
                    MailStateUpdatePersistenceRequestLikeCpp::Delete {
                        mail_id: req.mail_id,
                    },
                )
                .await
            {
                MailPersistenceOutcomeLikeCpp::Committed => {}
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    tracing::warn!("persist_update_mail_state(delete) failed: {reason}");
                    self.send_mail_result_like_cpp(
                        req.mail_id,
                        mail_response_type::MAIL_DELETED,
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                        0,
                        0,
                    );
                    return;
                }
            }
        }

        self.hub.core.with_owned_player_mut_like_cpp(|player| {
            if let Some(removed) = player.remove_mail_like_cpp(req.mail_id) {
                for item in &removed.items {
                    let _ = player.remove_mail_item_like_cpp(item.item_guid);
                }
            }
        });

        self.send_mail_result_like_cpp(
            req.mail_id,
            mail_response_type::MAIL_DELETED,
            mail_response_result::MAIL_OK,
            0,
            0,
            0,
        );
    }

    /// `CMSG_MAIL_RETURN_TO_SENDER` (`MailHandler.cpp:439-504`).
    pub async fn handle_mail_return_to_sender(&mut self, mut pkt: WorldPacket) {
        let req = match MailReturnToSender::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "MailReturnToSender parse failed: {error}"
                );
                return;
            }
        };

        let Some(receiver_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let realm_id = self.hub.shared().core.realm_id();

        let Some(mail_snapshot) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let mail = player.mail_by_id_like_cpp(req.mail_id)?;
                if mail.state == mail_state::MAIL_STATE_DELETED
                    || mail.deliver_time as i64 > now
                {
                    return None;
                }
                Some(mail.clone())
            })
            .flatten()
        else {
            self.send_mail_result_like_cpp(
                req.mail_id,
                mail_response_type::MAIL_RETURNED_TO_SENDER,
                mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                0,
                0,
                0,
            );
            return;
        };

        if mail_snapshot.message_type != mail_message_type::MAIL_NORMAL
            || mail_snapshot.sender == 0
            || (mail_snapshot.checked_flags & mail_check_mask::MAIL_CHECK_MASK_RETURNED) != 0
        {
            self.send_mail_result_like_cpp(
                req.mail_id,
                mail_response_type::MAIL_RETURNED_TO_SENDER,
                mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                0,
                0,
                0,
            );
            return;
        }

        let mail_port = self.lifecycle.player_mail_persistence_port_like_cpp();
        let new_mail_id = match allocate_mail_id_like_cpp(mail_port.as_ref()).await {
            Ok(id) => id,
            Err(error) => {
                tracing::warn!("allocate_mail_id(return) failed: {error}");
                self.send_mail_result_like_cpp(
                    req.mail_id,
                    mail_response_type::MAIL_RETURNED_TO_SENDER,
                    mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                    0,
                    0,
                    0,
                );
                return;
            }
        };

        let original_sender_low = mail_snapshot.sender;
        let original_sender_guid = ObjectGuid::create_player(realm_id, original_sender_low as i64);
        let return_checked = mail_check_mask::MAIL_CHECK_MASK_RETURNED
            | if mail_snapshot.body.is_empty() {
                0
            } else {
                mail_check_mask::MAIL_CHECK_MASK_HAS_BODY
            };
        let expire_time = now.saturating_add(MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP as i64);
        let item_guids: Vec<u64> = mail_snapshot.items.iter().map(|i| i.item_guid).collect();

        if let Some(port) = mail_port.as_ref() {
            let return_row = MailInsertRowLikeCpp {
                mail_id: new_mail_id,
                message_type: mail_message_type::MAIL_NORMAL,
                stationery: mail_snapshot.stationery_id as i8,
                mail_template_id: mail_snapshot.template_id.unwrap_or(0) as u16,
                sender: receiver_guid.counter() as u64,
                receiver: original_sender_low,
                subject: mail_snapshot.subject.clone(),
                body: mail_snapshot.body.clone(),
                has_items: !item_guids.is_empty(),
                expire_time,
                deliver_time: now,
                money: mail_snapshot.money,
                cod: 0,
                checked: return_checked as u8,
            };
            let persist_req = MailReturnPersistenceRequestLikeCpp {
                original_mail_id: req.mail_id,
                return_mail: Some(return_row),
                item_guids: item_guids.clone(),
            };
            match port.persist_return_mail_like_cpp(persist_req).await {
                MailPersistenceOutcomeLikeCpp::Committed => {}
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    tracing::warn!("persist_return_mail failed: {reason}");
                    self.send_mail_result_like_cpp(
                        req.mail_id,
                        mail_response_type::MAIL_RETURNED_TO_SENDER,
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                        0,
                        0,
                    );
                    return;
                }
            }
        }

        let mut returned_items = Vec::with_capacity(item_guids.len());
        self.hub.core.with_owned_player_mut_like_cpp(|player| {
            let _ = player.remove_mail_like_cpp(req.mail_id);
            for item_guid in &item_guids {
                if let Some(mut item) = player.remove_mail_item_like_cpp(*item_guid) {
                    item.set_owner_guid(original_sender_guid);
                    item.set_contained_in(original_sender_guid);
                    returned_items.push(item);
                }
            }
        });

        let return_record = PlayerMailRecord {
            mail_id: new_mail_id,
            message_type: mail_message_type::MAIL_NORMAL,
            sender: receiver_guid.counter() as u64,
            receiver: original_sender_low,
            template_id: mail_snapshot.template_id,
            deliver_time: now.max(0) as u64,
            expire_time: expire_time.max(0) as u64,
            checked_flags: return_checked,
            stationery_id: mail_snapshot.stationery_id,
            subject: mail_snapshot.subject,
            body: mail_snapshot.body,
            money: mail_snapshot.money,
            cod: 0,
            items: mail_snapshot.items,
            state: mail_state::MAIL_STATE_UNCHANGED,
        };

        let _ = wow_world_core::session::directory::deliver_online_mail_from_core_like_cpp(
            self.hub.shared().core,
            original_sender_guid,
            return_record,
            returned_items,
            0.0,
        );

        self.send_mail_result_like_cpp(
            req.mail_id,
            mail_response_type::MAIL_RETURNED_TO_SENDER,
            mail_response_result::MAIL_OK,
            0,
            0,
            0,
        );
    }

    /// `CMSG_MAIL_TAKE_MONEY` (`MailHandler.cpp:587-646`).
    pub async fn handle_mail_take_money(&mut self, mut pkt: WorldPacket) {
        let req = match MailTakeMoney::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "MailTakeMoney parse failed: {error}"
                );
                return;
            }
        };

        if !self.can_open_mailbox_like_cpp(req.mailbox) {
            return;
        }
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;

        let Some((player_money, mail)) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let mail = player.mail_by_id_like_cpp(req.mail_id)?;
                if mail.state == mail_state::MAIL_STATE_DELETED
                    || mail.deliver_time as i64 > now
                {
                    return None;
                }
                Some((player.money(), mail.clone()))
            })
            .flatten()
        else {
            return;
        };

        if mail.money == 0 || (req.money != 0 && req.money != mail.money) {
            return;
        }

        if mail.money > MAX_MONEY_AMOUNT || player_money > MAX_MONEY_AMOUNT - mail.money {
            self.send_mail_result_like_cpp(
                req.mail_id,
                mail_response_type::MAIL_MONEY_TAKEN,
                mail_response_result::MAIL_ERR_EQUIP_ERROR,
                InventoryResult::TooMuchGold as i32,
                0,
                0,
            );
            return;
        }

        let money_after = player_money + mail.money;
        let new_checked = mail.checked_flags | mail_check_mask::MAIL_CHECK_MASK_READ;

        if let Some(port) = self.lifecycle.player_mail_persistence_port_like_cpp() {
            let persist_req = MailTakeMoneyPersistenceRequestLikeCpp {
                mail_id: req.mail_id,
                receiver_guid: player_guid.counter() as u64,
                receiver_money_after: money_after,
                has_items: !mail.items.is_empty(),
                expire_time: mail.expire_time as i64,
                deliver_time: mail.deliver_time as i64,
                cod: mail.cod,
                checked: new_checked as u8,
            };
            match port.persist_take_money_like_cpp(persist_req).await {
                MailPersistenceOutcomeLikeCpp::Committed => {}
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    tracing::warn!("persist_take_money failed: {reason}");
                    self.send_mail_result_like_cpp(
                        req.mail_id,
                        mail_response_type::MAIL_MONEY_TAKEN,
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                        0,
                        0,
                    );
                    return;
                }
            }
        }

        self.hub.core.with_owned_player_mut_like_cpp(|player| {
            player.set_money(money_after);
            if let Some(m) = player.mail_by_id_mut_like_cpp(req.mail_id) {
                m.money = 0;
                m.checked_flags = new_checked;
                m.state = mail_state::MAIL_STATE_CHANGED;
            }
        });

        self.publish_inventory_and_money_changes_like_cpp(&[], &[], &[], Some(money_after));

        self.send_mail_result_like_cpp(
            req.mail_id,
            mail_response_type::MAIL_MONEY_TAKEN,
            mail_response_result::MAIL_OK,
            0,
            0,
            0,
        );
    }

    /// `CMSG_MAIL_TAKE_ITEM` (`MailHandler.cpp:506-585`).
    pub async fn handle_mail_take_item(&mut self, mut pkt: WorldPacket) {
        let req = match MailTakeItem::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "MailTakeItem parse failed: {error}"
                );
                return;
            }
        };

        if !self.can_open_mailbox_like_cpp(req.mailbox) {
            return;
        }
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let realm_id = self.hub.shared().core.realm_id();

        let planned = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let Some(mail) = player.mail_by_id_like_cpp(req.mail_id) else {
                    return Err((
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                    ));
                };
                if mail.state == mail_state::MAIL_STATE_DELETED
                    || mail.deliver_time as i64 > now
                {
                    return Err((
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                    ));
                }
                if !mail.items.iter().any(|it| it.item_guid == req.attach_id) {
                    return Err((
                        mail_response_result::MAIL_ERR_EQUIP_ERROR,
                        InventoryResult::ItemNotFound as i32,
                    ));
                }
                let Some(item) = player.mail_item_like_cpp(req.attach_id).cloned() else {
                    return Err((
                        mail_response_result::MAIL_ERR_EQUIP_ERROR,
                        InventoryResult::ItemNotFound as i32,
                    ));
                };
                let player_money = player.money();
                if mail.cod > 0 && player_money < mail.cod {
                    return Err((mail_response_result::MAIL_ERR_NOT_ENOUGH_MONEY, 0));
                }
                let store_plan = self
                    .plan_store_mail_item_like_cpp(player, &item)
                    .map_err(|(inv_err, _)| {
                        (mail_response_result::MAIL_ERR_EQUIP_ERROR, inv_err as i32)
                    })?;
                let (dest_bag_guid, dest_slot) = plan_first_destination_like_cpp(player, &store_plan);
                Ok((
                    player_money,
                    mail.clone(),
                    item,
                    store_plan,
                    dest_bag_guid,
                    dest_slot,
                ))
            });

        let (player_money, mail, item, store_plan, dest_bag_guid, dest_slot) = match planned {
            Some(Ok(tuple)) => tuple,
            Some(Err((err_code, bag_err))) => {
                self.send_mail_result_like_cpp(
                    req.mail_id,
                    mail_response_type::MAIL_ITEM_TAKEN,
                    err_code,
                    bag_err,
                    req.attach_id,
                    0,
                );
                return;
            }
            None => return,
        };

        let mail_port = self.lifecycle.player_mail_persistence_port_like_cpp();
        let has_items_after = mail.items.len() > 1;
        let new_checked = mail.checked_flags | mail_check_mask::MAIL_CHECK_MASK_READ;
        let receiver_money_after = (mail.cod > 0).then(|| player_money - mail.cod);

        let cod_payment = if mail.cod > 0 && mail.sender != 0 {
            let cod_mail_id = match allocate_mail_id_like_cpp(mail_port.as_ref()).await {
                Ok(id) => id,
                Err(error) => {
                    tracing::warn!("allocate_mail_id(cod) failed: {error}");
                    self.send_mail_result_like_cpp(
                        req.mail_id,
                        mail_response_type::MAIL_ITEM_TAKEN,
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                        req.attach_id,
                        0,
                    );
                    return;
                }
            };
            let cod_expire = now.saturating_add(MAIL_EXPIRE_DEFAULT_SECS_LIKE_CPP as i64);
            Some(MailInsertRowLikeCpp {
                mail_id: cod_mail_id,
                message_type: mail_message_type::MAIL_NORMAL,
                stationery: mail_stationery::MAIL_STATIONERY_DEFAULT as i8,
                mail_template_id: 0,
                sender: player_guid.counter() as u64,
                receiver: mail.sender,
                subject: mail.subject.clone(),
                body: String::new(),
                has_items: false,
                expire_time: cod_expire,
                deliver_time: now,
                money: mail.cod,
                cod: 0,
                checked: mail_check_mask::MAIL_CHECK_MASK_COD_PAYMENT as u8,
            })
        } else {
            None
        };

        if let Some(port) = mail_port.as_ref() {
            let persist_req = MailTakeItemPersistenceRequestLikeCpp {
                mail_id: req.mail_id,
                receiver_guid: player_guid.counter() as u64,
                item_guid: req.attach_id,
                dest_bag_guid,
                dest_slot,
                has_items_after,
                expire_time: mail.expire_time as i64,
                deliver_time: mail.deliver_time as i64,
                money_after: mail.money,
                checked: new_checked as u8,
                cod_payment_mail: cod_payment.clone(),
                receiver_money_after,
            };
            match port.persist_take_item_like_cpp(persist_req).await {
                MailPersistenceOutcomeLikeCpp::Committed => {}
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    tracing::warn!("persist_take_item failed: {reason}");
                    self.send_mail_result_like_cpp(
                        req.mail_id,
                        mail_response_type::MAIL_ITEM_TAKEN,
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                        req.attach_id,
                        0,
                    );
                    return;
                }
            }
        }

        let item_count = item.count() as i32;
        let inventory_type = self
            .hub
            .shared()
            .catalogs
            .item_storage_template(item.object().entry())
            .map(|t| t.inventory_type as u8);

        let mut stored_items = Vec::new();
        let mut merged_items = Vec::new();
        self.hub.core.with_owned_player_mut_like_cpp(|player| {
            let _ = player.remove_mail_item_like_cpp(req.attach_id);
            if let Some(m) = player.mail_by_id_mut_like_cpp(req.mail_id) {
                m.items.retain(|it| it.item_guid != req.attach_id);
                m.cod = 0;
                m.checked_flags = new_checked;
                m.state = mail_state::MAIL_STATE_CHANGED;
            }
            if let Some(new_money) = receiver_money_after {
                player.set_money(new_money);
            }
            let (stored, merged) =
                store_mail_item_with_plan_like_cpp(player, item, inventory_type, &store_plan);
            stored_items = stored;
            merged_items = merged;
        });

        self.publish_inventory_and_money_changes_like_cpp(
            &[],
            &stored_items,
            &merged_items,
            receiver_money_after,
        );

        if let Some(cod_row) = cod_payment {
            let original_sender_guid = ObjectGuid::create_player(realm_id, cod_row.receiver as i64);
            let cod_record = PlayerMailRecord {
                mail_id: cod_row.mail_id,
                message_type: cod_row.message_type,
                sender: cod_row.sender,
                receiver: cod_row.receiver,
                template_id: (cod_row.mail_template_id != 0)
                    .then_some(u32::from(cod_row.mail_template_id)),
                deliver_time: cod_row.deliver_time.max(0) as u64,
                expire_time: cod_row.expire_time.max(0) as u64,
                checked_flags: u32::from(cod_row.checked),
                stationery_id: i32::from(cod_row.stationery),
                subject: cod_row.subject,
                body: cod_row.body,
                money: cod_row.money,
                cod: 0,
                items: Vec::new(),
                state: mail_state::MAIL_STATE_UNCHANGED,
            };
            let _ = wow_world_core::session::directory::deliver_online_mail_from_core_like_cpp(
                self.hub.shared().core,
                original_sender_guid,
                cod_record,
                Vec::new(),
                0.0,
            );
        }

        self.send_mail_result_like_cpp(
            req.mail_id,
            mail_response_type::MAIL_ITEM_TAKEN,
            mail_response_result::MAIL_OK,
            0,
            req.attach_id,
            item_count,
        );
    }

    /// `CMSG_MAIL_CREATE_TEXT_ITEM` (`MailHandler.cpp:648-705`).
    pub async fn handle_mail_create_text_item(&mut self, mut pkt: WorldPacket) {
        let req = match MailCreateTextItem::read(&mut pkt) {
            Ok(req) => req,
            Err(error) => {
                tracing::warn!(
                    account = self.hub.shared().core.account_id,
                    "MailCreateTextItem parse failed: {error}"
                );
                return;
            }
        };

        if !self.can_open_mailbox_like_cpp(req.mailbox) {
            return;
        }
        let Some(player_guid) = self.hub.shared().core.player_guid() else {
            return;
        };
        let now = GameTime::now().as_secs() as i64;
        let realm_id = self.hub.shared().core.realm_id();

        let Some(mail) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let mail = player.mail_by_id_like_cpp(req.mail_id)?;
                if mail.state == mail_state::MAIL_STATE_DELETED
                    || mail.deliver_time as i64 > now
                {
                    return None;
                }
                Some(mail.clone())
            })
            .flatten()
        else {
            return;
        };

        if (mail.checked_flags & mail_check_mask::MAIL_CHECK_MASK_COPIED) != 0
            || mail.body.is_empty()
        {
            self.send_mail_result_like_cpp(
                req.mail_id,
                mail_response_type::MAIL_MADE_PERMANENT,
                mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                0,
                0,
                0,
            );
            return;
        }

        let item_guid = if let Some(generator) = self.item_guid_generator_like_cpp() {
            ObjectGuid::create_item(realm_id, generator.generate())
        } else {
            static FALLBACK_TEXT_ITEM_GUID_SEQ: AtomicU64 = AtomicU64::new(900_000_000);
            let low = FALLBACK_TEXT_ITEM_GUID_SEQ.fetch_add(1, Ordering::Relaxed) as i64;
            ObjectGuid::create_item(realm_id, low)
        };
        let mut text_item = Item::new(now);
        text_item.initialize_created_state(ItemCreateInfo {
            guid: item_guid,
            item_id: MAIL_BODY_ITEM_TEMPLATE_LIKE_CPP,
            context: ItemContext::None,
            owner: Some(player_guid),
            max_durability: 0,
            expiration: 0,
            spell_charges: [0; 5],
        });
        text_item.set_count(1);
        text_item.set_bonding(ItemBondingType::None);
        text_item.set_item_flag(ItemFieldFlags::READABLE);
        if mail.message_type == mail_message_type::MAIL_NORMAL {
            text_item.set_creator(ObjectGuid::create_player(realm_id, mail.sender as i64));
        }
        text_item.set_text(mail.body.clone());

        let planned = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| self.plan_store_mail_item_like_cpp(player, &text_item));

        let store_plan = match planned {
            Some(Ok(plan)) => plan,
            Some(Err((inv_err, _))) => {
                self.send_mail_result_like_cpp(
                    req.mail_id,
                    mail_response_type::MAIL_MADE_PERMANENT,
                    mail_response_result::MAIL_ERR_EQUIP_ERROR,
                    inv_err as i32,
                    0,
                    0,
                );
                return;
            }
            None => return,
        };

        let new_checked = mail.checked_flags
            | mail_check_mask::MAIL_CHECK_MASK_COPIED
            | mail_check_mask::MAIL_CHECK_MASK_READ;

        if let Some(port) = self.lifecycle.player_mail_persistence_port_like_cpp() {
            match port
                .persist_update_mail_state_like_cpp(
                    MailStateUpdatePersistenceRequestLikeCpp::Update {
                        mail_id: req.mail_id,
                        has_items: !mail.items.is_empty(),
                        expire_time: mail.expire_time as i64,
                        deliver_time: mail.deliver_time as i64,
                        money: mail.money,
                        cod: mail.cod,
                        checked: new_checked as u8,
                    },
                )
                .await
            {
                MailPersistenceOutcomeLikeCpp::Committed => {}
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    tracing::warn!("persist_update_mail_state(create_text_item) failed: {reason}");
                    self.send_mail_result_like_cpp(
                        req.mail_id,
                        mail_response_type::MAIL_MADE_PERMANENT,
                        mail_response_result::MAIL_ERR_INTERNAL_ERROR,
                        0,
                        0,
                        0,
                    );
                    return;
                }
            }
        }

        let mut stored_items = Vec::new();
        let mut merged_items = Vec::new();
        self.hub.core.with_owned_player_mut_like_cpp(|player| {
            if let Some(m) = player.mail_by_id_mut_like_cpp(req.mail_id) {
                m.checked_flags = new_checked;
                m.state = mail_state::MAIL_STATE_CHANGED;
            }
            let (stored, merged) =
                store_mail_item_with_plan_like_cpp(player, text_item, None, &store_plan);
            stored_items = stored;
            merged_items = merged;
        });

        self.publish_inventory_and_money_changes_like_cpp(&[], &stored_items, &merged_items, None);

        self.send_mail_result_like_cpp(
            req.mail_id,
            mail_response_type::MAIL_MADE_PERMANENT,
            mail_response_result::MAIL_OK,
            0,
            0,
            0,
        );
    }
}
