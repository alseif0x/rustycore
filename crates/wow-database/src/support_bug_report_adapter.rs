// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for legacy `CMSG_BUG_REPORT` and live `SupportMgr` ticket
//! persistence (`gm_bug`, `gm_complaint`, `gm_complaint_chatlog`, `gm_suggestion`,
//! Wave P2.216 / `#48`).
//!
//! Explicit C++ parity departure contract (`AGENTS.md` Rule 4):
//! - C++ `CharacterDatabase.cpp:403,419` defines `CHAR_REP_GM_BUG` and
//!   `CHAR_REP_GM_SUGGESTION` with **11** `?` placeholders (`createTime` is
//!   hardcoded to `UNIX_TIMESTAMP(NOW())`), whereas `SupportMgr.cpp:134-145,353-364`
//!   erroneously bound 12 parameters (passing `_createTime` at index 3 and shifting
//!   every subsequent column by 1). Rust binds the exact 11 parameters matching
//!   the SQL placeholder list.
//! - C++ `CharacterDatabase.cpp:408-409` orders `gm_complaint` trailing columns
//!   as `(..., reportLineIndex, assignedTo, closedBy, comment)` with **16** `?`
//!   placeholders in `CHAR_REP_GM_COMPLAINT`, whereas `SupportMgr.cpp:211-225,256-258`
//!   inverted `closedBy`/`assignedTo` and shifted indices by 1. Rust reads and
//!   binds the exact SQL column order (`assignedTo` then `closedBy`).
//! - `save_complaint_ticket_like_cpp` atomically executes `REP_GM_COMPLAINT`,
//!   `DEL_GM_COMPLAINT_CHATLOG`, and `INS_GM_COMPLAINT_CHATLINE` inside one
//!   `SqlTransaction` so re-saving comments/assignment/close on an existing
//!   complaint never hits duplicate `(complaintId, lineId)` primary-key errors.

use std::sync::Arc;

use wow_persistence::{
    LoadedSupportTicketsSnapshotLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp,
    SupportBugOrSuggestionRowLikeCpp, SupportBugReportPersistencePortLikeCpp,
    SupportBugReportWriteRequestLikeCpp, SupportComplaintRowLikeCpp,
    SupportTicketChatLineRowLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction,
    SqlTransactionCommitError,
};

fn bug_report_insert_statement_like_cpp(
    request: &SupportBugReportWriteRequestLikeCpp,
) -> PreparedStatement {
    let mut statement = PreparedStatement::for_statement(CharStatements::INS_BUG_REPORT);
    // C++ parses `Type` but binds Text and DiagInfo to the `(type, content)`
    // SQL columns in that order.
    statement.set_string(0, request.text.clone());
    statement.set_string(1, request.diagnostic_info.clone());
    statement
}

fn bug_or_suggestion_replace_statement_like_cpp(
    stmt_id: CharStatements,
    row: &SupportBugOrSuggestionRowLikeCpp,
) -> PreparedStatement {
    let mut stmt = PreparedStatement::for_statement(stmt_id);
    // 11 `?` placeholders: (id, playerGuid, note, [UNIX_TIMESTAMP(NOW())], mapId,
    // posX, posY, posZ, facing, closedBy, assignedTo, comment).
    stmt.set_u32(0, row.id);
    stmt.set_u64(1, row.player_guid_low);
    stmt.set_string(2, row.note.clone());
    stmt.set_u16(3, row.map_id);
    stmt.set_f32(4, row.pos_x);
    stmt.set_f32(5, row.pos_y);
    stmt.set_f32(6, row.pos_z);
    stmt.set_f32(7, row.facing);
    stmt.set_i64(8, row.closed_by);
    stmt.set_u64(9, row.assigned_to);
    stmt.set_string(10, row.comment.clone());
    stmt
}

fn complaint_replace_statement_like_cpp(row: &SupportComplaintRowLikeCpp) -> PreparedStatement {
    let mut stmt = PreparedStatement::for_statement(CharStatements::REP_GM_COMPLAINT);
    // 16 `?` placeholders matching `CharacterDatabase.cpp:409`:
    // (id, playerGuid, note, [UNIX_TIMESTAMP(NOW())], mapId, posX, posY, posZ,
    //  facing, targetCharacterGuid, reportType, reportMajorCategory,
    //  reportMinorCategoryFlags, reportLineIndex, assignedTo, closedBy, comment).
    stmt.set_u32(0, row.id);
    stmt.set_u64(1, row.player_guid_low);
    stmt.set_string(2, row.note.clone());
    stmt.set_u16(3, row.map_id);
    stmt.set_f32(4, row.pos_x);
    stmt.set_f32(5, row.pos_y);
    stmt.set_f32(6, row.pos_z);
    stmt.set_f32(7, row.facing);
    stmt.set_u64(8, row.target_character_guid_low);
    stmt.set_i32(9, row.report_type);
    stmt.set_i32(10, row.major_category);
    stmt.set_i32(11, row.minor_category_flags);
    stmt.set_i32(12, row.report_line_index.unwrap_or(-1));
    stmt.set_u64(13, row.assigned_to);
    stmt.set_i64(14, row.closed_by);
    stmt.set_string(15, row.comment.clone());
    stmt
}

