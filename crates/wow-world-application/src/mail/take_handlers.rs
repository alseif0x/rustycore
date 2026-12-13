// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Take-money, take-item, and create-text-item mail handlers (`MailHandler.cpp`).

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

        let planned = self.hub.shared().core.with_owned_player_like_cpp(|player| {
            let Some(mail) = player.mail_by_id_like_cpp(req.mail_id) else {
                return Err((mail_response_result::MAIL_ERR_INTERNAL_ERROR, 0));
            };
            if mail.state == mail_state::MAIL_STATE_DELETED || mail.deliver_time as i64 > now {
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
