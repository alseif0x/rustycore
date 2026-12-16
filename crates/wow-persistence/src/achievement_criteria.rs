// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free persistence contract for character achievements and criteria progress
//! (`AchievementMgr.cpp:230-356`, `character_achievement`, `character_achievement_progress`,
//! Part-2 Wave P2.51 / L18 & L24 / #48).

use crate::PersistenceFutureLikeCpp;

/// Outcome of an achievement / criteria DB write transaction with explicit COMMIT fence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AchievementCriteriaPersistenceOutcomeLikeCpp {
    Committed,
    DefinitelyRolledBack { reason: String },
    CommitOutcomeUnknown { reason: String },
}

/// Persisted row in `character_achievement` (`guid, achievement, date`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterAchievementPersistRowLikeCpp {
    pub achievement_id: u32,
    pub date: i64,
}

/// Persisted row in `character_achievement_progress` (`guid, criteria, counter, date`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterCriteriaProgressPersistRowLikeCpp {
    pub criteria_id: u32,
    pub counter: u64,
    pub date: i64,
}

/// SQLx-free port mirroring C++ `PlayerAchievementMgr::LoadFromDB` / `SaveToDB` / `DeleteFromDB`
/// (`AchievementMgr.cpp:230-356`).
pub trait AchievementCriteriaPersistencePortLikeCpp: Send + Sync {
    fn load_character_achievements_like_cpp(
        &self,
        character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterAchievementPersistRowLikeCpp>, String>>;

    fn load_character_criteria_progress_like_cpp(
        &self,
        character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<
        '_,
        Result<Vec<CharacterCriteriaProgressPersistRowLikeCpp>, String>,
    >;

    fn save_character_achievements_and_criteria_like_cpp<'a>(
        &'a self,
        character_guid_low: u64,
        earned: &'a [CharacterAchievementPersistRowLikeCpp],
        progress: &'a [CharacterCriteriaProgressPersistRowLikeCpp],
    ) -> PersistenceFutureLikeCpp<'a, AchievementCriteriaPersistenceOutcomeLikeCpp>;

    fn delete_character_achievements_and_criteria_like_cpp(
        &self,
        character_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, AchievementCriteriaPersistenceOutcomeLikeCpp>;
}
