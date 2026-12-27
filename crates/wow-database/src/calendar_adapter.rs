// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB persistence adapter for WotLK 3.4.3 `CalendarMgr`
//! (`calendar_events` and `calendar_invites`, Wave P2.204 / `#48`).

use std::sync::Arc;

use sqlx::Row;
use wow_persistence::{
    CalendarEventPersistRowLikeCpp, CalendarInvitePersistRowLikeCpp,
    CalendarPersistenceOutcomeLikeCpp, CalendarPersistencePortLikeCpp,
    LoadedCalendarSnapshotLikeCpp, PersistenceFutureLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

const LOAD_CALENDAR_EVENTS_SQL: &str = "SELECT CAST(EventID AS UNSIGNED), CAST(Owner AS UNSIGNED), Title, Description, \
     CAST(EventType AS UNSIGNED), CAST(TextureID AS SIGNED), CAST(`Date` AS SIGNED), \
     CAST(Flags AS UNSIGNED), CAST(LockDate AS SIGNED) \
     FROM calendar_events ORDER BY EventID ASC";

const LOAD_CALENDAR_INVITES_SQL: &str = "SELECT CAST(InviteID AS UNSIGNED), CAST(EventID AS UNSIGNED), CAST(Invitee AS UNSIGNED), \
     CAST(Sender AS UNSIGNED), CAST(Status AS UNSIGNED), CAST(ResponseTime AS SIGNED), \
     CAST(ModerationRank AS UNSIGNED), Note \
     FROM calendar_invites ORDER BY InviteID ASC";

fn stmt(kind: CharStatements, bind: impl FnOnce(&mut PreparedStatement)) -> PreparedStatement {
    let mut s = PreparedStatement::for_statement(kind);
    bind(&mut s);
    s
}

fn get_u64(row: &sqlx::mysql::MySqlRow, idx: usize) -> u64 {
    row.try_get::<u64, _>(idx)
        .or_else(|_| row.try_get::<i64, _>(idx).map(|v| v.max(0) as u64))
        .unwrap_or(0)
}

fn get_i64(row: &sqlx::mysql::MySqlRow, idx: usize) -> i64 {
    row.try_get::<i64, _>(idx)
        .or_else(|_| {
            row.try_get::<u64, _>(idx)
                .map(|v| v.min(i64::MAX as u64) as i64)
        })
        .unwrap_or(0)
}

fn get_string(row: &sqlx::mysql::MySqlRow, idx: usize) -> String {
    row.try_get::<String, _>(idx)
        .or_else(|_| {
            row.try_get::<Vec<u8>, _>(idx)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
        })
        .unwrap_or_default()
}

fn rep_event_stmt(ev: &CalendarEventPersistRowLikeCpp) -> PreparedStatement {
    stmt(CharStatements::REP_CALENDAR_EVENT, |s| {
        s.set_u64(0, ev.event_id);
        s.set_u64(1, ev.owner_guid_low);
        s.set_string(2, &ev.title);
        s.set_string(3, &ev.description);
        s.set_u8(4, ev.event_type);
        s.set_i32(5, ev.texture_id);
        s.set_i64(6, ev.date_unix);
        s.set_u32(7, ev.flags);
        s.set_i64(8, ev.lock_date_unix);
    })
}

fn rep_invite_stmt(inv: &CalendarInvitePersistRowLikeCpp) -> PreparedStatement {
    stmt(CharStatements::REP_CALENDAR_INVITE, |s| {
        s.set_u64(0, inv.invite_id);
        s.set_u64(1, inv.event_id);
        s.set_u64(2, inv.invitee_guid_low);
        s.set_u64(3, inv.sender_guid_low);
        s.set_u8(4, inv.status);
        s.set_i64(5, inv.response_time_unix);
        s.set_u8(6, inv.moderation_rank);
        s.set_string(7, &inv.note);
    })
}

async fn commit_calendar_tx(
    char_db: &CharacterDatabase,
    tx: SqlTransaction,
) -> CalendarPersistenceOutcomeLikeCpp {
    match tx.commit_with_outcome_like_cpp(char_db.pool()).await {
        Ok(()) => CalendarPersistenceOutcomeLikeCpp::Committed,
        Err(SqlTransactionCommitError::DefinitelyRolledBack(e)) => {
            CalendarPersistenceOutcomeLikeCpp::PreCommitFailure(e.to_string())
        }
        Err(SqlTransactionCommitError::CommitOutcomeUnknown(e)) => {
            CalendarPersistenceOutcomeLikeCpp::UnknownCommit(e.to_string())
        }
    }
}

/// MariaDB adapter implementing [`CalendarPersistencePortLikeCpp`].
pub struct MariaDbCalendarPersistenceAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbCalendarPersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }
}

