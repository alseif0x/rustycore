// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB persistence adapter for WotLK 3.4.3 `ChannelMgr` custom channels
//! (`characters.channels`, `ChannelMgr.cpp:40-158`, `Channel.cpp:122-155`, Wave P2.227 / `#48`).

use std::sync::Arc;

use sqlx::Row;
use wow_persistence::{
    ChannelPersistenceOutcomeLikeCpp, ChannelPersistencePortLikeCpp, ChannelUsagePersistKeyLikeCpp,
    CustomChannelPersistRowLikeCpp, PersistenceFutureLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

const LOAD_CUSTOM_CHANNELS_SQL: &str = "SELECT name, CAST(team AS UNSIGNED), CAST(announce AS UNSIGNED), \
     CAST(ownership AS UNSIGNED), password, bannedList FROM channels";

fn stmt(kind: CharStatements, bind: impl FnOnce(&mut PreparedStatement)) -> PreparedStatement {
    let mut s = PreparedStatement::for_statement(kind);
    bind(&mut s);
    s
}

fn get_u32(row: &sqlx::mysql::MySqlRow, idx: usize) -> u32 {
    row.try_get::<u64, _>(idx)
        .or_else(|_| row.try_get::<i64, _>(idx).map(|v| v.max(0) as u64))
        .unwrap_or(0) as u32
}

fn get_string(row: &sqlx::mysql::MySqlRow, idx: usize) -> String {
    row.try_get::<String, _>(idx)
        .or_else(|_| {
            row.try_get::<Vec<u8>, _>(idx)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
        })
        .unwrap_or_default()
}

/// Build C++ `CHAR_DEL_OLD_CHANNELS` prepared statement (`ChannelMgr.cpp:54-56`).
#[must_use]
pub fn build_del_old_channels_stmt_like_cpp(max_age_secs: u32) -> PreparedStatement {
    stmt(CharStatements::DEL_OLD_CHANNELS, |s| {
        s.set_u32(0, max_age_secs);
    })
}

/// Build C++ `CHAR_UPD_CHANNEL` prepared statement (`Channel.cpp:131-138`).
#[must_use]
pub fn build_upd_channel_stmt_like_cpp(row: &CustomChannelPersistRowLikeCpp) -> PreparedStatement {
    stmt(CharStatements::UPD_CHANNEL, |s| {
        s.set_string(0, &row.name);
        s.set_u32(1, row.team);
        s.set_bool(2, row.announce);
        s.set_bool(3, row.ownership);
        s.set_string(4, &row.password);
        s.set_string(5, &row.banned_list);
    })
}

/// Build C++ `CHAR_UPD_CHANNEL_USAGE` prepared statement (`Channel.cpp:144-147`).
#[must_use]
pub fn build_upd_channel_usage_stmt_like_cpp(
    key: &ChannelUsagePersistKeyLikeCpp,
) -> PreparedStatement {
    stmt(CharStatements::UPD_CHANNEL_USAGE, |s| {
        s.set_string(0, &key.name);
        s.set_u32(1, key.team);
    })
}

/// Build C++ `CHAR_UPD_CHANNEL_OWNERSHIP` prepared statement (`cs_message.cpp:105-120`).
#[must_use]
pub fn build_upd_channel_ownership_stmt_like_cpp(
    channel_name: &str,
    ownership: bool,
) -> PreparedStatement {
    stmt(CharStatements::UPD_CHANNEL_OWNERSHIP, |s| {
        s.set_u8(0, u8::from(ownership));
        s.set_string(1, channel_name);
    })
}

/// Build C++ `CHAR_DEL_CHANNEL` prepared statement (`ChannelMgr.cpp:105-108`).
#[must_use]
pub fn build_del_channel_stmt_like_cpp(key: &ChannelUsagePersistKeyLikeCpp) -> PreparedStatement {
    stmt(CharStatements::DEL_CHANNEL, |s| {
        s.set_string(0, &key.name);
        s.set_u32(1, key.team);
    })
}

async fn commit_channel_tx(
    char_db: &CharacterDatabase,
    tx: SqlTransaction,
) -> ChannelPersistenceOutcomeLikeCpp {
    match tx.commit_with_outcome_like_cpp(char_db.pool()).await {
        Ok(()) => ChannelPersistenceOutcomeLikeCpp::Committed,
        Err(SqlTransactionCommitError::DefinitelyRolledBack(e)) => {
            ChannelPersistenceOutcomeLikeCpp::PreCommitFailure(e.to_string())
        }
        Err(SqlTransactionCommitError::CommitOutcomeUnknown(e)) => {
            ChannelPersistenceOutcomeLikeCpp::UnknownCommit(e.to_string())
        }
    }
}

/// Production MariaDB adapter implementing [`ChannelPersistencePortLikeCpp`].
#[derive(Clone)]
pub struct MariaDbChannelPersistenceAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbChannelPersistenceAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }
}

