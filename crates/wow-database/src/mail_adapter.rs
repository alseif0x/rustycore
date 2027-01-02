// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for the durable mail lifecycle (#37).
//!
//! Uses the exact C++ `CharacterStatements` (`INS_MAIL`, `INS_MAIL_ITEM`,
//! `DEL_MAIL_BY_ID`, `DEL_MAIL_ITEM`, `DEL_MAIL_ITEM_BY_ID`, `UPD_MAIL`,
//! `SEL_MAIL_COUNT`, `UPD_ITEM_OWNER`, `DEL_CHAR_INVENTORY_ITEM`,
//! `REP_CHAR_INVENTORY_ITEM`, `UPD_CHAR_MONEY`).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use sqlx::Row;
use wow_persistence::{
    MailExpirySweepSummaryLikeCpp, MailInsertRowLikeCpp, MailPersistenceOutcomeLikeCpp,
    MailRecipientLookupLikeCpp, MailReturnPersistenceRequestLikeCpp,
    MailSendPersistenceRequestLikeCpp, MailStateUpdatePersistenceRequestLikeCpp,
    MailTakeItemPersistenceRequestLikeCpp, MailTakeMoneyPersistenceRequestLikeCpp,
    PersistenceFutureLikeCpp, PlayerMailPersistencePortLikeCpp,
};

const MAIL_NORMAL_TYPE_LIKE_CPP: u8 = 0;
const MAIL_CHECK_MASK_RETURNED_LIKE_CPP: u8 = 0x02;
const MAIL_CHECK_MASK_COD_PAYMENT_LIKE_CPP: u8 = 0x08;
const MAIL_RETURN_EXPIRE_SECS_LIKE_CPP: i64 = 30 * 86_400;

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

const LOOKUP_MAIL_RECIPIENT_SQL: &str =
    "SELECT CAST(guid AS UNSIGNED), account, race, level FROM characters WHERE name = ? LIMIT 1";
const SEED_MAX_MAIL_ID_SQL: &str = "SELECT CAST(COALESCE(MAX(id), 0) AS UNSIGNED) FROM mail";

/// Shared atomic mail ID allocator mirroring C++ `ObjectMgr::GenerateMailID()`,
/// ensuring player mail (`#37`) and Auction House settlement mail (`#39`) never
/// allocate colliding `mail.id` primary keys in the same process.
#[derive(Debug)]
pub struct SharedMailIdGeneratorLikeCpp {
    next_id: AtomicU64,
    seeded: AtomicBool,
}

impl Default for SharedMailIdGeneratorLikeCpp {
    fn default() -> Self {
        Self::new()
    }
}

impl SharedMailIdGeneratorLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            seeded: AtomicBool::new(false),
        }
    }

    pub async fn next_mail_id(&self, char_db: &CharacterDatabase) -> Result<u64, String> {
        if !self.seeded.load(Ordering::Acquire) {
            let row = sqlx::query(SEED_MAX_MAIL_ID_SQL)
                .fetch_one(char_db.pool())
                .await
                .map_err(|e| e.to_string())?;
            let max_id: u64 = row
                .try_get::<u64, _>(0)
                .or_else(|_| row.try_get::<i64, _>(0).map(|v| v.max(0) as u64))
                .map_err(|e| format!("failed to decode MAX(mail.id): {e}"))?;
            let _ = self
                .next_id
                .fetch_max(max_id.saturating_add(1), Ordering::AcqRel);
            self.seeded.store(true, Ordering::Release);
        }
        Ok(self.next_id.fetch_add(1, Ordering::AcqRel))
    }
}

fn stmt(kind: CharStatements, bind: impl FnOnce(&mut PreparedStatement)) -> PreparedStatement {
    let mut s = PreparedStatement::for_statement(kind);
    bind(&mut s);
    s
}

