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

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use sqlx::Row;
use wow_persistence::{
    MailInsertRowLikeCpp, MailPersistenceOutcomeLikeCpp, MailRecipientLookupLikeCpp,
    MailReturnPersistenceRequestLikeCpp, MailSendPersistenceRequestLikeCpp,
    MailStateUpdatePersistenceRequestLikeCpp, MailTakeItemPersistenceRequestLikeCpp,
    MailTakeMoneyPersistenceRequestLikeCpp, PersistenceFutureLikeCpp,
    PlayerMailPersistencePortLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

const LOOKUP_MAIL_RECIPIENT_SQL: &str =
    "SELECT CAST(guid AS UNSIGNED), account, race, level FROM characters WHERE name = ? LIMIT 1";
const SEED_MAX_MAIL_ID_SQL: &str = "SELECT COALESCE(MAX(id), 0) FROM mail";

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
    statements.push(stmt(CharStatements::UPD_ITEM_OWNER, |s| {
        s.set_u64(0, req.receiver_guid);
        s.set_u64(1, req.item_guid);
    }));
    statements.push(stmt(CharStatements::REP_CHAR_INVENTORY_ITEM, |s| {
        s.set_u64(0, req.receiver_guid);
        s.set_u64(1, req.dest_bag_guid);
        s.set_u8(2, req.dest_slot);
        s.set_u64(3, req.item_guid);
    }));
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

pub struct MariaDbPlayerMailPersistenceAdapterLikeCpp {
    character_db: Arc<CharacterDatabase>,
    next_id: AtomicU64,
    seeded: AtomicBool,
}

impl MariaDbPlayerMailPersistenceAdapterLikeCpp {
    pub fn new(character_db: Arc<CharacterDatabase>) -> Self {
        Self {
            character_db,
            next_id: AtomicU64::new(1),
            seeded: AtomicBool::new(false),
        }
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
        Box::pin(async move {
            if !self.seeded.load(Ordering::Acquire) {
                let row = sqlx::query(SEED_MAX_MAIL_ID_SQL)
                    .fetch_one(self.character_db.pool())
                    .await
                    .map_err(|e| e.to_string())?;
                let max_id: u64 = row
                    .try_get::<u64, _>(0)
                    .or_else(|_| row.try_get::<i64, _>(0).map(|v| v.max(0) as u64))
                    .unwrap_or(0);
                let _ = self.next_id.fetch_max(max_id.saturating_add(1), Ordering::AcqRel);
                self.seeded.store(true, Ordering::Release);
            }
            Ok(self.next_id.fetch_add(1, Ordering::AcqRel))
        })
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
                count_res.try_read::<u64>(0).unwrap_or_else(|| {
                    count_res.try_read::<i64>(0).map_or(0, |v| v.max(0) as u64)
                })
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
            }],
            sender_money_after: Some((10, 470)),
        });
        assert_eq!(send.len(), 5);
        assert!(send[0].sql().contains("DELETE FROM character_inventory"));
        assert!(send[1].sql().contains("UPDATE item_instance SET owner_guid"));
        assert!(send[2].sql().contains("INSERT INTO mail("));
        assert!(send[3].sql().contains("INSERT INTO mail_items("));
        assert!(send[4].sql().contains("UPDATE characters SET money"));
    }
}