fn complaint_chatline_insert_statement_like_cpp(
    complaint_id: u32,
    line_id: u32,
    line: &SupportTicketChatLineRowLikeCpp,
) -> PreparedStatement {
    let mut stmt = PreparedStatement::for_statement(CharStatements::INS_GM_COMPLAINT_CHATLINE);
    stmt.set_u32(0, complaint_id);
    stmt.set_u32(1, line_id);
    stmt.set_i64(2, line.timestamp);
    stmt.set_string(3, line.text.clone());
    stmt
}

fn delete_by_id_statement_like_cpp(stmt_id: CharStatements, id: u32) -> PreparedStatement {
    let mut stmt = PreparedStatement::for_statement(stmt_id);
    stmt.set_u32(0, id);
    stmt
}

fn tx_outcome(res: Result<(), SqlTransactionCommitError>) -> PersistenceOutcomeLikeCpp {
    match res {
        Ok(()) => PersistenceOutcomeLikeCpp::Applied { rows: 1 },
        Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
            PersistenceOutcomeLikeCpp::Failed {
                reason: err.to_string(),
            }
        }
        Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
            PersistenceOutcomeLikeCpp::Unknown {
                reason: err.to_string(),
            }
        }
    }
}

pub struct MariaDbSupportBugReportPersistenceAdapterLikeCpp {
    character_db: Arc<CharacterDatabase>,
}

impl MariaDbSupportBugReportPersistenceAdapterLikeCpp {
    pub fn new(character_db: Arc<CharacterDatabase>) -> Self {
        Self { character_db }
    }

    async fn load_bug_or_suggestion_rows(
        &self,
        stmt_id: CharStatements,
    ) -> Result<Vec<SupportBugOrSuggestionRowLikeCpp>, String> {
        let stmt = PreparedStatement::for_statement(stmt_id);
        let mut res = self
            .character_db
            .query(&stmt)
            .await
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while !res.is_empty() {
            let f = res.fields();
            out.push(SupportBugOrSuggestionRowLikeCpp {
                id: f.try_read::<u32>(0).unwrap_or_default(),
                player_guid_low: f.try_read::<u64>(1).unwrap_or_default(),
                note: f.read_string(2),
                create_time: f.try_read::<i64>(3).unwrap_or_default(),
                map_id: f.try_read::<u16>(4).unwrap_or_default(),
                pos_x: f.try_read::<f32>(5).unwrap_or_default(),
                pos_y: f.try_read::<f32>(6).unwrap_or_default(),
                pos_z: f.try_read::<f32>(7).unwrap_or_default(),
                facing: f.try_read::<f32>(8).unwrap_or_default(),
                closed_by: f.try_read::<i64>(9).unwrap_or_default(),
                assigned_to: f.try_read::<u64>(10).unwrap_or_default(),
                comment: f.read_string(11),
            });
            if !res.next_row() {
                break;
            }
        }
        Ok(out)
    }