impl ChannelPersistencePortLikeCpp for MariaDbChannelPersistenceAdapterLikeCpp {
    fn purge_old_channels_like_cpp(
        &self,
        max_age_secs: u32,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            tx.append(build_del_old_channels_stmt_like_cpp(max_age_secs));
            commit_channel_tx(&self.char_db, tx).await
        })
    }

    fn load_custom_channels_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CustomChannelPersistRowLikeCpp>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_CUSTOM_CHANNELS_SQL)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("channels load failed: {e}"))?;

            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(CustomChannelPersistRowLikeCpp {
                    name: get_string(row, 0),
                    team: get_u32(row, 1),
                    announce: get_u32(row, 2) != 0,
                    ownership: get_u32(row, 3) != 0,
                    password: get_string(row, 4),
                    banned_list: get_string(row, 5),
                });
            }
            Ok(out)
        })
    }

    fn delete_channels_like_cpp(
        &self,
        keys: Vec<ChannelUsagePersistKeyLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            if keys.is_empty() {
                return ChannelPersistenceOutcomeLikeCpp::Committed;
            }
            let mut tx = SqlTransaction::new();
            for key in &keys {
                tx.append(build_del_channel_stmt_like_cpp(key));
            }
            commit_channel_tx(&self.char_db, tx).await
        })
    }

    fn save_channel_batch_like_cpp(
        &self,
        upserts: Vec<CustomChannelPersistRowLikeCpp>,
        usage_updates: Vec<ChannelUsagePersistKeyLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            if upserts.is_empty() && usage_updates.is_empty() {
                return ChannelPersistenceOutcomeLikeCpp::Committed;
            }
            let mut tx = SqlTransaction::new();
            for row in &upserts {
                tx.append(build_upd_channel_stmt_like_cpp(row));
            }
            for key in &usage_updates {
                tx.append(build_upd_channel_usage_stmt_like_cpp(key));
            }
            commit_channel_tx(&self.char_db, tx).await
        })
    }

    fn update_channel_ownership_like_cpp(
        &self,
        channel_name: String,
        ownership: bool,
    ) -> PersistenceFutureLikeCpp<'_, ChannelPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut tx = SqlTransaction::new();
            tx.append(build_upd_channel_ownership_stmt_like_cpp(
                &channel_name,
                ownership,
            ));
            commit_channel_tx(&self.char_db, tx).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SqlParam;

    #[test]
    fn channel_prepared_statements_match_cpp_parameter_order() {
        let upsert = build_upd_channel_stmt_like_cpp(&CustomChannelPersistRowLikeCpp {
            name: "World".into(),
            team: 469,
            announce: true,
            ownership: false,
            password: "pw".into(),
            banned_list: "0x0800040000000000000000000000002A ".into(),
        });
        assert!(upsert.sql().contains("INSERT INTO channels"));
        assert_eq!(upsert.params().len(), 6);
        assert_eq!(upsert.params()[0], SqlParam::String("World".into()));
        assert_eq!(upsert.params()[1], SqlParam::U32(469));
        assert_eq!(upsert.params()[2], SqlParam::Bool(true));
        assert_eq!(upsert.params()[3], SqlParam::Bool(false));
        assert_eq!(upsert.params()[4], SqlParam::String("pw".into()));
        assert_eq!(
            upsert.params()[5],
            SqlParam::String("0x0800040000000000000000000000002A ".into())
        );

        let usage = build_upd_channel_usage_stmt_like_cpp(&ChannelUsagePersistKeyLikeCpp {
            name: "World".into(),
            team: 67,
        });
        assert!(usage.sql().contains("UPDATE channels SET lastUsed"));
        assert_eq!(
            usage.params(),
            &[SqlParam::String("World".into()), SqlParam::U32(67)]
        );

        let own = build_upd_channel_ownership_stmt_like_cpp("World", false);
        assert!(own.sql().contains("UPDATE channels SET ownership"));
        assert_eq!(
            own.params(),
            &[SqlParam::U8(0), SqlParam::String("World".into())]
        );

        let del = build_del_channel_stmt_like_cpp(&ChannelUsagePersistKeyLikeCpp {
            name: "Bad".into(),
            team: 999,
        });
        assert!(
            del.sql()
                .contains("DELETE FROM channels WHERE name = ? AND team = ?")
        );
        assert_eq!(
            del.params(),
            &[SqlParam::String("Bad".into()), SqlParam::U32(999)]
        );

        let old = build_del_old_channels_stmt_like_cpp(14 * 86_400);
        assert!(
            old.sql()
                .contains("ownership = 1 AND lastUsed + ? < UNIX_TIMESTAMP()")
        );
        assert_eq!(old.params(), &[SqlParam::U32(14 * 86_400)]);
    }
}