fn push_ins_mail(out: &mut Vec<PreparedStatement>, mail: &MailInsertRowLikeCpp) {
    out.push(stmt(CharStatements::INS_MAIL, |s| {
        s.set_u64(0, mail.mail_id);
        s.set_u8(1, mail.message_type);
        s.set_i8(2, mail.stationery);
        s.set_u16(3, mail.mail_template_id);
        s.set_u64(4, mail.sender);
        s.set_u64(5, mail.receiver);
        s.set_string(6, &mail.subject);
        s.set_string(7, &mail.body);
        s.set_bool(8, mail.has_items);
        s.set_i64(9, mail.expire_time);
        s.set_i64(10, mail.deliver_time);
        s.set_u64(11, mail.money);
        s.set_u64(12, mail.cod);
        s.set_u8(13, mail.checked);
    }));
}

pub(crate) fn mail_send_statements_like_cpp(
    req: &MailSendPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::new();
    for item in &req.items {
        if let Some(created) = &item.create_instance {
            statements.push(stmt(
                CharStatements::INS_ITEM_INSTANCE_WITH_RANDOM_CONTEXT,
                |s| {
                    s.set_u64(0, created.item_guid);
                    s.set_u32(1, created.item_entry);
                    s.set_u64(2, created.owner_guid);
                    s.set_u32(3, created.count);
                    s.set_u32(4, created.durability);
                    s.set_u32(5, created.flags);
                    s.set_i32(6, created.random_properties_id);
                    s.set_i32(7, created.random_properties_seed);
                    s.set_u8(8, created.context);
                },
            ));
        } else {
            if item.delete_from_sender_inventory {
                statements.push(stmt(CharStatements::DEL_CHAR_INVENTORY_ITEM, |s| {
                    s.set_u64(0, item.from_owner_guid);
                    s.set_u64(1, item.item_guid);
                }));
            }
            statements.push(stmt(CharStatements::UPD_ITEM_OWNER, |s| {
                s.set_u64(0, item.to_owner_guid);
                s.set_u64(1, item.item_guid);
            }));
        }
    }
    push_ins_mail(&mut statements, &req.mail);
    for item in &req.items {
        statements.push(stmt(CharStatements::INS_MAIL_ITEM, |s| {
            s.set_u64(0, req.mail.mail_id);
            s.set_u64(1, item.item_guid);
            s.set_u64(2, req.mail.receiver);
        }));
    }
    if let Some((sender_guid, money_after)) = req.sender_money_after {
        statements.push(stmt(CharStatements::UPD_CHAR_MONEY, |s| {
            s.set_u64(0, money_after);
            s.set_u64(1, sender_guid);
        }));
    }
    statements
}

pub(crate) fn mail_take_money_statements_like_cpp(
    req: &MailTakeMoneyPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    vec![
        stmt(CharStatements::UPD_CHAR_MONEY, |s| {
            s.set_u64(0, req.receiver_money_after);
            s.set_u64(1, req.receiver_guid);
        }),
        stmt(CharStatements::UPD_MAIL, |s| {
            s.set_bool(0, req.has_items);
            s.set_i64(1, req.expire_time);
            s.set_i64(2, req.deliver_time);
            s.set_u64(3, 0);
            s.set_u64(4, req.cod);
            s.set_u8(5, req.checked);
            s.set_u64(6, req.mail_id);
        }),
    ]
}

