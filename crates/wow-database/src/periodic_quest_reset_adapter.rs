// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for [`PeriodicQuestResetPersistencePortLikeCpp`]
//! (`CHAR_DEL_RESET_CHARACTER_QUESTSTATUS_{DAILY,WEEKLY,MONTHLY}`, Wave P2.45 / #48).

use std::sync::Arc;

use wow_persistence::{
    ArenaTeamMemberPersistRowLikeCpp, ArenaTeamPersistRowLikeCpp,
    PeriodicQuestResetPersistenceOutcomeLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
    PersistenceFutureLikeCpp, QuestCatalogLoadOutcomeLikeCpp,
    QuestPoolSavedActivePersistenceRowLikeCpp,
};

use crate::field_like_cpp::FieldRowLikeCpp;
use crate::result::collect_rows_like_cpp;
use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

/// Exact SQL executed by `World::ResetCurrencyWeekCap` (`World.cpp:3737`).
pub const RESET_CURRENCY_WEEK_CAP_SQL_LIKE_CPP: &str =
    "UPDATE character_currency SET WeeklyQuantity = 0";

/// Build the transactional prepared statements for saving weekly-reset Arena teams
/// (`CHAR_UPD_ARENA_TEAM_STATS` + `CHAR_UPD_ARENA_TEAM_MEMBER`).
#[must_use]
pub fn build_arena_team_weekly_reset_statements_like_cpp(
    teams: &[(ArenaTeamPersistRowLikeCpp, Vec<ArenaTeamMemberPersistRowLikeCpp>)],
) -> Vec<PreparedStatement> {
    let mut stmts = Vec::new();
    for (team, members) in teams {
        let mut s = PreparedStatement::for_statement(CharStatements::UPD_ARENA_TEAM_STATS);
        s.set_u16(0, team.rating);
        s.set_u16(1, team.season_games);
        s.set_u16(2, team.season_wins);
        s.set_u16(3, team.week_games);
        s.set_u16(4, team.week_wins);
        s.set_u32(5, team.rank);
        s.set_u32(6, team.arena_team_id);
        stmts.push(s);
        for member in members {
            let mut m = PreparedStatement::for_statement(CharStatements::UPD_ARENA_TEAM_MEMBER);
            m.set_u16(0, member.personal_rating);
            m.set_u16(1, member.week_games);
            m.set_u16(2, member.week_wins);
            m.set_u16(3, member.season_games);
            m.set_u16(4, member.season_wins);
            m.set_u32(5, member.arena_team_id);
            m.set_u64(6, member.player_guid_low);
            stmts.push(m);
        }
    }
    stmts
}

/// Build transactional `CHAR_DEL_POOL_QUEST_SAVE` statements for unknown pool IDs
/// (`QuestPools.cpp:152-159`).
#[must_use]
pub fn build_delete_unknown_quest_pools_statements_like_cpp(
    pool_ids: &[u32],
) -> Vec<PreparedStatement> {
    let mut stmts = Vec::with_capacity(pool_ids.len());
    for &pool_id in pool_ids {
        let mut del = PreparedStatement::for_statement(CharStatements::DEL_POOL_QUEST_SAVE);
        del.set_u32(0, pool_id);
        stmts.push(del);
    }
    stmts
}

/// Build transactional `CHAR_DEL_POOL_QUEST_SAVE` + `CHAR_INS_POOL_QUEST_SAVE` statements
/// matching C++ `SaveToDB(QuestPool const&, CharacterDatabaseTransaction)` (`QuestPools.cpp:50-63`).
#[must_use]
pub fn build_save_pool_quest_selections_statements_like_cpp(
    pools: &[(u32, Vec<u32>)],
) -> Vec<PreparedStatement> {
    let mut stmts = Vec::new();
    for (pool_id, active_quests) in pools {
        let mut del = PreparedStatement::for_statement(CharStatements::DEL_POOL_QUEST_SAVE);
        del.set_u32(0, *pool_id);
        stmts.push(del);
        for &quest_id in active_quests {
            let mut ins = PreparedStatement::for_statement(CharStatements::INS_POOL_QUEST_SAVE);
            ins.set_u32(0, *pool_id);
            ins.set_u32(1, quest_id);
            stmts.push(ins);
        }
    }
    stmts
}