    async fn load_complaint_rows(&self) -> Result<Vec<SupportComplaintRowLikeCpp>, String> {
        let stmt = PreparedStatement::for_statement(CharStatements::SEL_GM_COMPLAINTS);
        let mut res = self
            .character_db
            .query(&stmt)
            .await
            .map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        while !res.is_empty() {
            let f = res.fields();
            let id = f.try_read::<u32>(0).unwrap_or_default();
            let raw_report_line = f.try_read::<i32>(13).unwrap_or(-1);
            out.push(SupportComplaintRowLikeCpp {
                id,
                player_guid_low: f.try_read::<u64>(1).unwrap_or_default(),
                note: f.read_string(2),
                create_time: f.try_read::<i64>(3).unwrap_or_default(),
                map_id: f.try_read::<u16>(4).unwrap_or_default(),
                pos_x: f.try_read::<f32>(5).unwrap_or_default(),
                pos_y: f.try_read::<f32>(6).unwrap_or_default(),
                pos_z: f.try_read::<f32>(7).unwrap_or_default(),
                facing: f.try_read::<f32>(8).unwrap_or_default(),
                target_character_guid_low: f.try_read::<u64>(9).unwrap_or_default(),
                report_type: f.try_read::<i32>(10).unwrap_or_default(),
                major_category: f.try_read::<i32>(11).unwrap_or_default(),
                minor_category_flags: f.try_read::<i32>(12).unwrap_or_default(),
                report_line_index: (raw_report_line >= 0).then_some(raw_report_line),
                assigned_to: f.try_read::<u64>(14).unwrap_or_default(),
                closed_by: f.try_read::<i64>(15).unwrap_or_default(),
                comment: f.read_string(16),
                chat_lines: Vec::new(),
            });
            if !res.next_row() {
                break;
            }
        }

        for row in &mut out {
            let mut line_stmt =
                PreparedStatement::for_statement(CharStatements::SEL_GM_COMPLAINT_CHATLINES);
            line_stmt.set_u32(0, row.id);
            let mut lines_res = self
                .character_db
                .query(&line_stmt)
                .await
                .map_err(|e| e.to_string())?;
            while !lines_res.is_empty() {
                let lf = lines_res.fields();
                row.chat_lines.push(SupportTicketChatLineRowLikeCpp {
                    timestamp: lf.try_read::<i64>(0).unwrap_or_default(),
                    text: lf.read_string(1),
                });
                if !lines_res.next_row() {
                    break;
                }
            }
        }
        Ok(out)
    }
}

impl SupportBugReportPersistencePortLikeCpp for MariaDbSupportBugReportPersistenceAdapterLikeCpp {
    fn persist_bug_report_like_cpp<'a>(
        &'a self,
        request: SupportBugReportWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let statement = bug_report_insert_statement_like_cpp(&request);
            match self.character_db.execute(&statement).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn load_all_support_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, Result<LoadedSupportTicketsSnapshotLikeCpp, String>> {
        Box::pin(async move {
            let bugs = self
                .load_bug_or_suggestion_rows(CharStatements::SEL_GM_BUGS)
                .await?;
            let complaints = self.load_complaint_rows().await?;
            let suggestions = self
                .load_bug_or_suggestion_rows(CharStatements::SEL_GM_SUGGESTIONS)
                .await?;
            Ok(LoadedSupportTicketsSnapshotLikeCpp {
                bugs,
                complaints,
                suggestions,
            })
        })
    }