pub(crate) fn mail_take_item_statements_like_cpp(
    req: &MailTakeItemPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::new();
    statements.push(stmt(CharStatements::DEL_MAIL_ITEM, |s| {
        s.set_u64(0, req.item_guid);
    }));
    for &(target_item_guid, new_count) in &req.merge_updates {
        statements.push(stmt(CharStatements::UPD_ITEM_INSTANCE_COUNT, |s| {
            s.set_u32(0, new_count);
            s.set_u64(1, target_item_guid);
        }));
    }
    if let Some((dest_bag_guid, dest_slot, count_after)) = req.store_destination {
        if !req.merge_updates.is_empty() {
            statements.push(stmt(CharStatements::UPD_ITEM_INSTANCE_COUNT, |s| {
                s.set_u32(0, count_after);
                s.set_u64(1, req.item_guid);
            }));
        }
        statements.push(stmt(CharStatements::UPD_ITEM_OWNER, |s| {
            s.set_u64(0, req.receiver_guid);
            s.set_u64(1, req.item_guid);
        }));
        statements.push(stmt(CharStatements::REP_CHAR_INVENTORY_ITEM, |s| {
            s.set_u64(0, req.receiver_guid);
            s.set_u64(1, dest_bag_guid);
            s.set_u8(2, dest_slot);
            s.set_u64(3, req.item_guid);
        }));
    } else {
        statements.push(stmt(CharStatements::DEL_ITEM_INSTANCE, |s| {
            s.set_u64(0, req.item_guid);
        }));
        statements.push(stmt(CharStatements::DEL_ITEM_INSTANCE_GEMS, |s| {
            s.set_u64(0, req.item_guid);
        }));
        statements.push(stmt(CharStatements::DEL_ITEM_INSTANCE_TRANSMOG, |s| {
            s.set_u64(0, req.item_guid);
        }));
    }
    if let Some(cod_mail) = &req.cod_payment_mail {
        push_ins_mail(&mut statements, cod_mail);
    }
    if let Some(money_after) = req.receiver_money_after {
        statements.push(stmt(CharStatements::UPD_CHAR_MONEY, |s| {
            s.set_u64(0, money_after);
            s.set_u64(1, req.receiver_guid);
        }));
    }
    statements.push(stmt(CharStatements::UPD_MAIL, |s| {
        s.set_bool(0, req.has_items_after);
        s.set_i64(1, req.expire_time);
        s.set_i64(2, req.deliver_time);
        s.set_u64(3, req.money_after);
        s.set_u64(4, 0);
        s.set_u8(5, req.checked);
        s.set_u64(6, req.mail_id);
    }));
    statements
}

pub(crate) fn mail_return_statements_like_cpp(
    req: &MailReturnPersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    let mut statements = Vec::new();
    statements.push(stmt(CharStatements::DEL_MAIL_BY_ID, |s| {
        s.set_u64(0, req.original_mail_id);
    }));
    statements.push(stmt(CharStatements::DEL_MAIL_ITEM_BY_ID, |s| {
        s.set_u64(0, req.original_mail_id);
    }));
    if let Some(ret_mail) = &req.return_mail {
        push_ins_mail(&mut statements, ret_mail);
        for &item_guid in &req.item_guids {
            statements.push(stmt(CharStatements::UPD_ITEM_OWNER, |s| {
                s.set_u64(0, ret_mail.receiver);
                s.set_u64(1, item_guid);
            }));
            statements.push(stmt(CharStatements::INS_MAIL_ITEM, |s| {
                s.set_u64(0, ret_mail.mail_id);
                s.set_u64(1, item_guid);
                s.set_u64(2, ret_mail.receiver);
            }));
        }
    }
    statements
}

