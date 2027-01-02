// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! All 8 C++ `MailHandler.cpp` client handlers on [`PlayerHandlerCxLikeCpp`] (#37).

use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_lifecycle::{
    ExclusivePlayerMoneyPersistenceLikeCpp, PlayerMoneyCommitCancellationFenceLikeCpp,
};

use super::*;
use crate::player_handlers::PlayerHandlerCxLikeCpp;

impl<'a> PlayerHandlerCxLikeCpp<'a> {
    pub(super) async fn begin_exclusive_mail_money_persistence_like_cpp(
        &mut self,
    ) -> Option<(
        Arc<DurableLootMoneyPersistenceTrackerLikeCpp>,
        ExclusivePlayerMoneyPersistenceLikeCpp,
    )> {
        let tracker = Arc::clone(
            self.lifecycle
                .durable_loot_money_persistence_tracker_like_cpp(),
        );
        let save_fence = tracker.close_admission_for_save_like_cpp();
        tracker.wait_until_idle_like_cpp().await;
        for completion in tracker.pending_completions_like_cpp() {
            let applied = self
                .hub
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    apply_pending_durable_loot_money_completion_like_cpp(player, &completion);
                })
                .is_some();
            if !applied {
                self.hub.core.kick(
                    "canonical Player money owner is unavailable during durable reconciliation",
                );
                return None;
            }
        }
        if tracker.is_indeterminate_like_cpp() {
            self.hub
                .core
                .kick("loot-money COMMIT outcome is unknown; skipping absolute money mutation");
            return None;
        }
        let mutation_lock = tracker.lock_money_mutation_like_cpp().await;
        Some((
            tracker,
            ExclusivePlayerMoneyPersistenceLikeCpp::new(save_fence, mutation_lock),
        ))
    }

    pub(super) fn quarantine_indeterminate_mail_money_like_cpp(
        &mut self,
        tracker: &Arc<DurableLootMoneyPersistenceTrackerLikeCpp>,
        reason: &str,
    ) {
        tracker.mark_indeterminate_like_cpp();
        self.hub.core.kick(reason);
    }
    pub(super) fn send_mail_result_like_cpp(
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
    pub(super) fn can_open_mailbox_like_cpp(&self, mailbox_guid: ObjectGuid) -> bool {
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
                    wow_map::MapKey::new(
                        u32::from(self.hub.shared().core.player_map_id_like_cpp()),
                        0,
                    )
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

    pub(super) fn publish_inventory_and_money_changes_like_cpp(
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

    pub(super) fn plan_store_mail_item_like_cpp(
        &self,
        player: &Player,
        item: &Item,
    ) -> Result<TradeStorePlanLikeCpp, (InventoryResult, u32)> {
        let catalogs = self.hub.shared().catalogs;
        let template_fn =
            |entry: u32| -> Option<ItemStorageTemplate> { catalogs.item_storage_template(entry) };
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
        let mut plans =
            plan_trade_receive_like_cpp(player, &[], std::slice::from_ref(item), &trade_catalogs)?;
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

        let (receiver_guid, receiver_account_id, receiver_race, receiver_mail_count) = if let Some(
            online,
        ) =
            wow_world_core::session::directory::online_mail_recipient_by_name_from_core_like_cpp(
                self.hub.shared().core,
                &normalized_target,
            ) {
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

        let Some((money_tracker, money_persistence)) =
            self.begin_exclusive_mail_money_persistence_like_cpp().await
        else {
            return;
        };

        let Some((sender_money, sender_race, sender_is_gm)) =
            self.hub.shared().core.with_owned_player_like_cpp(|player| {
                (
                    player.money(),
                    player.unit().data().race,
                    player.is_game_master_like_cpp(),
                )
            })
        else {
            return;
        };

        let can_two_side_mail = self
            .hub
            .shared()
            .has_rbac_permission_like_cpp(wow_data::RBAC_PERM_TWO_SIDE_INTERACTION_MAIL);
        if !can_two_side_mail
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
        let postage =
            MAIL_POSTAGE_COST_COPPER_LIKE_CPP.saturating_mul(req.attachments.len().max(1) as u64);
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
                    let is_bta =
                        template.is_some_and(|t| t.flags.contains(ItemFlags::IS_BOUND_TO_ACCOUNT));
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

        let deliver_delay_secs =
            if same_account || sender_is_gm || (attachment_guids.is_empty() && send_money == 0) {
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
                    create_instance: None,
                })
                .collect();
            let persist_req = MailSendPersistenceRequestLikeCpp {
                mail: mail_row,
                items: item_transfers,
                sender_money_after: Some((sender_low, sender_money_after)),
            };
            let mut cancel_fence =
                PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(&money_tracker));
            match port.persist_send_mail_like_cpp(persist_req).await {
                MailPersistenceOutcomeLikeCpp::Committed => {
                    cancel_fence.disarm_like_cpp();
                }
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason } => {
                    cancel_fence.disarm_like_cpp();
                    drop(money_persistence);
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
                MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    cancel_fence.disarm_like_cpp();
                    self.quarantine_indeterminate_mail_money_like_cpp(
                        &money_tracker,
                        "send mail COMMIT outcome is unknown; relog required before another money mutation",
                    );
                    drop(money_persistence);
                    tracing::warn!("persist_send_mail commit outcome unknown: {reason}");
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

        drop(money_persistence);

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
}
