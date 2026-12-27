// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! Built-in WotLK 3.4.3 milestone achievement threshold rules, split from
//! `achievements_runtime.rs` (`L18` / `#48`).

use super::achievements_runtime::{CriteriaProgressModeLikeCpp, CriteriaTypeLikeCpp};

/// One threshold achievement rule triggered by a criteria counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AchievementThresholdRuleLikeCpp {
    pub criteria_id: u32,
    pub achievement_id: u32,
    pub required_count: u64,
}

/// Canonical WotLK 3.4.3 Level milestone achievements (`ReachLevel = 5`,
/// `Achievement.db2` IDs `6..=13`: Level 10 through Level 80).
pub const WOTLK_REACH_LEVEL_CRITERION_ID: u32 = 3437;
pub const WOTLK_LEVEL_ACHIEVEMENTS_LIKE_CPP: &[AchievementThresholdRuleLikeCpp] = &[
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_REACH_LEVEL_CRITERION_ID,
        achievement_id: 6, // Level 10
        required_count: 10,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_REACH_LEVEL_CRITERION_ID,
        achievement_id: 7, // Level 20
        required_count: 20,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_REACH_LEVEL_CRITERION_ID,
        achievement_id: 8, // Level 30
        required_count: 30,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_REACH_LEVEL_CRITERION_ID,
        achievement_id: 9, // Level 40
        required_count: 40,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_REACH_LEVEL_CRITERION_ID,
        achievement_id: 10, // Level 50
        required_count: 50,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_REACH_LEVEL_CRITERION_ID,
        achievement_id: 11, // Level 60
        required_count: 60,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_REACH_LEVEL_CRITERION_ID,
        achievement_id: 12, // Level 70
        required_count: 70,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_REACH_LEVEL_CRITERION_ID,
        achievement_id: 13, // Level 80
        required_count: 80,
    },
];

/// Canonical WotLK 3.4.3 Quests Completed milestone achievements (`CompleteQuestsCount = 9`).
pub const WOTLK_QUEST_COUNT_CRITERION_ID: u32 = 3438;
pub const WOTLK_QUEST_COUNT_ACHIEVEMENTS_LIKE_CPP: &[AchievementThresholdRuleLikeCpp] = &[
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_QUEST_COUNT_CRITERION_ID,
        achievement_id: 503, // 50 Quests Completed
        required_count: 50,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_QUEST_COUNT_CRITERION_ID,
        achievement_id: 504, // 100 Quests Completed
        required_count: 100,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_QUEST_COUNT_CRITERION_ID,
        achievement_id: 505, // 250 Quests Completed
        required_count: 250,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_QUEST_COUNT_CRITERION_ID,
        achievement_id: 506, // 500 Quests Completed
        required_count: 500,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_QUEST_COUNT_CRITERION_ID,
        achievement_id: 507, // 1000 Quests Completed
        required_count: 1000,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_QUEST_COUNT_CRITERION_ID,
        achievement_id: 508, // 1500 Quests Completed
        required_count: 1500,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_QUEST_COUNT_CRITERION_ID,
        achievement_id: 978, // 3000 Quests Completed
        required_count: 3000,
    },
];

/// Canonical WotLK 3.4.3 Honorable Kill milestone achievements (`EarnHonorableKill = 35`).
pub const WOTLK_HONORABLE_KILLS_CRITERION_ID: u32 = 3439;
pub const WOTLK_HONORABLE_KILL_ACHIEVEMENTS_LIKE_CPP: &[AchievementThresholdRuleLikeCpp] = &[
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 238, // An Honorable Kill
        required_count: 1,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 513, // 100 Honorable Kills
        required_count: 100,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 515, // 500 Honorable Kills
        required_count: 500,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 516, // 1000 Honorable Kills
        required_count: 1000,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 512, // 5000 Honorable Kills
        required_count: 5000,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 509, // 10000 Honorable Kills
        required_count: 10_000,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 239, // 25000 Honorable Kills
        required_count: 25_000,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 869, // 50000 Honorable Kills
        required_count: 50_000,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_HONORABLE_KILLS_CRITERION_ID,
        achievement_id: 870, // 100000 Honorable Kills
        required_count: 100_000,
    },
];

/// Canonical WotLK 3.4.3 Total Exalted Factions milestone achievements (`TotalExaltedFactions = 47`).
pub const WOTLK_EXALTED_FACTIONS_CRITERION_ID: u32 = 3440;
pub const WOTLK_EXALTED_FACTION_ACHIEVEMENTS_LIKE_CPP: &[AchievementThresholdRuleLikeCpp] = &[
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 522, // Somebody Likes Me (1)
        required_count: 1,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 523, // 5 Exalted Reputations
        required_count: 5,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 524, // 10 Exalted Reputations
        required_count: 10,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 521, // 15 Exalted Reputations
        required_count: 15,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 520, // 20 Exalted Reputations
        required_count: 20,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 519, // 25 Exalted Reputations
        required_count: 25,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 518, // 30 Exalted Reputations
        required_count: 30,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 1014, // 35 Exalted Reputations
        required_count: 35,
    },
    AchievementThresholdRuleLikeCpp {
        criteria_id: WOTLK_EXALTED_FACTIONS_CRITERION_ID,
        achievement_id: 1015, // 40 Exalted Reputations
        required_count: 40,
    },
];

/// Resolve the default built-in WotLK milestone rule table and progress mode for a `CriteriaType`.
pub fn builtin_wotlk_rules_for_criteria_type_like_cpp(
    criteria_type: CriteriaTypeLikeCpp,
) -> Option<(
    u32,
    CriteriaProgressModeLikeCpp,
    &'static [AchievementThresholdRuleLikeCpp],
)> {
    match criteria_type {
        CriteriaTypeLikeCpp::ReachLevel => Some((
            WOTLK_REACH_LEVEL_CRITERION_ID,
            CriteriaProgressModeLikeCpp::Highest,
            WOTLK_LEVEL_ACHIEVEMENTS_LIKE_CPP,
        )),
        CriteriaTypeLikeCpp::CompleteQuestsCount => Some((
            WOTLK_QUEST_COUNT_CRITERION_ID,
            CriteriaProgressModeLikeCpp::Highest,
            WOTLK_QUEST_COUNT_ACHIEVEMENTS_LIKE_CPP,
        )),
        CriteriaTypeLikeCpp::EarnHonorableKill => Some((
            WOTLK_HONORABLE_KILLS_CRITERION_ID,
            CriteriaProgressModeLikeCpp::Accumulate,
            WOTLK_HONORABLE_KILL_ACHIEVEMENTS_LIKE_CPP,
        )),
        CriteriaTypeLikeCpp::TotalExaltedFactions => Some((
            WOTLK_EXALTED_FACTIONS_CRITERION_ID,
            CriteriaProgressModeLikeCpp::Highest,
            WOTLK_EXALTED_FACTION_ACHIEVEMENTS_LIKE_CPP,
        )),
        _ => None,
    }
}