/// MariaDB implementation of [`PeriodicQuestResetPersistencePortLikeCpp`].
pub struct MariaDbPeriodicQuestResetAdapterLikeCpp {
    char_db: Arc<CharacterDatabase>,
}

impl MariaDbPeriodicQuestResetAdapterLikeCpp {
    #[must_use]
    pub fn new(char_db: Arc<CharacterDatabase>) -> Self {
        Self { char_db }
    }

    async fn execute_reset(
        &self,
        statement: CharStatements,
    ) -> PeriodicQuestResetPersistenceOutcomeLikeCpp {
        let mut trans = SqlTransaction::new();
        trans.append(PreparedStatement::for_statement(statement));
        match trans
            .commit_with_outcome_like_cpp(self.char_db.pool())
            .await
        {
            Ok(()) => PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed,
            Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
                PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                    reason: err.to_string(),
                }
            }
            Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
                PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                    reason: err.to_string(),
                }
            }
        }
    }
}

impl PeriodicQuestResetPersistencePortLikeCpp for MariaDbPeriodicQuestResetAdapterLikeCpp {
    fn reset_daily_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.execute_reset(CharStatements::DEL_RESET_CHARACTER_QUESTSTATUS_DAILY)
                .await
        })
    }

    fn reset_weekly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.execute_reset(CharStatements::DEL_RESET_CHARACTER_QUESTSTATUS_WEEKLY)
                .await
        })
    }

    fn reset_monthly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.execute_reset(CharStatements::DEL_RESET_CHARACTER_QUESTSTATUS_MONTHLY)
                .await
        })
    }

    fn load_pool_quest_save_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        QuestCatalogLoadOutcomeLikeCpp<QuestPoolSavedActivePersistenceRowLikeCpp>,
    > {
        Box::pin(async move {
            let result = match self
                .char_db
                .direct_query("SELECT pool_id, quest_id FROM pool_quest_save")
                .await
            {
                Ok(result) => result,
                Err(error) => {
                    return QuestCatalogLoadOutcomeLikeCpp::Failed {
                        reason: error.to_string(),
                    };
                }
            };
            match collect_rows_like_cpp(result, "pool_quest_save", |row| {
                Ok(QuestPoolSavedActivePersistenceRowLikeCpp {
                    pool_id: row.get_like_cpp(0, "pool_quest_save.pool_id")?,
                    quest_id: row.get_like_cpp(1, "pool_quest_save.quest_id")?,
                })
            }) {
                Ok(rows) => QuestCatalogLoadOutcomeLikeCpp::Loaded(rows),
                Err(error) => QuestCatalogLoadOutcomeLikeCpp::Failed {
                    reason: error.to_string(),
                },
            }
        })
    }

    fn reset_currency_week_cap_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            let mut trans = SqlTransaction::new();
            trans.append_raw_sql_like_cpp(RESET_CURRENCY_WEEK_CAP_SQL_LIKE_CPP);
            match trans
                .commit_with_outcome_like_cpp(self.char_db.pool())
                .await
            {
                Ok(()) => PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed,
                Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                        reason: err.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                        reason: err.to_string(),
                    }
                }
            }
        })
    }

    fn reset_random_bg_all_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            self.execute_reset(CharStatements::DEL_BATTLEGROUND_RANDOM_ALL)
                .await
        })
    }

    fn save_arena_team_weekly_reset_db_like_cpp(
        &self,
        teams: Vec<(
            ArenaTeamPersistRowLikeCpp,
            Vec<ArenaTeamMemberPersistRowLikeCpp>,
        )>,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            if teams.is_empty() {
                return PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed;
            }
            let mut trans = SqlTransaction::new();
            for stmt in build_arena_team_weekly_reset_statements_like_cpp(&teams) {
                trans.append(stmt);
            }
            match trans
                .commit_with_outcome_like_cpp(self.char_db.pool())
                .await
            {
                Ok(()) => PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed,
                Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                        reason: err.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                        reason: err.to_string(),
                    }
                }
            }
        })
    }

    fn delete_unknown_quest_pools_db_like_cpp(
        &self,
        pool_ids: Vec<u32>,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            if pool_ids.is_empty() {
                return PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed;
            }
            let mut trans = SqlTransaction::new();
            for stmt in build_delete_unknown_quest_pools_statements_like_cpp(&pool_ids) {
                trans.append(stmt);
            }
            match trans
                .commit_with_outcome_like_cpp(self.char_db.pool())
                .await
            {
                Ok(()) => PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed,
                Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                        reason: err.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                        reason: err.to_string(),
                    }
                }
            }
        })
    }

    fn save_pool_quest_selections_db_like_cpp(
        &self,
        pools: Vec<(u32, Vec<u32>)>,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async move {
            if pools.is_empty() {
                return PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed;
            }
            let mut trans = SqlTransaction::new();
            for stmt in build_save_pool_quest_selections_statements_like_cpp(&pools) {
                trans.append(stmt);
            }
            match trans
                .commit_with_outcome_like_cpp(self.char_db.pool())
                .await
            {
                Ok(()) => PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed,
                Err(SqlTransactionCommitError::DefinitelyRolledBack(err)) => {
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::DefinitelyRolledBack {
                        reason: err.to_string(),
                    }
                }
                Err(SqlTransactionCommitError::CommitOutcomeUnknown(err)) => {
                    PeriodicQuestResetPersistenceOutcomeLikeCpp::CommitOutcomeUnknown {
                        reason: err.to_string(),
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::statements::StatementDef;

    #[test]
    fn currency_and_arena_weekly_reset_sql_plans_match_cpp() {
        assert_eq!(
            RESET_CURRENCY_WEEK_CAP_SQL_LIKE_CPP,
            "UPDATE character_currency SET WeeklyQuantity = 0"
        );
        let team = ArenaTeamPersistRowLikeCpp {
            arena_team_id: 11,
            name: "Glads".into(),
            captain_guid_low: 100,
            bracket_type: 2,
            rating: 1900,
            season_games: 20,
            season_wins: 15,
            week_games: 0,
            week_wins: 0,
            rank: 1,
            background_color: 0,
            emblem_style: 0,
            emblem_color: 0,
            border_style: 0,
            border_color: 0,
        };
        let member = ArenaTeamMemberPersistRowLikeCpp {
            arena_team_id: 11,
            player_guid_low: 100,
            bracket_slot: 0,
            personal_rating: 1900,
            match_maker_rating: 1920,
            week_games: 0,
            week_wins: 0,
            season_games: 20,
            season_wins: 15,
        };
        let stmts = build_arena_team_weekly_reset_statements_like_cpp(&[(team, vec![member])]);
        assert_eq!(stmts.len(), 2);
        assert_eq!(stmts[0].sql(), CharStatements::UPD_ARENA_TEAM_STATS.sql());
        assert_eq!(stmts[1].sql(), CharStatements::UPD_ARENA_TEAM_MEMBER.sql());
    }

    #[test]
    fn quest_pool_save_and_prune_sql_plans_match_cpp() {
        let prune = build_delete_unknown_quest_pools_statements_like_cpp(&[91, 92]);
        assert_eq!(prune.len(), 2);
        assert_eq!(prune[0].sql(), CharStatements::DEL_POOL_QUEST_SAVE.sql());
        assert_eq!(prune[1].sql(), CharStatements::DEL_POOL_QUEST_SAVE.sql());

        let save = build_save_pool_quest_selections_statements_like_cpp(&[(
            7,
            vec![1001, 1002],
        )]);
        assert_eq!(save.len(), 3);
        assert_eq!(save[0].sql(), CharStatements::DEL_POOL_QUEST_SAVE.sql());
        assert_eq!(save[1].sql(), CharStatements::INS_POOL_QUEST_SAVE.sql());
        assert_eq!(save[2].sql(), CharStatements::INS_POOL_QUEST_SAVE.sql());
    }
}
