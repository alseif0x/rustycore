// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for character achievements and criteria progress
//! (`AchievementMgr.cpp:230-356`, Part-2 Wave P2.51 / L18 & L24 / #48).

use std::sync::Arc;

use sqlx::Row;
use wow_persistence::{
    AchievementCriteriaPersistenceOutcomeLikeCpp, AchievementCriteriaPersistencePortLikeCpp,
    CharacterAchievementPersistRowLikeCpp, CharacterCriteriaProgressPersistRowLikeCpp,
    GuildAchievementPersistRowLikeCpp, GuildAchievementPersistencePortLikeCpp,
    GuildCriteriaProgressPersistRowLikeCpp, PersistenceFutureLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

const LOAD_CHARACTER_ACHIEVEMENTS_SQL: &str = "SELECT CAST(achievement AS UNSIGNED), CAST(date AS SIGNED) \
     FROM character_achievement WHERE guid = ? ORDER BY achievement ASC";

const LOAD_CHARACTER_CRITERIA_PROGRESS_SQL: &str = "SELECT CAST(criteria AS UNSIGNED), CAST(counter AS UNSIGNED), CAST(date AS SIGNED) \
     FROM character_achievement_progress WHERE guid = ? ORDER BY criteria ASC";

const LOAD_GUILD_ACHIEVEMENTS_SQL: &str = "SELECT CAST(achievement AS UNSIGNED), CAST(date AS SIGNED), guids \
     FROM guild_achievement WHERE guildId = ? ORDER BY achievement ASC";

const LOAD_GUILD_CRITERIA_PROGRESS_SQL: &str = "SELECT CAST(criteria AS UNSIGNED), CAST(counter AS UNSIGNED), CAST(date AS SIGNED), \
            CAST(completedGuid AS UNSIGNED) \
     FROM guild_achievement_progress WHERE guildId = ? ORDER BY criteria ASC";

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
        .or_else(|_| row.try_get::<u64, _>(idx).map(|v| v as i64))
        .unwrap_or(0)
}

fn get_string(row: &sqlx::mysql::MySqlRow, idx: usize) -> String {
    row.try_get::<String, _>(idx)
        .or_else(|_| {
            row.try_get::<Vec<u8>, _>(idx)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        })
        .unwrap_or_default()
}

/// Build the ordered statement batch mirroring C++ `PlayerAchievementMgr::SaveToDB`
/// (`AchievementMgr.cpp:307-356`):
/// - For each completed achievement: `DEL_CHAR_ACHIEVEMENT_BY_ACHIEVEMENT(achievement, guid)`
///   followed by `INS_CHAR_ACHIEVEMENT(guid, achievement, date)`.
/// - For each criteria progress row: `DEL_CHAR_ACHIEVEMENT_PROGRESS_BY_CRITERIA(guid, criteria)`,
///   followed by `INS_CHAR_ACHIEVEMENT_PROGRESS(guid, criteria, counter, date)` only when
///   `counter > 0`.
#[must_use]
pub fn build_save_achievement_statements_like_cpp(
    character_guid_low: u64,
    earned: &[CharacterAchievementPersistRowLikeCpp],
    progress: &[CharacterCriteriaProgressPersistRowLikeCpp],
) -> Vec<PreparedStatement> {
    let mut statements = Vec::with_capacity(earned.len() * 2 + progress.len() * 2);
    for row in earned {
        statements.push(stmt(
            CharStatements::DEL_CHAR_ACHIEVEMENT_BY_ACHIEVEMENT,
            |s| {
                s.set_u32(0, row.achievement_id);
                s.set_u64(1, character_guid_low);
            },
        ));
        statements.push(stmt(CharStatements::INS_CHAR_ACHIEVEMENT, |s| {
            s.set_u64(0, character_guid_low);
            s.set_u32(1, row.achievement_id);
            s.set_i64(2, row.date);
        }));
    }
    for row in progress {
        statements.push(stmt(
            CharStatements::DEL_CHAR_ACHIEVEMENT_PROGRESS_BY_CRITERIA,
            |s| {
                s.set_u64(0, character_guid_low);
                s.set_u32(1, row.criteria_id);
            },
        ));
        if row.counter > 0 {
            statements.push(stmt(CharStatements::INS_CHAR_ACHIEVEMENT_PROGRESS, |s| {
                s.set_u64(0, character_guid_low);
                s.set_u32(1, row.criteria_id);
                s.set_u64(2, row.counter);
                s.set_i64(3, row.date);
            }));
        }
    }
    statements
}

