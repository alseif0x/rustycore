// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Take-money, take-item, and create-text-item mail handlers (`MailHandler.cpp`).

use wow_world_lifecycle::PlayerMoneyCommitCancellationFenceLikeCpp;

use super::*;
use crate::player_handlers::PlayerHandlerCxLikeCpp;

impl<'a> PlayerHandlerCxLikeCpp<'a> {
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

        let Some((money_tracker, money_persistence)) =
            self.begin_exclusive_mail_money_persistence_like_cpp().await
        else {
            return;
        };

        let Some((player_money, mail)) = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                let mail = player.mail_by_id_like_cpp(req.mail_id)?;
                if mail.state == mail_state::MAIL_STATE_DELETED || mail.deliver_time as i64 > now {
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
            let mut cancel_fence =
                PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(&money_tracker));
            match port.persist_take_money_like_cpp(persist_req).await {
                MailPersistenceOutcomeLikeCpp::Committed => {
                    cancel_fence.disarm_like_cpp();
                }
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason } => {
                    cancel_fence.disarm_like_cpp();
                    drop(money_persistence);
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
                MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    cancel_fence.disarm_like_cpp();
                    self.quarantine_indeterminate_mail_money_like_cpp(
                        &money_tracker,
                        "mail take-money COMMIT outcome is unknown; relog required before another money mutation",
                    );
                    drop(money_persistence);
                    tracing::warn!("persist_take_money commit outcome unknown: {reason}");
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
        drop(money_persistence);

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

        let is_cod = self
            .hub
            .shared()
            .core
            .with_owned_player_like_cpp(|player| {
                player
                    .mail_by_id_like_cpp(req.mail_id)
                    .is_some_and(|mail| mail.cod > 0)
            })
            .unwrap_or(false);
        let money_guard = if is_cod {
            let Some(guard) = self.begin_exclusive_mail_money_persistence_like_cpp().await else {
                return;
            };
            Some(guard)
        } else {
            None
        };

        let planned = self.hub.shared().core.with_owned_player_like_cpp(|player| {
            let Some(mail) = player.mail_by_id_like_cpp(req.mail_id) else {
                return Err((mail_response_result::MAIL_ERR_INTERNAL_ERROR, 0));
            };
            if mail.state == mail_state::MAIL_STATE_DELETED
                || mail.deliver_time as i64 > now
                || (!is_cod && mail.cod > 0)
            {
                return Err((mail_response_result::MAIL_ERR_INTERNAL_ERROR, 0));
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
            let store_plan =
                self.plan_store_mail_item_like_cpp(player, &item)
                    .map_err(|(inv_err, _)| {
                        (mail_response_result::MAIL_ERR_EQUIP_ERROR, inv_err as i32)
                    })?;
            let (store_destination, merge_updates) =
                plan_mail_take_item_persistence_like_cpp(player, &store_plan);
            Ok((
                player_money,
                mail.clone(),
                item,
                store_plan,
                store_destination,
                merge_updates,
            ))
        });

        let (player_money, mail, item, store_plan, store_destination, merge_updates) = match planned
        {
            Some(Ok(tuple)) => tuple,
            Some(Err((err_code, bag_err))) => {
                drop(money_guard);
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
                store_destination,
                merge_updates,
                has_items_after,
                expire_time: mail.expire_time as i64,
                deliver_time: mail.deliver_time as i64,
                money_after: mail.money,
                checked: new_checked as u8,
                cod_payment_mail: cod_payment.clone(),
                receiver_money_after,
            };
            let mut cancel_fence = money_guard.as_ref().map(|(tracker, _)| {
                PlayerMoneyCommitCancellationFenceLikeCpp::new(Arc::clone(tracker))
            });
            match port.persist_take_item_like_cpp(persist_req).await {
                MailPersistenceOutcomeLikeCpp::Committed => {
                    if let Some(fence) = cancel_fence.as_mut() {
                        fence.disarm_like_cpp();
                    }
                }
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason } => {
                    if let Some(fence) = cancel_fence.as_mut() {
                        fence.disarm_like_cpp();
                    }
                    drop(money_guard);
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
                MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                    if let Some(fence) = cancel_fence.as_mut() {
                        fence.disarm_like_cpp();
                    }
                    if let Some((tracker, _)) = money_guard.as_ref() {
                        self.quarantine_indeterminate_mail_money_like_cpp(
                            tracker,
                            "mail take-item COD COMMIT outcome is unknown; relog required before another money mutation",
                        );
                    }
                    drop(money_guard);
                    tracing::warn!("persist_take_item commit outcome unknown: {reason}");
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
        drop(money_guard);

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
                if mail.state == mail_state::MAIL_STATE_DELETED || mail.deliver_time as i64 > now {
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

        let planned = self.hub.shared().core.with_owned_player_like_cpp(|player| {
            self.plan_store_mail_item_like_cpp(player, &text_item)
        });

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use wow_entities::INVENTORY_SLOT_ITEM_START;
    use wow_world_core::loot_persistence::DurableLootMoneyCompletionLikeCpp;

    fn make_item(guid_low: i64, entry: u32, owner: ObjectGuid, count: u32) -> Item {
        let mut item = Item::new(0);
        item.initialize_created_state(ItemCreateInfo {
            guid: ObjectGuid::create_item(1, guid_low),
            item_id: entry,
            context: ItemContext::None,
            owner: Some(owner),
            max_durability: 0,
            expiration: 0,
            spell_charges: [0; 5],
        });
        item.set_count(count);
        item
    }

    fn test_catalogs() -> (
        impl Fn(u32) -> Option<ItemStorageTemplate>,
        impl Fn(u32) -> Option<ItemLimitCategoryTemplate>,
    ) {
        let template_fn = |entry: u32| -> Option<ItemStorageTemplate> {
            match entry {
                2589 => Some(ItemStorageTemplate::regular_item(2589, 20)),
                1000 => Some(ItemStorageTemplate::regular_item(1000, 1)),
                _ => None,
            }
        };
        let limit_fn = |_: u32| -> Option<ItemLimitCategoryTemplate> { None };
        (template_fn, limit_fn)
    }

    #[test]
    fn mail_take_item_full_stack_merge_updates_target_stack_without_overwriting_head_slot_0() {
        let player_guid = ObjectGuid::create_player(1, 42);
        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.set_inventory_slot_count(16);

        // Equip a helmet in Head slot 0 and place a partial stack of Linen Cloth in backpack slot 23.
        let head_guid = ObjectGuid::create_item(1, 1001);
        assert!(player.trade_store_item_like_cpp(
            make_item(1001, 1000, player_guid, 1),
            1001,
            None,
            INVENTORY_SLOT_BAG_0,
            0,
        ));
        let existing_stack_guid = ObjectGuid::create_item(1, 5000);
        assert!(player.trade_store_item_like_cpp(
            make_item(5000, 2589, player_guid, 5),
            5000,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
        ));

        let mail_item_guid = ObjectGuid::create_item(1, 7601);
        let mail_item = make_item(7601, 2589, player_guid, 4);
        let (template_fn, limit_fn) = test_catalogs();
        let catalogs = TradeStoreCatalogsLikeCpp {
            template: &template_fn,
            limit_category: &limit_fn,
        };
        let plan =
            plan_trade_receive_like_cpp(&player, &[], std::slice::from_ref(&mail_item), &catalogs)
                .unwrap()
                .pop()
                .unwrap();

        assert!(plan.fully_merged());
        let (store_destination, merge_updates) =
            plan_mail_take_item_persistence_like_cpp(&player, &plan);
        // Full-stack merge must NEVER target (0, 0) / Head equipment slot 0.
        assert_eq!(store_destination, None);
        assert_eq!(merge_updates, vec![(5000, 9)]);

        let (stored, merged) =
            store_mail_item_with_plan_like_cpp(&mut player, mail_item, None, &plan);
        assert!(stored.is_empty());
        assert_eq!(merged, vec![(existing_stack_guid, 9)]);
        assert_eq!(
            player
                .trade_item_at_like_cpp(INVENTORY_SLOT_BAG_0, 0)
                .map(|it| it.object().guid()),
            Some(head_guid),
            "equipped Head slot 0 must remain intact after full-stack merge"
        );
        assert_eq!(
            player
                .trade_item_at_like_cpp(INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_ITEM_START)
                .map(Item::count),
            Some(9)
        );
        assert!(
            !player
                .inventory_runtime_like_cpp()
                .item_objects()
                .contains_key(&mail_item_guid)
        );
    }

    #[test]
    fn mail_take_item_partial_merge_updates_existing_stack_and_stores_remainder_safely() {
        let player_guid = ObjectGuid::create_player(1, 43);
        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.set_inventory_slot_count(16);

        let head_guid = ObjectGuid::create_item(1, 2001);
        assert!(player.trade_store_item_like_cpp(
            make_item(2001, 1000, player_guid, 1),
            2001,
            None,
            INVENTORY_SLOT_BAG_0,
            0,
        ));
        assert!(player.trade_store_item_like_cpp(
            make_item(5001, 2589, player_guid, 18),
            5001,
            None,
            INVENTORY_SLOT_BAG_0,
            INVENTORY_SLOT_ITEM_START,
        ));

        let mail_item = make_item(7602, 2589, player_guid, 5);
        let (template_fn, limit_fn) = test_catalogs();
        let catalogs = TradeStoreCatalogsLikeCpp {
            template: &template_fn,
            limit_category: &limit_fn,
        };
        let plan =
            plan_trade_receive_like_cpp(&player, &[], std::slice::from_ref(&mail_item), &catalogs)
                .unwrap()
                .pop()
                .unwrap();

        let (store_destination, merge_updates) =
            plan_mail_take_item_persistence_like_cpp(&player, &plan);
        assert_eq!(merge_updates, vec![(5001, 20)]);
        assert_eq!(
            store_destination,
            Some((0, INVENTORY_SLOT_ITEM_START + 1, 3))
        );

        let (stored, merged) =
            store_mail_item_with_plan_like_cpp(&mut player, mail_item, None, &plan);
        assert_eq!(merged.len(), 1);
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].count(), 3);
        assert_eq!(
            player
                .trade_item_at_like_cpp(INVENTORY_SLOT_BAG_0, 0)
                .map(|it| it.object().guid()),
            Some(head_guid)
        );
    }

    #[test]
    fn mail_money_reconciliation_applies_pending_loot_completion_once() {
        let mut player = Player::new(Some(1), false);
        player.set_money(1_000);
        let completion = DurableLootMoneyCompletionLikeCpp {
            durable_money_before: 1_000,
            durable_money_after: 1_250,
            durable_applied_amount: 250,
            applied: Arc::new(AtomicBool::new(false)),
        };
        assert!(apply_pending_durable_loot_money_completion_like_cpp(
            &mut player,
            &completion
        ));
        assert_eq!(player.money(), 1_250);
        assert!(!apply_pending_durable_loot_money_completion_like_cpp(
            &mut player,
            &completion
        ));
        assert_eq!(player.money(), 1_250);
    }
}
