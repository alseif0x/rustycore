// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free durable persistence capability for scheduled periodic quest table resets
//! (`World::DailyReset`, `World::ResetWeeklyQuests`, `World::ResetMonthlyQuests`,
//! `World.cpp:3521-3619`, Wave P2.45 / #48).

use crate::PersistenceFutureLikeCpp;

/// Classified transactional outcome for periodic quest-table cleanup operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PeriodicQuestResetPersistenceOutcomeLikeCpp {
    Committed,
    DefinitelyRolledBack { reason: String },
    CommitOutcomeUnknown { reason: String },
}

/// SQLx-free durable persistence capability for truncating/deleting periodic quest
/// completion tables (`character_queststatus_{daily,weekly,monthly}`).
pub trait PeriodicQuestResetPersistencePortLikeCpp: Send + Sync {
    /// Execute `CHAR_DEL_RESET_CHARACTER_QUESTSTATUS_DAILY`.
    fn reset_daily_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp>;

    /// Execute `CHAR_DEL_RESET_CHARACTER_QUESTSTATUS_WEEKLY`.
    fn reset_weekly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp>;

    /// Execute `CHAR_DEL_RESET_CHARACTER_QUESTSTATUS_MONTHLY`.
    fn reset_monthly_quests_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp>;
}
