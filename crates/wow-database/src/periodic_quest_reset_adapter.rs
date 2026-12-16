// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! MariaDB adapter for [`PeriodicQuestResetPersistencePortLikeCpp`]
//! (`CHAR_DEL_RESET_CHARACTER_QUESTSTATUS_{DAILY,WEEKLY,MONTHLY}`, Wave P2.45 / #48).

use std::sync::Arc;

use wow_persistence::{
    PeriodicQuestResetPersistenceOutcomeLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
    PersistenceFutureLikeCpp,
};

use crate::{
    CharStatements, CharacterDatabase, PreparedStatement, SqlTransaction, SqlTransactionCommitError,
};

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
}