/// Build the ordered delete batch mirroring C++ `PlayerAchievementMgr::DeleteFromDB`
/// (`AchievementMgr.cpp:230-238`).
#[must_use]
pub fn build_delete_achievement_statements_like_cpp(
    character_guid_low: u64,
) -> Vec<PreparedStatement> {
    vec![
        stmt(CharStatements::DEL_CHAR_ACHIEVEMENT, |s| {
            s.set_u64(0, character_guid_low);
        }),
        stmt(CharStatements::DEL_CHAR_ACHIEVEMENT_PROGRESS, |s| {
            s.set_u64(0, character_guid_low);
        }),
    ]
}

async fn commit_statements(
    char_db: &CharacterDatabase,
    statements: Vec<PreparedStatement>,
) -> AchievementCriteriaPersistenceOutcomeLikeCpp {
    if statements.is_empty() {
        return AchievementCriteriaPersistenceOutcomeLikeCpp::Committed;
    }
    let mut trans = SqlTransaction::new();
    for s in statements {
        trans.append(s);
    }
    match trans.commit_with_outcome_like_cpp(char_db.pool()).await {
        Ok(()) => AchievementCriteriaPersistenceOutcomeLikeCpp::Committed,
        Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
            AchievementCriteriaPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                reason: err.to_string(),
            }
        }
        Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
            AchievementCriteriaPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                reason: err.to_string(),
            }
        }
    }
}

/// MariaDB implementation of [`AchievementCriteriaPersistencePortLikeCpp`].
pub struct MariaDbAchievementCriteriaAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbAchievementCriteriaAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }
}

impl AchievementCriteriaPersistencePortLikeCpp for MariaDbAchievementCriteriaAdapterLikeCpp {
    fn load_character_achievements_like_cpp(
        &self,
        character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterAchievementPersistRowLikeCpp>, String>>
    {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_CHARACTER_ACHIEVEMENTS_SQL)
                .bind(character_guid_low)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("character_achievement load failed: {e}"))?;
            Ok(rows
                .into_iter()
                .map(|r| CharacterAchievementPersistRowLikeCpp {
                    achievement_id: get_u64(&r, 0) as u32,
                    date: get_i64(&r, 1),
                })
                .collect())
        })
    }

    fn load_character_criteria_progress_like_cpp(
        &self,
        character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterCriteriaProgressPersistRowLikeCpp>, String>>
    {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_CHARACTER_CRITERIA_PROGRESS_SQL)
                .bind(character_guid_low)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("character_achievement_progress load failed: {e}"))?;
            Ok(rows
                .into_iter()
                .map(|r| CharacterCriteriaProgressPersistRowLikeCpp {
                    criteria_id: get_u64(&r, 0) as u32,
                    counter: get_u64(&r, 1),
                    date: get_i64(&r, 2),
                })
                .collect())
        })
    }

    fn save_character_achievements_and_criteria_like_cpp<'a>(
        &'a self,
        character_guid_low: u64,
        earned: &'a [CharacterAchievementPersistRowLikeCpp],
        progress: &'a [CharacterCriteriaProgressPersistRowLikeCpp],
    ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        let statements =
            build_save_achievement_statements_like_cpp(character_guid_low, earned, progress);
        Box::pin(async move { commit_statements(&self.char_db, statements).await })
    }

    fn delete_character_achievements_and_criteria_like_cpp(
        &self,
        character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        let statements = build_delete_achievement_statements_like_cpp(character_guid_low);
        Box::pin(async move { commit_statements(&self.char_db, statements).await })
    }
}