pub(crate) fn mail_state_update_statements_like_cpp(
    req: &MailStateUpdatePersistenceRequestLikeCpp,
) -> Vec<PreparedStatement> {
    match req {
        MailStateUpdatePersistenceRequestLikeCpp::Update {
            mail_id,
            has_items,
            expire_time,
            deliver_time,
            money,
            cod,
            checked,
        } => vec![stmt(CharStatements::UPD_MAIL, |s| {
            s.set_bool(0, *has_items);
            s.set_i64(1, *expire_time);
            s.set_i64(2, *deliver_time);
            s.set_u64(3, *money);
            s.set_u64(4, *cod);
            s.set_u8(5, *checked);
            s.set_u64(6, *mail_id);
        })],
        MailStateUpdatePersistenceRequestLikeCpp::Delete { mail_id } => vec![
            stmt(CharStatements::DEL_MAIL_BY_ID, |s| {
                s.set_u64(0, *mail_id);
            }),
            stmt(CharStatements::DEL_MAIL_ITEM_BY_ID, |s| {
                s.set_u64(0, *mail_id);
            }),
        ],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MailExpiryRowActionLikeCpp {
    Return,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ExpiredMailRowLikeCpp {
    pub mail_id: u64,
    pub message_type: u8,
    pub sender: u64,
    pub receiver: u64,
    pub has_items: bool,
    pub checked: u8,
}

/// Builds the exact C++ `ObjectMgr::ReturnOrDeleteOldMails` (`ObjectMgr.cpp:6410-6463`)
/// statements for a single expired mail row.
pub(crate) fn mail_expiry_row_statements_like_cpp(
    row: ExpiredMailRowLikeCpp,
    item_guids: &[u64],
    now_unix_secs: i64,
) -> (MailExpiryRowActionLikeCpp, Vec<PreparedStatement>) {
    let mut statements = Vec::new();
    if row.has_items {
        let non_returnable = row.message_type != MAIL_NORMAL_TYPE_LIKE_CPP
            || (row.checked
                & (MAIL_CHECK_MASK_COD_PAYMENT_LIKE_CPP | MAIL_CHECK_MASK_RETURNED_LIKE_CPP))
                != 0;
        if non_returnable {
            for &item_guid in item_guids {
                statements.push(stmt(CharStatements::DEL_ITEM_INSTANCE, |s| {
                    s.set_u64(0, item_guid);
                }));
                statements.push(stmt(CharStatements::DEL_ITEM_INSTANCE_GEMS, |s| {
                    s.set_u64(0, item_guid);
                }));
                statements.push(stmt(CharStatements::DEL_ITEM_INSTANCE_TRANSMOG, |s| {
                    s.set_u64(0, item_guid);
                }));
            }
            statements.push(stmt(CharStatements::DEL_MAIL_ITEM_BY_ID, |s| {
                s.set_u64(0, row.mail_id);
            }));
            statements.push(stmt(CharStatements::DEL_MAIL_BY_ID, |s| {
                s.set_u64(0, row.mail_id);
            }));
            return (MailExpiryRowActionLikeCpp::Delete, statements);
        }

        statements.push(stmt(CharStatements::UPD_MAIL_RETURNED, |s| {
            s.set_u64(0, row.receiver);
            s.set_u64(1, row.sender);
            s.set_i64(
                2,
                now_unix_secs.saturating_add(MAIL_RETURN_EXPIRE_SECS_LIKE_CPP),
            );
            s.set_i64(3, now_unix_secs);
            s.set_u8(4, MAIL_CHECK_MASK_RETURNED_LIKE_CPP);
            s.set_u64(5, row.mail_id);
        }));
        for &item_guid in item_guids {
            statements.push(stmt(CharStatements::UPD_MAIL_ITEM_RECEIVER, |s| {
                s.set_u64(0, row.sender);
                s.set_u64(1, item_guid);
            }));
            statements.push(stmt(CharStatements::UPD_ITEM_OWNER, |s| {
                s.set_u64(0, row.sender);
                s.set_u64(1, item_guid);
            }));
        }
        return (MailExpiryRowActionLikeCpp::Return, statements);
    }

    statements.push(stmt(CharStatements::DEL_MAIL_BY_ID, |s| {
        s.set_u64(0, row.mail_id);
    }));
    (MailExpiryRowActionLikeCpp::Delete, statements)
}

pub struct MariaDbPlayerMailPersistenceAdapterLikeCpp {
    character_db: Arc<CharacterDatabase>,
    mail_ids: Arc<SharedMailIdGeneratorLikeCpp>,
}

impl MariaDbPlayerMailPersistenceAdapterLikeCpp {
    pub fn new(character_db: Arc<CharacterDatabase>) -> Self {
        Self {
            character_db,
            mail_ids: Arc::new(SharedMailIdGeneratorLikeCpp::new()),
        }
    }

    #[must_use]
    pub fn with_shared_mail_ids(
        character_db: Arc<CharacterDatabase>,
        mail_ids: Arc<SharedMailIdGeneratorLikeCpp>,
    ) -> Self {
        Self {
            character_db,
            mail_ids,
        }
    }

    #[must_use]
    pub fn shared_mail_ids(&self) -> Arc<SharedMailIdGeneratorLikeCpp> {
        Arc::clone(&self.mail_ids)
    }

    async fn commit_statements(
        &self,
        statements: Vec<PreparedStatement>,
    ) -> MailPersistenceOutcomeLikeCpp {
        let mut tx = SqlTransaction::new();
        for statement in statements {
            tx.append(statement);
        }
        match tx
            .commit_with_outcome_like_cpp(self.character_db.pool())
            .await
        {
            Ok(()) => MailPersistenceOutcomeLikeCpp::Committed,
            Err(SqlTransactionCommitError::DefinitelyRolledBack(error)) => {
                MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                    reason: error.to_string(),
                }
            }
            Err(SqlTransactionCommitError::CommitOutcomeUnknown(error)) => {
                MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                    reason: error.to_string(),
                }
            }
        }
    }
}

impl PlayerMailPersistencePortLikeCpp for MariaDbPlayerMailPersistenceAdapterLikeCpp {
    fn next_mail_id_like_cpp(&self) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        Box::pin(async move { self.mail_ids.next_mail_id(&self.character_db).await })
    }

    fn lookup_recipient_by_name_like_cpp(
        &self,
        normalized_name: String,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<MailRecipientLookupLikeCpp>, String>> {
        Box::pin(async move {
            let Some(row) = sqlx::query(LOOKUP_MAIL_RECIPIENT_SQL)
                .bind(&normalized_name)
                .fetch_optional(self.character_db.pool())
                .await
                .map_err(|e| e.to_string())?
            else {
                return Ok(None);
            };
            let guid_low: u64 = row.try_get(0).map_err(|e| e.to_string())?;
            let account_id: u32 = row.try_get(1).map_err(|e| e.to_string())?;
            let race: u8 = row.try_get(2).map_err(|e| e.to_string())?;
            let level: u8 = row.try_get(3).map_err(|e| e.to_string())?;

            let mut count_stmt = self.character_db.prepare(CharStatements::SEL_MAIL_COUNT);
            count_stmt.set_u64(0, guid_low);
            let count_res = self
                .character_db
                .query(&count_stmt)
                .await
                .map_err(|e| e.to_string())?;
            let mail_count = if count_res.is_empty() {
                0
            } else {
                count_res
                    .try_read::<u64>(0)
                    .unwrap_or_else(|| count_res.try_read::<i64>(0).map_or(0, |v| v.max(0) as u64))
            };
            Ok(Some(MailRecipientLookupLikeCpp {
                guid_low,
                account_id,
                race,
                level,
                mail_count,
            }))
        })
    }

    fn persist_send_mail_like_cpp(
        &self,
        request: MailSendPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(mail_send_statements_like_cpp(&request))
                .await
        })
    }

    fn persist_take_money_like_cpp(
        &self,
        request: MailTakeMoneyPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(mail_take_money_statements_like_cpp(&request))
                .await
        })
    }

    fn persist_take_item_like_cpp(
        &self,
        request: MailTakeItemPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(mail_take_item_statements_like_cpp(&request))
                .await
        })
    }

    fn persist_return_mail_like_cpp(
        &self,
        request: MailReturnPersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(mail_return_statements_like_cpp(&request))
                .await
        })
    }

    fn persist_update_mail_state_like_cpp(
        &self,
        request: MailStateUpdatePersistenceRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, MailPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.commit_statements(mail_state_update_statements_like_cpp(&request))
                .await
        })
    }

    fn return_or_delete_old_mails_like_cpp(
        &self,
        now_unix_secs: i64,
        online_receiver_guids: Vec<u64>,
        server_up: bool,
    ) -> PersistenceFutureLikeCpp<'_, Result<MailExpirySweepSummaryLikeCpp, String>> {
        Box::pin(async move {
            if !server_up {
                let del_empty = stmt(CharStatements::DEL_EMPTY_EXPIRED_MAIL, |s| {
                    s.set_i64(0, now_unix_secs);
                });
                self.character_db
                    .execute(&del_empty)
                    .await
                    .map_err(|e| e.to_string())?;
            }

            let sel_expired = stmt(CharStatements::SEL_EXPIRED_MAIL, |s| {
                s.set_i64(0, now_unix_secs);
            });
            let mut expired_res = self
                .character_db
                .query(&sel_expired)
                .await
                .map_err(|e| e.to_string())?;
            if expired_res.is_empty() {
                return Ok(MailExpirySweepSummaryLikeCpp::default());
            }

            let mut expired_rows = Vec::new();
            loop {
                let mail_id = expired_res.try_read::<u64>(0).unwrap_or_else(|| {
                    expired_res
                        .try_read::<i64>(0)
                        .map_or(0, |v| v.max(0) as u64)
                });
                let message_type = expired_res.try_read::<u8>(1).unwrap_or(0);
                let sender = expired_res.try_read::<u64>(2).unwrap_or_else(|| {
                    expired_res
                        .try_read::<i64>(2)
                        .map_or(0, |v| v.max(0) as u64)
                });
                let receiver = expired_res.try_read::<u64>(3).unwrap_or_else(|| {
                    expired_res
                        .try_read::<i64>(3)
                        .map_or(0, |v| v.max(0) as u64)
                });
                let has_items = expired_res
                    .try_read::<bool>(4)
                    .unwrap_or_else(|| expired_res.try_read::<u8>(4).unwrap_or(0) != 0);
                let checked = expired_res.try_read::<u8>(7).unwrap_or(0);
                expired_rows.push(ExpiredMailRowLikeCpp {
                    mail_id,
                    message_type,
                    sender,
                    receiver,
                    has_items,
                    checked,
                });
                if !expired_res.next_row() {
                    break;
                }
            }

            let sel_items = stmt(CharStatements::SEL_EXPIRED_MAIL_ITEMS, |s| {
                s.set_i64(0, now_unix_secs);
            });
            let mut items_res = self
                .character_db
                .query(&sel_items)
                .await
                .map_err(|e| e.to_string())?;
            let mut items_by_mail: HashMap<u64, Vec<u64>> = HashMap::new();
            if !items_res.is_empty() {
                loop {
                    let item_guid = items_res.try_read::<u64>(0).unwrap_or_else(|| {
                        items_res.try_read::<i64>(0).map_or(0, |v| v.max(0) as u64)
                    });
                    let mail_id = items_res.try_read::<u64>(2).unwrap_or_else(|| {
                        items_res.try_read::<i64>(2).map_or(0, |v| v.max(0) as u64)
                    });
                    if item_guid != 0 && mail_id != 0 {
                        items_by_mail.entry(mail_id).or_default().push(item_guid);
                    }
                    if !items_res.next_row() {
                        break;
                    }
                }
            }

            let online_set: HashSet<u64> = online_receiver_guids.into_iter().collect();
            let mut summary = MailExpirySweepSummaryLikeCpp::default();

            for row in expired_rows {
                if server_up && online_set.contains(&row.receiver) {
                    summary.skipped_online_count = summary.skipped_online_count.saturating_add(1);
                    continue;
                }
                let item_guids = items_by_mail
                    .get(&row.mail_id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let (action, statements) =
                    mail_expiry_row_statements_like_cpp(row, item_guids, now_unix_secs);
                match self.commit_statements(statements).await {
                    MailPersistenceOutcomeLikeCpp::Committed => match action {
                        MailExpiryRowActionLikeCpp::Return => {
                            summary.returned_count = summary.returned_count.saturating_add(1);
                        }
                        MailExpiryRowActionLikeCpp::Delete => {
                            summary.deleted_count = summary.deleted_count.saturating_add(1);
                        }
                    },
                    MailPersistenceOutcomeLikeCpp::DefinitelyRolledBack { reason }
                    | MailPersistenceOutcomeLikeCpp::CommitOutcomeUnknown { reason } => {
                        return Err(format!(
                            "ReturnOrDeleteOldMails failed for mail {}: {}",
                            row.mail_id, reason
                        ));
                    }
                }
            }

            Ok(summary)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_statement_builders_match_cpp_order() {
        let send = mail_send_statements_like_cpp(&MailSendPersistenceRequestLikeCpp {
            mail: MailInsertRowLikeCpp {
                mail_id: 101,
                message_type: 0,
                stationery: 41,
                mail_template_id: 0,
                sender: 10,
                receiver: 20,
                subject: "Subj".into(),
                body: "Body".into(),
                has_items: true,
                expire_time: 2000,
                deliver_time: 1000,
                money: 500,
                cod: 0,
                checked: 0x10,
            },
            items: vec![wow_persistence::MailSendItemTransferLikeCpp {
                item_guid: 999,
                from_owner_guid: 10,
                to_owner_guid: 20,
                delete_from_sender_inventory: true,
                create_instance: None,
            }],
            sender_money_after: Some((10, 470)),
        });
        assert_eq!(send.len(), 5);
        assert!(send[0].sql().contains("DELETE FROM character_inventory"));
        assert!(
            send[1]
                .sql()
                .contains("UPDATE item_instance SET owner_guid")
        );
        assert!(send[2].sql().contains("INSERT INTO mail("));
        assert!(send[3].sql().contains("INSERT INTO mail_items("));
        assert!(send[4].sql().contains("UPDATE characters SET money"));

        let created_send = mail_send_statements_like_cpp(&MailSendPersistenceRequestLikeCpp {
            mail: MailInsertRowLikeCpp {
                mail_id: 102,
                message_type: 3,
                stationery: 41,
                mail_template_id: 123,
                sender: 1234,
                receiver: 20,
                subject: String::new(),
                body: String::new(),
                has_items: true,
                expire_time: 2000,
                deliver_time: 1000,
                money: 1_000_000,
                cod: 0,
                checked: 0x10,
            },
            items: vec![wow_persistence::MailSendItemTransferLikeCpp {
                item_guid: 1000,
                from_owner_guid: 20,
                to_owner_guid: 20,
                delete_from_sender_inventory: false,
                create_instance: Some(wow_persistence::MailCreatedItemInstanceLikeCpp {
                    item_guid: 1000,
                    item_entry: 6948,
                    owner_guid: 20,
                    count: 1,
                    durability: 0,
                    flags: 0,
                    random_properties_id: 0,
                    random_properties_seed: 0,
                    context: 0,
                }),
            }],
            sender_money_after: None,
        });
        assert_eq!(created_send.len(), 3);
        assert!(created_send[0].sql().contains("INSERT INTO item_instance"));
        assert!(created_send[1].sql().contains("INSERT INTO mail("));
        assert!(created_send[2].sql().contains("INSERT INTO mail_items("));
    }

    #[test]
    fn mail_expiry_row_statements_match_cpp_return_and_delete() {
        // 1. Normal player mail with item (not yet returned) -> RETURN to sender
        let (ret_action, ret_stmts) = mail_expiry_row_statements_like_cpp(
            ExpiredMailRowLikeCpp {
                mail_id: 50,
                message_type: MAIL_NORMAL_TYPE_LIKE_CPP,
                sender: 10,
                receiver: 20,
                has_items: true,
                checked: 0,
            },
            &[9001],
            1_700_000_000,
        );
        assert_eq!(ret_action, MailExpiryRowActionLikeCpp::Return);
        assert_eq!(ret_stmts.len(), 3);
        assert!(
            ret_stmts[0]
                .sql()
                .contains("UPDATE mail SET sender = ?, receiver = ?")
        );
        assert!(
            ret_stmts[1]
                .sql()
                .contains("UPDATE mail_items SET receiver = ?")
        );
        assert!(
            ret_stmts[2]
                .sql()
                .contains("UPDATE item_instance SET owner_guid = ?")
        );

        // 2. Already-returned or Auction mail with item -> DELETE item_instance + mail_items + mail
        let (del_action, del_stmts) = mail_expiry_row_statements_like_cpp(
            ExpiredMailRowLikeCpp {
                mail_id: 51,
                message_type: 2, // MAIL_AUCTION
                sender: 2,
                receiver: 20,
                has_items: true,
                checked: 0,
            },
            &[9002],
            1_700_000_000,
        );
        assert_eq!(del_action, MailExpiryRowActionLikeCpp::Delete);
        assert_eq!(del_stmts.len(), 5);
        assert!(
            del_stmts[0]
                .sql()
                .contains("DELETE FROM item_instance WHERE guid = ?")
        );
        assert!(
            del_stmts[1]
                .sql()
                .contains("DELETE FROM item_instance_gems")
        );
        assert!(
            del_stmts[2]
                .sql()
                .contains("DELETE FROM item_instance_transmog")
        );
        assert!(
            del_stmts[3]
                .sql()
                .contains("DELETE FROM mail_items WHERE mail_id = ?")
        );
        assert!(del_stmts[4].sql().contains("DELETE FROM mail WHERE id = ?"));

        // 3. Mail without items -> DELETE FROM mail
        let (empty_action, empty_stmts) = mail_expiry_row_statements_like_cpp(
            ExpiredMailRowLikeCpp {
                mail_id: 52,
                message_type: MAIL_NORMAL_TYPE_LIKE_CPP,
                sender: 10,
                receiver: 20,
                has_items: false,
                checked: 0,
            },
            &[],
            1_700_000_000,
        );
        assert_eq!(empty_action, MailExpiryRowActionLikeCpp::Delete);
        assert_eq!(empty_stmts.len(), 1);
        assert!(
            empty_stmts[0]
                .sql()
                .contains("DELETE FROM mail WHERE id = ?")
        );
    }

    #[test]
    fn mail_take_item_statements_handle_direct_store_full_merge_and_partial_merge() {
        use crate::SqlParam;

        // 1. Direct store into an empty inventory slot (no merge).
        let direct = mail_take_item_statements_like_cpp(&MailTakeItemPersistenceRequestLikeCpp {
            mail_id: 1,
            receiver_guid: 20,
            item_guid: 9001,
            store_destination: Some((0, 24, 3)),
            merge_updates: Vec::new(),
            has_items_after: false,
            expire_time: 2000,
            deliver_time: 1000,
            money_after: 0,
            checked: 0x11,
            cod_payment_mail: None,
            receiver_money_after: None,
        });
        assert_eq!(direct.len(), 4);
        assert!(direct[0].sql().contains("DELETE FROM mail_items"));
        assert!(
            direct[1]
                .sql()
                .contains("UPDATE item_instance SET owner_guid")
        );
        assert!(direct[2].sql().contains("REPLACE INTO character_inventory"));
        assert!(direct[3].sql().contains("UPDATE mail SET"));

        // 2. Full-stack merge into existing inventory stacks -> update stack count + delete item_instance.
        let full_merge =
            mail_take_item_statements_like_cpp(&MailTakeItemPersistenceRequestLikeCpp {
                mail_id: 2,
                receiver_guid: 20,
                item_guid: 9002,
                store_destination: None,
                merge_updates: vec![(8001, 20)],
                has_items_after: false,
                expire_time: 2000,
                deliver_time: 1000,
                money_after: 0,
                checked: 0x11,
                cod_payment_mail: None,
                receiver_money_after: None,
            });
        assert_eq!(full_merge.len(), 6);
        assert!(full_merge[0].sql().contains("DELETE FROM mail_items"));
        assert!(
            full_merge[1]
                .sql()
                .contains("UPDATE item_instance SET count = ? WHERE guid = ?")
        );
        assert_eq!(
            full_merge[1].params(),
            [SqlParam::U32(20), SqlParam::U64(8001)]
        );
        assert!(
            full_merge[2]
                .sql()
                .contains("DELETE FROM item_instance WHERE guid = ?")
        );
        assert!(
            full_merge[3]
                .sql()
                .contains("DELETE FROM item_instance_gems")
        );
        assert!(
            full_merge[4]
                .sql()
                .contains("DELETE FROM item_instance_transmog")
        );
        assert!(full_merge[5].sql().contains("UPDATE mail SET"));
        assert!(
            !full_merge
                .iter()
                .any(|s| s.sql().contains("character_inventory") || s.sql().contains("owner_guid"))
        );

        // 3. Partial merge + remainder stored into an empty slot.
        let partial_merge =
            mail_take_item_statements_like_cpp(&MailTakeItemPersistenceRequestLikeCpp {
                mail_id: 3,
                receiver_guid: 20,
                item_guid: 9003,
                store_destination: Some((0, 25, 2)),
                merge_updates: vec![(8001, 20)],
                has_items_after: false,
                expire_time: 2000,
                deliver_time: 1000,
                money_after: 0,
                checked: 0x11,
                cod_payment_mail: None,
                receiver_money_after: None,
            });
        assert_eq!(partial_merge.len(), 6);
        assert!(partial_merge[0].sql().contains("DELETE FROM mail_items"));
        assert_eq!(
            partial_merge[1].params(),
            [SqlParam::U32(20), SqlParam::U64(8001)]
        );
        assert_eq!(
            partial_merge[2].params(),
            [SqlParam::U32(2), SqlParam::U64(9003)]
        );
        assert!(
            partial_merge[3]
                .sql()
                .contains("UPDATE item_instance SET owner_guid")
        );
        assert!(
            partial_merge[4]
                .sql()
                .contains("REPLACE INTO character_inventory")
        );
        assert!(partial_merge[5].sql().contains("UPDATE mail SET"));
    }
}