impl CalendarPersistencePortLikeCpp for MariaDbCalendarPersistenceAdapterLikeCpp {
    fn load_all_calendar_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedCalendarSnapshotLikeCpp, String>> {
        Box::pin(async move {
            let pool = self.char_db.pool();
            let ev_rows = sqlx::query(LOAD_CALENDAR_EVENTS_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("calendar_events load failed: {e}"))?;
            let inv_rows = sqlx::query(LOAD_CALENDAR_INVITES_SQL)
                .fetch_all(pool)
                .await
                .map_err(|e| format!("calendar_invites load failed: {e}"))?;

            let mut snap = LoadedCalendarSnapshotLikeCpp::default();
            for row in ev_rows {
                snap.events.push(CalendarEventPersistRowLikeCpp {
                    event_id: get_u64(&row, 0),
                    owner_guid_low: get_u64(&row, 1),
                    title: get_string(&row, 2),
                    description: get_string(&row, 3),
                    event_type: get_u64(&row, 4).min(u64::from(u8::MAX)) as u8,
                    texture_id: get_i64(&row, 5).clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                        as i32,
                    date_unix: get_i64(&row, 6),
                    flags: get_u64(&row, 7).min(u64::from(u32::MAX)) as u32,
                    lock_date_unix: get_i64(&row, 8),
                });
            }
            for row in inv_rows {
                snap.invites.push(CalendarInvitePersistRowLikeCpp {
                    invite_id: get_u64(&row, 0),
                    event_id: get_u64(&row, 1),
                    invitee_guid_low: get_u64(&row, 2),
                    sender_guid_low: get_u64(&row, 3),
                    status: get_u64(&row, 4).min(u64::from(u8::MAX)) as u8,
                    response_time_unix: get_i64(&row, 5),
                    moderation_rank: get_u64(&row, 6).min(u64::from(u8::MAX)) as u8,
                    note: get_string(&row, 7),
                });
            }
            Ok(snap)
        })
    }

    fn upsert_event_and_invites_like_cpp(
        &self,
        event: CalendarEventPersistRowLikeCpp,
        invites: Vec<CalendarInvitePersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            tx.append(rep_event_stmt(&event));
            for inv in &invites {
                tx.append(rep_invite_stmt(inv));
            }
            commit_calendar_tx(&self.char_db, tx).await
        })
    }

    fn upsert_invite_like_cpp(
        &self,
        invite: CalendarInvitePersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            tx.append(rep_invite_stmt(&invite));
            commit_calendar_tx(&self.char_db, tx).await
        })
    }

    fn delete_event_and_invites_like_cpp(
        &self,
        event_id: u64,
        invite_ids: Vec<u64>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            for inv_id in invite_ids {
                tx.append(stmt(CharStatements::DEL_CALENDAR_INVITE, |s| {
                    s.set_u64(0, inv_id);
                }));
            }
            tx.append(stmt(CharStatements::DEL_CALENDAR_EVENT, |s| {
                s.set_u64(0, event_id);
            }));
            commit_calendar_tx(&self.char_db, tx).await
        })
    }

    fn delete_invite_like_cpp(
        &self,
        invite_id: u64,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            tx.append(stmt(CharStatements::DEL_CALENDAR_INVITE, |s| {
                s.set_u64(0, invite_id);
            }));
            commit_calendar_tx(&self.char_db, tx).await
        })
    }

    fn delete_events_and_invites_batch_like_cpp(
        &self,
        event_ids: Vec<u64>,
        invite_ids: Vec<u64>,
    ) -> PersistenceFutureLikeCpp<'_, CalendarPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            if event_ids.is_empty() && invite_ids.is_empty() {
                return CalendarPersistenceOutcomeLikeCpp::Committed;
            }
            let mut tx = SqlTransaction::new();
            for inv_id in invite_ids {
                tx.append(stmt(CharStatements::DEL_CALENDAR_INVITE, |s| {
                    s.set_u64(0, inv_id);
                }));
            }
            for event_id in event_ids {
                tx.append(stmt(CharStatements::DEL_CALENDAR_EVENT, |s| {
                    s.set_u64(0, event_id);
                }));
            }
            commit_calendar_tx(&self.char_db, tx).await
        })
    }
}