/// Build the ordered statement batch mirroring C++ `GuildAchievementMgr::SaveToDB`
/// (`AchievementMgr.cpp:780-829`):
/// - For each earned guild achievement: `DEL_GUILD_ACHIEVEMENT(guildId, achievement)`
///   followed by `INS_GUILD_ACHIEVEMENT(guildId, achievement, date, guids)`.
/// - For each guild criteria progress row: `DEL_GUILD_ACHIEVEMENT_CRITERIA(guildId, criteria)`
///   followed unconditionally by `INS_GUILD_ACHIEVEMENT_CRITERIA(guildId, criteria, counter, date, completedGuid)`
///   (unlike `PlayerAchievementMgr::SaveToDB:343`, C++ `GuildAchievementMgr::SaveToDB:814-825`
///   does not omit the insert when `counter == 0`).
#[must_use]
pub fn build_save_guild_achievement_statements_like_cpp(
    guild_id: u64,
    earned: &[GuildAchievementPersistRowLikeCpp],
    progress: &[GuildCriteriaProgressPersistRowLikeCpp],
) -> Vec<PreparedStatement> {
    let mut statements = Vec::with_capacity(earned.len() * 2 + progress.len() * 2);
    for row in earned {
        statements.push(stmt(CharStatements::DEL_GUILD_ACHIEVEMENT, |s| {
            s.set_u64(0, guild_id);
            s.set_u32(1, row.achievement_id);
        }));
        statements.push(stmt(CharStatements::INS_GUILD_ACHIEVEMENT, |s| {
            s.set_u64(0, guild_id);
            s.set_u32(1, row.achievement_id);
            s.set_i64(2, row.date);
            s.set_string(3, row.guids_csv.as_str());
        }));
    }
    for row in progress {
        statements.push(stmt(CharStatements::DEL_GUILD_ACHIEVEMENT_CRITERIA, |s| {
            s.set_u64(0, guild_id);
            s.set_u32(1, row.criteria_id);
        }));
        statements.push(stmt(CharStatements::INS_GUILD_ACHIEVEMENT_CRITERIA, |s| {
            s.set_u64(0, guild_id);
            s.set_u32(1, row.criteria_id);
            s.set_u64(2, row.counter);
            s.set_i64(3, row.date);
            s.set_u64(4, row.completed_guid_low);
        }));
    }
    statements
}

/// Build the ordered delete batch mirroring C++ `GuildAchievementMgr::DeleteFromDB`
/// (`AchievementMgr.cpp:704-717`). `DEL_ALL_GUILD_ACHIEVEMENTS` preserves the 17 Realm First
/// guild achievement IDs per `CharacterDatabase.cpp`.
#[must_use]
pub fn build_delete_guild_achievement_statements_like_cpp(guild_id: u64) -> Vec<PreparedStatement> {
    vec![
        stmt(CharStatements::DEL_ALL_GUILD_ACHIEVEMENTS, |s| {
            s.set_u64(0, guild_id);
        }),
        stmt(CharStatements::DEL_ALL_GUILD_ACHIEVEMENT_CRITERIA, |s| {
            s.set_u64(0, guild_id);
        }),
    ]
}

/// MariaDB implementation of [`GuildAchievementPersistencePortLikeCpp`].
pub struct MariaDbGuildAchievementAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbGuildAchievementAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }
}

