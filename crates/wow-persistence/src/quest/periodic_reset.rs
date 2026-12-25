// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free durable persistence capability for scheduled periodic quest table resets
//! (`World::DailyReset`, `World::ResetWeeklyQuests`, `World::ResetMonthlyQuests`,
//! `World.cpp:3521-3619`, Wave P2.45 / #48).

use crate::PersistenceFutureLikeCpp;

/// Row from `characters.pool_quest_save` (`QuestPoolMgr::LoadFromDB`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuestPoolSavedActivePersistenceRowLikeCpp {
    pub pool_id: u32,
    pub quest_id: u32,
}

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

    /// Load active saved quest-pool selections from `pool_quest_save` (`QuestPoolMgr::LoadFromDB`).
    fn load_pool_quest_save_rows_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<
        '_,
        crate::QuestCatalogLoadOutcomeLikeCpp<QuestPoolSavedActivePersistenceRowLikeCpp>,
    > {
        Box::pin(async { crate::QuestCatalogLoadOutcomeLikeCpp::Loaded(Vec::new()) })
    }

    /// Execute `UPDATE character_currency SET WeeklyQuantity = 0` (`World::ResetCurrencyWeekCap`,
    /// `World.cpp:3737`).
    fn reset_currency_week_cap_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    /// Execute `CHAR_DEL_BATTLEGROUND_RANDOM_ALL` (`World::ResetRandomBG`, `World.cpp:3765`).
    fn reset_random_bg_all_db_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    /// Persist weekly-reset Arena Team & member stats (`CHAR_UPD_ARENA_TEAM_STATS` +
    /// `CHAR_UPD_ARENA_TEAM_MEMBER`, `Player.cpp:7131-7132`) in one atomic transaction.
    fn save_arena_team_weekly_reset_db_like_cpp(
        &self,
        _teams: Vec<(
            crate::ArenaTeamPersistRowLikeCpp,
            Vec<crate::ArenaTeamMemberPersistRowLikeCpp>,
        )>,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    /// Delete unknown `pool_id` entries from `pool_quest_save` (`CHAR_DEL_POOL_QUEST_SAVE`,
    /// `QuestPools.cpp:152-159`) in one atomic transaction.
    fn delete_unknown_quest_pools_db_like_cpp(
        &self,
        _pool_ids: Vec<u32>,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }

    /// Replace saved active quest rows for rotated/regenerated quest pools
    /// (`CHAR_DEL_POOL_QUEST_SAVE` + `CHAR_INS_POOL_QUEST_SAVE`, `QuestPools.cpp:50-63, 258-267`)
    /// in one atomic transaction.
    fn save_pool_quest_selections_db_like_cpp(
        &self,
        _pools: Vec<(u32, Vec<u32>)>,
    ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
        Box::pin(async { PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed })
    }
}
