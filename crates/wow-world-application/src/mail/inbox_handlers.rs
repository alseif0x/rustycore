// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Inbox list, mark-read, delete, and return-to-sender handlers (`MailHandler.cpp`).

use super::*;
use crate::player_handlers::PlayerHandlerCxLikeCpp;

impl<'a> PlayerHandlerCxLikeCpp<'a> {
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
                if mail.state == mail_state::MAIL_STATE_DELETED || mail.deliver_time as i64 > now {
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
}