impl GuildAchievementPersistencePortLikeCpp for MariaDbGuildAchievementAdapterLikeCpp {
    fn load_guild_achievements_like_cpp(
        &self,
        guild_id: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildAchievementPersistRowLikeCpp>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_GUILD_ACHIEVEMENTS_SQL)
                .bind(guild_id)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("guild_achievement load failed: {e}"))?;
            Ok(rows
                .into_iter()
                .map(|r| GuildAchievementPersistRowLikeCpp {
                    achievement_id: get_u64(&r, 0) as u32,
                    date: get_i64(&r, 1),
                    guids_csv: get_string(&r, 2),
                })
                .collect())
        })
    }

    fn load_guild_criteria_progress_like_cpp(
        &self,
        guild_id: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<GuildCriteriaProgressPersistRowLikeCpp>, String>>
    {
        Box::pin(async move {
            let rows = sqlx::query(LOAD_GUILD_CRITERIA_PROGRESS_SQL)
                .bind(guild_id)
                .fetch_all(self.char_db.pool())
                .await
                .map_err(|e| format!("guild_achievement_progress load failed: {e}"))?;
            Ok(rows
                .into_iter()
                .map(|r| GuildCriteriaProgressPersistRowLikeCpp {
                    criteria_id: get_u64(&r, 0) as u32,
                    counter: get_u64(&r, 1),
                    date: get_i64(&r, 2),
                    completed_guid_low: get_u64(&r, 3),
                })
                .collect())
        })
    }

    fn save_guild_achievements_and_criteria_like_cpp<'a>(
        &'a self,
        guild_id: u64,
        earned: &'a [GuildAchievementPersistRowLikeCpp],
        progress: &'a [GuildCriteriaProgressPersistRowLikeCpp],
    ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        let statements =
            build_save_guild_achievement_statements_like_cpp(guild_id, earned, progress);
        Box::pin(async move { commit_statements(&self.char_db, statements).await })
    }

    fn delete_all_guild_achievements_like_cpp(
        &self,
        guild_id: u64,
    ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp> {
        let statements = build_delete_guild_achievement_statements_like_cpp(guild_id);
        Box::pin(async move { commit_statements(&self.char_db, statements).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn achievement_criteria_save_and_delete_statements_match_cpp_order_and_zero_counter_rule() {
        let earned = [CharacterAchievementPersistRowLikeCpp {
            achievement_id: 6,
            date: 1_700_000_000,
        }];
        let progress = [
            CharacterCriteriaProgressPersistRowLikeCpp {
                criteria_id: 3437,
                counter: 80,
                date: 1_700_000_050,
            },
            // Zero counter deletes without inserting (`AchievementMgr.cpp:343`).
            CharacterCriteriaProgressPersistRowLikeCpp {
                criteria_id: 5001,
                counter: 0,
                date: 1_700_000_060,
            },
        ];

        let stmts = build_save_achievement_statements_like_cpp(42, &earned, &progress);
        assert_eq!(stmts.len(), 5);
        assert_eq!(
            stmts[0].sql(),
            "DELETE FROM character_achievement WHERE achievement = ? AND guid = ?"
        );
        assert_eq!(
            stmts[1].sql(),
            "INSERT INTO character_achievement (guid, achievement, date) VALUES (?, ?, ?)"
        );
        assert_eq!(
            stmts[2].sql(),
            "DELETE FROM character_achievement_progress WHERE guid = ? AND criteria = ?"
        );
        assert_eq!(
            stmts[3].sql(),
            "INSERT INTO character_achievement_progress (guid, criteria, counter, date) VALUES (?, ?, ?, ?)"
        );
        assert_eq!(
            stmts[4].sql(),
            "DELETE FROM character_achievement_progress WHERE guid = ? AND criteria = ?"
        );

        let del = build_delete_achievement_statements_like_cpp(42);
        assert_eq!(del.len(), 2);
        assert_eq!(
            del[0].sql(),
            "DELETE FROM character_achievement WHERE guid = ?"
        );
        assert_eq!(
            del[1].sql(),
            "DELETE FROM character_achievement_progress WHERE guid = ?"
        );
    }

    #[test]
    fn guild_achievement_save_and_delete_statements_match_cpp_order() {
        let earned = [GuildAchievementPersistRowLikeCpp {
            achievement_id: 5000,
            date: 1_700_000_100,
            guids_csv: "10,20,".to_string(),
        }];
        let progress = [
            GuildCriteriaProgressPersistRowLikeCpp {
                criteria_id: 14_001,
                counter: 25,
                date: 1_700_000_200,
                completed_guid_low: 10,
            },
            // C++ `GuildAchievementMgr::SaveToDB:814-825` keeps the unconditional INSERT on 0.
            GuildCriteriaProgressPersistRowLikeCpp {
                criteria_id: 14_002,
                counter: 0,
                date: 1_700_000_250,
                completed_guid_low: 0,
            },
        ];

        let stmts = build_save_guild_achievement_statements_like_cpp(77, &earned, &progress);
        assert_eq!(stmts.len(), 6);
        assert_eq!(
            stmts[0].sql(),
            "DELETE FROM guild_achievement WHERE guildId = ? AND achievement = ?"
        );
        assert_eq!(
            stmts[1].sql(),
            "INSERT INTO guild_achievement (guildId, achievement, date, guids) VALUES (?, ?, ?, ?)"
        );
        assert_eq!(
            stmts[2].sql(),
            "DELETE FROM guild_achievement_progress WHERE guildId = ? AND criteria = ?"
        );
        assert_eq!(
            stmts[3].sql(),
            "INSERT INTO guild_achievement_progress (guildId, criteria, counter, date, completedGuid) VALUES (?, ?, ?, ?, ?)"
        );
        assert_eq!(
            stmts[4].sql(),
            "DELETE FROM guild_achievement_progress WHERE guildId = ? AND criteria = ?"
        );
        assert_eq!(
            stmts[5].sql(),
            "INSERT INTO guild_achievement_progress (guildId, criteria, counter, date, completedGuid) VALUES (?, ?, ?, ?, ?)"
        );

        let del = build_delete_guild_achievement_statements_like_cpp(77);
        assert_eq!(del.len(), 2);
        assert!(del[0].sql().starts_with(
            "DELETE FROM guild_achievement WHERE guildId = ? AND achievement NOT IN (5407,"
        ));
        assert_eq!(
            del[1].sql(),
            "DELETE FROM guild_achievement_progress WHERE guildId = ?"
        );
    }
}