    fn save_bug_ticket_like_cpp<'a>(
        &'a self,
        row: SupportBugOrSuggestionRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmt =
                bug_or_suggestion_replace_statement_like_cpp(CharStatements::REP_GM_BUG, &row);
            match self.character_db.execute(&stmt).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn delete_bug_ticket_like_cpp<'a>(
        &'a self,
        id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmt = delete_by_id_statement_like_cpp(CharStatements::DEL_GM_BUG, id);
            match self.character_db.execute(&stmt).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn delete_all_bug_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmt = PreparedStatement::for_statement(CharStatements::DEL_ALL_GM_BUGS);
            match self.character_db.execute(&stmt).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn save_complaint_ticket_like_cpp<'a>(
        &'a self,
        row: SupportComplaintRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            tx.append(complaint_replace_statement_like_cpp(&row));
            tx.append(delete_by_id_statement_like_cpp(
                CharStatements::DEL_GM_COMPLAINT_CHATLOG,
                row.id,
            ));
            for (idx, line) in row.chat_lines.iter().enumerate() {
                tx.append(complaint_chatline_insert_statement_like_cpp(
                    row.id,
                    idx as u32,
                    line,
                ));
            }
            tx_outcome(
                self.character_db
                    .commit_transaction_with_outcome_like_cpp(tx)
                    .await,
            )
        })
    }

    fn delete_complaint_ticket_like_cpp<'a>(
        &'a self,
        id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            tx.append(delete_by_id_statement_like_cpp(
                CharStatements::DEL_GM_COMPLAINT,
                id,
            ));
            tx.append(delete_by_id_statement_like_cpp(
                CharStatements::DEL_GM_COMPLAINT_CHATLOG,
                id,
            ));
            tx_outcome(
                self.character_db
                    .commit_transaction_with_outcome_like_cpp(tx)
                    .await,
            )
        })
    }

    fn delete_all_complaint_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            tx.append(PreparedStatement::for_statement(
                CharStatements::DEL_ALL_GM_COMPLAINTS,
            ));
            tx.append(PreparedStatement::for_statement(
                CharStatements::DEL_ALL_GM_COMPLAINT_CHATLOGS,
            ));
            tx_outcome(
                self.character_db
                    .commit_transaction_with_outcome_like_cpp(tx)
                    .await,
            )
        })
    }

    fn save_suggestion_ticket_like_cpp<'a>(
        &'a self,
        row: SupportBugOrSuggestionRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmt = bug_or_suggestion_replace_statement_like_cpp(
                CharStatements::REP_GM_SUGGESTION,
                &row,
            );
            match self.character_db.execute(&stmt).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn delete_suggestion_ticket_like_cpp<'a>(
        &'a self,
        id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmt = delete_by_id_statement_like_cpp(CharStatements::DEL_GM_SUGGESTION, id);
            match self.character_db.execute(&stmt).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn delete_all_suggestion_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let stmt = PreparedStatement::for_statement(CharStatements::DEL_ALL_GM_SUGGESTIONS);
            match self.character_db.execute(&stmt).await {
                Ok(rows) => PersistenceOutcomeLikeCpp::Applied { rows },
                Err(error) => PersistenceOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SqlParam, StatementDef};

    #[test]
    fn bug_report_statement_preserves_cpp_identity_and_bind_order() {
        let statement =
            bug_report_insert_statement_like_cpp(&SupportBugReportWriteRequestLikeCpp {
                text: "client bug".to_owned(),
                diagnostic_info: "diag blob".to_owned(),
            });

        assert_eq!(statement.sql(), CharStatements::INS_BUG_REPORT.sql());
        assert_eq!(
            statement.params(),
            vec![
                SqlParam::String("client bug".to_owned()),
                SqlParam::String("diag blob".to_owned()),
            ]
        );
    }

    #[test]
    fn support_ticket_replace_statements_match_exact_sql_placeholders() {
        let bug_row = SupportBugOrSuggestionRowLikeCpp {
            id: 7,
            player_guid_low: 42,
            note: "stuck in floor".into(),
            create_time: 1_750_000_000,
            map_id: 571,
            pos_x: 1.5,
            pos_y: 2.5,
            pos_z: 3.5,
            facing: 0.75,
            closed_by: 99,
            assigned_to: 100,
            comment: "investigating".into(),
        };
        let bug_stmt =
            bug_or_suggestion_replace_statement_like_cpp(CharStatements::REP_GM_BUG, &bug_row);
        assert_eq!(bug_stmt.sql().matches('?').count(), 11);
        assert_eq!(bug_stmt.params().len(), 11);
        assert_eq!(bug_stmt.params()[8], SqlParam::I64(99));
        assert_eq!(bug_stmt.params()[9], SqlParam::U64(100));

        let sug_stmt = bug_or_suggestion_replace_statement_like_cpp(
            CharStatements::REP_GM_SUGGESTION,
            &bug_row,
        );
        assert_eq!(sug_stmt.sql().matches('?').count(), 11);
        assert_eq!(sug_stmt.params().len(), 11);

        let complaint_row = SupportComplaintRowLikeCpp {
            id: 9,
            player_guid_low: 42,
            note: "spamming trade".into(),
            create_time: 1_750_000_000,
            map_id: 0,
            pos_x: 10.0,
            pos_y: 20.0,
            pos_z: 30.0,
            facing: 1.0,
            target_character_guid_low: 88,
            report_type: 0,
            major_category: 1,
            minor_category_flags: 2,
            report_line_index: Some(0),
            assigned_to: 555,
            closed_by: 777,
            comment: "muted".into(),
            chat_lines: vec![SupportTicketChatLineRowLikeCpp {
                timestamp: 1_750_000_001,
                text: "buy gold".into(),
            }],
        };
        let comp_stmt = complaint_replace_statement_like_cpp(&complaint_row);
        assert_eq!(comp_stmt.sql().matches('?').count(), 16);
        assert_eq!(comp_stmt.params().len(), 16);
        // Verify exact SQL column order: assignedTo (index 13) BEFORE closedBy (index 14).
        assert_eq!(comp_stmt.params()[13], SqlParam::U64(555));
        assert_eq!(comp_stmt.params()[14], SqlParam::I64(777));

        let line_stmt =
            complaint_chatline_insert_statement_like_cpp(9, 0, &complaint_row.chat_lines[0]);
        assert_eq!(line_stmt.sql().matches('?').count(), 4);
        assert_eq!(line_stmt.params().len(), 4);
    }
}
