// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.15 WotLK 3.4.3 Achievement & Criteria runtime engine
//! (`AchievementMgr.cpp`, `CriteriaHandler.cpp`, `DBCEnums.h:463-555`, L18 / #48).
//!
//! Provides:
//! - Canonical C++ 3.4.3 `CriteriaTypeLikeCpp` and `CriteriaProgressModeLikeCpp`
//!   (`PROGRESS_SET`, `PROGRESS_ACCUMULATE`, `PROGRESS_HIGHEST`)
//! - `HubRef::all_achievement_login_data_like_cpp()` (`AchievementMgr::SendAllData`,
//!   sending all earned achievements and criteria progress in `SMSG_ALL_ACHIEVEMENT_DATA`)
//! - `HubRef::update_achievement_criteria_like_cpp()` (`AchievementMgr::UpdateCriteria`,
//!   evaluating WotLK milestone rules, updating canonical `Player` achievement/criteria
//!   state, sending `CriteriaUpdate` + `AchievementEarned`, and broadcasting awards
//!   to nearby players)

use wow_core::pack_session_wow_time;
use wow_entities::{Player, PlayerAchievementCriteriaRecord, PlayerAchievementRecord};
use wow_packet::packets::misc::{
    AchievementEarned, AchievementProgress, AllAchievementData, CriteriaUpdate, EarnedAchievement,
};

use crate::session::{HubRef, SessionCore};
use crate::session::connection_identity::unix_now;

/// Returns `true` if a WoW 3.4.3 race ID belongs to the Alliance faction.
#[must_use]
const fn player_is_alliance_race_like_cpp(race: u8) -> bool {
    matches!(race, 1 | 3 | 4 | 7 | 11 | 22 | 25 | 29 | 30 | 32 | 34 | 37 | 52)
}

#[must_use]
const fn default_progress_mode_for_criteria_type_like_cpp(
    criteria_type: CriteriaTypeLikeCpp,
) -> CriteriaProgressModeLikeCpp {
    match criteria_type {
        CriteriaTypeLikeCpp::ReachLevel
        | CriteriaTypeLikeCpp::CompleteQuestsCount
        | CriteriaTypeLikeCpp::TotalExaltedFactions
        | CriteriaTypeLikeCpp::TotalReveredFactions
        | CriteriaTypeLikeCpp::TotalHonoredFactions
        | CriteriaTypeLikeCpp::MostMoneyOwned
        | CriteriaTypeLikeCpp::SkillRaised
        | CriteriaTypeLikeCpp::AchieveSkillStep => CriteriaProgressModeLikeCpp::Highest,
        _ => CriteriaProgressModeLikeCpp::Accumulate,
    }
}

/// C++ `CriteriaType` (`DBCEnums.h:463-555`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum CriteriaTypeLikeCpp {
    KillCreature = 0,
    WinBattleground = 1,
    ReachLevel = 5,
    SkillRaised = 7,
    EarnAchievement = 8,
    CompleteQuestsCount = 9,
    CompleteQuestsInZone = 11,
    CurrencyGained = 12,
    DamageDealt = 13,
    CompleteDailyQuest = 14,
    ParticipateInBattleground = 15,
    DieOnMap = 16,
    DieAnywhere = 17,
    CompleteQuest = 27,
    BeSpellTarget = 28,
    CastSpell = 29,
    WinArena = 32,
    LearnOrKnowSpell = 34,
    EarnHonorableKill = 35,
    AcquireItem = 36,
    AchieveSkillStep = 40,
    UseItem = 41,
    LootItem = 42,
    RevealWorldMapOverlay = 43,
    ReputationGained = 46,
    TotalExaltedFactions = 47,
    HealingDone = 55,
    DeliveredKillingBlow = 56,
    MoneyLootedFromCreatures = 67,
    PlayerTriggerGameEvent = 73,
    WinDuel = 76,
    LoseDuel = 77,
    KillAnyCreature = 78,
    MostMoneyOwned = 86,
    TotalReveredFactions = 87,
    TotalHonoredFactions = 88,
    DefeatDungeonEncounterWhileEligibleForLoot = 97,
    DefeatDungeonEncounter = 165,
}

impl CriteriaTypeLikeCpp {
    /// Convert raw 3.4.3 `Criteria.db2` `Type` value into [`CriteriaTypeLikeCpp`].
    #[must_use]
    pub const fn from_u16(raw: u16) -> Option<Self> {
        match raw {
            0 => Some(Self::KillCreature),
            1 => Some(Self::WinBattleground),
            5 => Some(Self::ReachLevel),
            7 => Some(Self::SkillRaised),
            8 => Some(Self::EarnAchievement),
            9 => Some(Self::CompleteQuestsCount),
            11 => Some(Self::CompleteQuestsInZone),
            12 => Some(Self::CurrencyGained),
            13 => Some(Self::DamageDealt),
            14 => Some(Self::CompleteDailyQuest),
            15 => Some(Self::ParticipateInBattleground),
            16 => Some(Self::DieOnMap),
            17 => Some(Self::DieAnywhere),
            27 => Some(Self::CompleteQuest),
            28 => Some(Self::BeSpellTarget),
            29 => Some(Self::CastSpell),
            32 => Some(Self::WinArena),
            34 => Some(Self::LearnOrKnowSpell),
            35 => Some(Self::EarnHonorableKill),
            36 => Some(Self::AcquireItem),
            40 => Some(Self::AchieveSkillStep),
            41 => Some(Self::UseItem),
            42 => Some(Self::LootItem),
            43 => Some(Self::RevealWorldMapOverlay),
            46 => Some(Self::ReputationGained),
            47 => Some(Self::TotalExaltedFactions),
            55 => Some(Self::HealingDone),
            56 => Some(Self::DeliveredKillingBlow),
            67 => Some(Self::MoneyLootedFromCreatures),
            73 => Some(Self::PlayerTriggerGameEvent),
            76 => Some(Self::WinDuel),
            77 => Some(Self::LoseDuel),
            78 => Some(Self::KillAnyCreature),
            86 => Some(Self::MostMoneyOwned),
            87 => Some(Self::TotalReveredFactions),
            88 => Some(Self::TotalHonoredFactions),
            97 => Some(Self::DefeatDungeonEncounterWhileEligibleForLoot),
            165 => Some(Self::DefeatDungeonEncounter),
            _ => None,
        }
    }
}

/// C++ `CriteriaHandler::ProgressType` (`CriteriaHandler.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriteriaProgressModeLikeCpp {
    Set,
    Accumulate,
    Highest,
}

/// One threshold achievement rule triggered by a criteria counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AchievementThresholdRuleLikeCpp {
    pub criteria_id: u32,
    pub achievement_id: u32,
    pub required_count: u64,
}

/// Result returned by [`HubRef::update_achievement_criteria_like_cpp`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AchievementCriteriaUpdateOutcomeLikeCpp {
    pub criteria_updated: Vec<(u32, u64)>,
    pub achievements_earned: Vec<u32>,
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

/// Compute the next criteria counter under C++ `CriteriaHandler::SetCriteriaProgress` semantics.
pub fn compute_next_criteria_counter_like_cpp(
    current: u64,
    value: u64,
    mode: CriteriaProgressModeLikeCpp,
) -> Option<u64> {
    let next = match mode {
        CriteriaProgressModeLikeCpp::Set => value,
        CriteriaProgressModeLikeCpp::Accumulate => current.saturating_add(value),
        CriteriaProgressModeLikeCpp::Highest => current.max(value),
    };
    (next != current).then_some(next)
}

/// Resolve the default built-in WotLK milestone rule table and progress mode for a `CriteriaType`.
pub fn builtin_wotlk_rules_for_criteria_type_like_cpp(
    criteria_type: CriteriaTypeLikeCpp,
) -> Option<(u32, CriteriaProgressModeLikeCpp, &'static [AchievementThresholdRuleLikeCpp])> {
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

/// Pure canonical `Player` criteria progress & achievement award mutation
/// (`CriteriaHandler::SetCriteriaProgress` + `AchievementMgr::CompletedAchievement`).
pub fn apply_criteria_progress_to_player_like_cpp(
    player: &mut Player,
    criteria_id: u32,
    value: u64,
    mode: CriteriaProgressModeLikeCpp,
    rules: &[AchievementThresholdRuleLikeCpp],
    now_secs: u64,
) -> (Option<u64>, Vec<u32>) {
    let state = player.gameplay_state_mut();
    let current = state
        .achievement_criteria
        .iter()
        .find(|row| row.criteria_id == criteria_id)
        .map(|row| row.counter)
        .unwrap_or(0);
    let next_opt = compute_next_criteria_counter_like_cpp(current, value, mode);
    let effective_counter = next_opt.unwrap_or(current);
    if let Some(next) = next_opt {
        if let Some(existing) = state
            .achievement_criteria
            .iter_mut()
            .find(|row| row.criteria_id == criteria_id)
        {
            existing.counter = next;
            existing.completed_at = Some(now_secs);
        } else {
            state
                .achievement_criteria
                .push(PlayerAchievementCriteriaRecord {
                    criteria_id,
                    counter: next,
                    completed_at: Some(now_secs),
                });
        }
    }
    let mut earned = Vec::new();
    for rule in rules {
        if rule.criteria_id != criteria_id || effective_counter < rule.required_count {
            continue;
        }
        if !state
            .achievements
            .iter()
            .any(|row| row.achievement_id == rule.achievement_id)
        {
            state.achievements.push(PlayerAchievementRecord {
                achievement_id: rule.achievement_id,
                completed_at: Some(now_secs),
            });
            earned.push(rule.achievement_id);
        }
    }
    (next_opt, earned)
}

/// C++ `AchievementMgr::UpdateCriteria` on the session's canonical `Player`
/// without requiring `HubRef` (used by narrow owners such as quest/XP rewards).
pub fn update_achievement_criteria_canonical_like_cpp(
    core: &SessionCore,
    criteria_type: CriteriaTypeLikeCpp,
    value: u64,
) -> AchievementCriteriaUpdateOutcomeLikeCpp {
    let mut outcome = AchievementCriteriaUpdateOutcomeLikeCpp::default();
    if core.account_state.cannot_earn_achievements
        || core.player_is_game_master_canonical_like_cpp() != Some(false)
        || value == 0
    {
        return outcome;
    }
    let Some(guid) = core.player_guid() else {
        return outcome;
    };
    let now_secs = unix_now().max(0) as u64;
    if let Some(catalog) = core.directory.criteria_tree_catalog.as_ref() {
        let mode = default_progress_mode_for_criteria_type_like_cpp(criteria_type);
        let db2_outcome = core
            .with_owned_player_mut_like_cpp(|player| {
                let is_alliance = player_is_alliance_race_like_cpp(player.unit().data().race);
                catalog.evaluate_event_on_player_like_cpp(
                    player,
                    criteria_type,
                    0,
                    value,
                    mode,
                    is_alliance,
                    now_secs,
                )
            })
            .unwrap_or_default();
        if !db2_outcome.criteria_updated.is_empty() || !db2_outcome.achievements_earned.is_empty() {
            let offset = core.account_state.timezone_offset_minutes;
            let packed_date = pack_session_wow_time(now_secs as i64, offset);
            for &(criteria_id, quantity) in &db2_outcome.criteria_updated {
                core.send_packet(&CriteriaUpdate(AchievementProgress {
                    id: criteria_id,
                    player: guid,
                    quantity,
                    packed_date,
                }));
            }
            let realm = core.virtual_realm_address();
            for &achievement_id in &db2_outcome.achievements_earned {
                core.send_packet(&AchievementEarned(EarnedAchievement {
                    id: achievement_id,
                    packed_date,
                    owner: guid,
                    realm,
                }));
            }
            return db2_outcome;
        }
    }
    let Some((criteria_id, mode, rules)) =
        builtin_wotlk_rules_for_criteria_type_like_cpp(criteria_type)
    else {
        return outcome;
    };
    let Some((new_counter, newly_earned)) = core.with_owned_player_mut_like_cpp(|player| {
        apply_criteria_progress_to_player_like_cpp(
            player,
            criteria_id,
            value,
            mode,
            rules,
            now_secs,
        )
    }) else {
        return outcome;
    };

    let offset = core.account_state.timezone_offset_minutes;
    let packed_date = pack_session_wow_time(now_secs as i64, offset);
    if let Some(counter) = new_counter {
        outcome.criteria_updated.push((criteria_id, counter));
        if !newly_earned.is_empty() {
            core.send_packet(&CriteriaUpdate(AchievementProgress {
                id: criteria_id,
                player: guid,
                quantity: counter,
                packed_date,
            }));
        }
    }
    let realm = core.virtual_realm_address();
    for achievement_id in newly_earned {
        let award = EarnedAchievement {
            id: achievement_id,
            packed_date,
            owner: guid,
            realm,
        };
        core.send_packet(&AchievementEarned(award));
        outcome.achievements_earned.push(achievement_id);
    }
    outcome
}

impl HubRef<'_> {
    /// C++ `AchievementMgr::SendAllData` (`AchievementMgr.cpp`): serializes EVERY
    /// earned achievement and criteria progress row on the canonical Player into
    /// `SMSG_ALL_ACHIEVEMENT_DATA`.
    pub fn all_achievement_login_data_like_cpp(&self) -> AllAchievementData {
        let Some(guid) = self.core.player_guid() else {
            return AllAchievementData::default();
        };
        let offset = self.core.account_state.timezone_offset_minutes;
        let realm = self.core.virtual_realm_address();
        self.core
            .with_owned_player_like_cpp(|player| {
                let state = player.gameplay_state();
                let earned = state
                    .achievements
                    .iter()
                    .filter_map(|row| {
                        Some(EarnedAchievement {
                            id: row.achievement_id,
                            owner: guid,
                            packed_date: pack_session_wow_time(row.completed_at? as i64, offset),
                            realm,
                        })
                    })
                    .collect();
                let progress = state
                    .achievement_criteria
                    .iter()
                    .filter_map(|row| {
                        Some(AchievementProgress {
                            id: row.criteria_id,
                            player: guid,
                            quantity: row.counter,
                            packed_date: pack_session_wow_time(row.completed_at? as i64, offset),
                        })
                    })
                    .collect();
                AllAchievementData { earned, progress }
            })
            .unwrap_or_default()
    }

    /// C++ `AchievementMgr::UpdateCriteria` (`AchievementMgr.cpp`): evaluates a
    /// criteria progress update against canonical Player state, emits
    /// `CriteriaUpdate` and `AchievementEarned` packets, and broadcasts awards
    /// to nearby visible players.
    pub fn update_achievement_criteria_like_cpp(
        &self,
        criteria_type: CriteriaTypeLikeCpp,
        value: u64,
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        if !self.can_earn_loot_money_criteria() || value == 0 {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        }
        if let (Some(catalog), Some(guid)) = (
            self.core.directory.criteria_tree_catalog.as_ref(),
            self.core.player_guid(),
        ) {
            let now_secs = unix_now().max(0) as u64;
            let mode = default_progress_mode_for_criteria_type_like_cpp(criteria_type);
            let db2_outcome = self
                .core
                .with_owned_player_mut_like_cpp(|player| {
                    let is_alliance = player_is_alliance_race_like_cpp(player.unit().data().race);
                    catalog.evaluate_event_on_player_like_cpp(
                        player,
                        criteria_type,
                        0,
                        value,
                        mode,
                        is_alliance,
                        now_secs,
                    )
                })
                .unwrap_or_default();
            if !db2_outcome.criteria_updated.is_empty()
                || !db2_outcome.achievements_earned.is_empty()
            {
                let offset = self.core.account_state.timezone_offset_minutes;
                let packed_date = pack_session_wow_time(now_secs as i64, offset);
                for &(criteria_id, quantity) in &db2_outcome.criteria_updated {
                    self.core.send_packet(&CriteriaUpdate(AchievementProgress {
                        id: criteria_id,
                        player: guid,
                        quantity,
                        packed_date,
                    }));
                }
                let realm = self.core.virtual_realm_address();
                for &achievement_id in &db2_outcome.achievements_earned {
                    let award = EarnedAchievement {
                        id: achievement_id,
                        packed_date,
                        owner: guid,
                        realm,
                    };
                    self.core.send_packet(&AchievementEarned(award));
                    self.broadcast_achievement_award_like_cpp(guid, award, now_secs);
                }
                return db2_outcome;
            }
        }
        let Some((criteria_id, mode, rules)) =
            builtin_wotlk_rules_for_criteria_type_like_cpp(criteria_type)
        else {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        };
        self.apply_criteria_progress_and_rules_like_cpp(criteria_id, value, mode, rules)
    }

    /// C++ `Player::RewardHonor` honorable-kill progression (`Player.cpp:6604-6630`):
    /// computes WotLK 3.4.3 HK honor, grants honor XP on canonical `Player`, and
    /// triggers `CriteriaTypeLikeCpp::EarnHonorableKill`.
    pub fn reward_honorable_kill_like_cpp(
        &self,
        killer_level: u8,
        victim_level: u8,
        group_size: u32,
    ) -> (u32, AchievementCriteriaUpdateOutcomeLikeCpp) {
        let honor_gain_pct = self
            .core
            .with_owned_player_like_cpp(|player| {
                crate::session::PlayerStatAuraView::honor_gain_max_positive_pct(
                    player,
                    self.catalogs.player_stat_aura_catalogs(),
                )
            })
            .flatten()
            .unwrap_or(0);
        let Some(honor) = calculate_honorable_kill_honor_with_aura_pct_like_cpp(
            killer_level,
            victim_level,
            group_size,
            honor_gain_pct,
        ) else {
            return (0, AchievementCriteriaUpdateOutcomeLikeCpp::default());
        };
        if honor > 0 {
            let _ = self.core.with_owned_player_mut_like_cpp(|player| {
                let _ = player.add_honor_xp_like_cpp(honor, killer_level);
            });
        }
        let outcome =
            self.update_achievement_criteria_like_cpp(CriteriaTypeLikeCpp::EarnHonorableKill, 1);
        (honor, outcome)
    }

    /// Apply a criteria counter update against an arbitrary slice of threshold rules
    /// (`CriteriaHandler::SetCriteriaProgress` + `AchievementMgr::CompletedAchievement`).
    pub fn apply_criteria_progress_and_rules_like_cpp(
        &self,
        criteria_id: u32,
        value: u64,
        mode: CriteriaProgressModeLikeCpp,
        rules: &[AchievementThresholdRuleLikeCpp],
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        let mut outcome = AchievementCriteriaUpdateOutcomeLikeCpp::default();
        if !self.can_earn_loot_money_criteria() || criteria_id == 0 {
            return outcome;
        }
        let Some(guid) = self.core.player_guid() else {
            return outcome;
        };
        let now_secs = unix_now().max(0) as u64;
        let Some((new_counter, newly_earned)) =
            self.core.with_owned_player_mut_like_cpp(|player| {
                let state = player.gameplay_state_mut();
                let current = state
                    .achievement_criteria
                    .iter()
                    .find(|row| row.criteria_id == criteria_id)
                    .map(|row| row.counter)
                    .unwrap_or(0);
                let next_opt = compute_next_criteria_counter_like_cpp(current, value, mode);
                let effective_counter = next_opt.unwrap_or(current);
                if let Some(next) = next_opt {
                    if let Some(existing) = state
                        .achievement_criteria
                        .iter_mut()
                        .find(|row| row.criteria_id == criteria_id)
                    {
                        existing.counter = next;
                        existing.completed_at = Some(now_secs);
                    } else {
                        state
                            .achievement_criteria
                            .push(PlayerAchievementCriteriaRecord {
                                criteria_id,
                                counter: next,
                                completed_at: Some(now_secs),
                            });
                    }
                }
                let mut earned = Vec::new();
                for rule in rules {
                    if rule.criteria_id != criteria_id || effective_counter < rule.required_count {
                        continue;
                    }
                    if !state
                        .achievements
                        .iter()
                        .any(|row| row.achievement_id == rule.achievement_id)
                    {
                        state.achievements.push(PlayerAchievementRecord {
                            achievement_id: rule.achievement_id,
                            completed_at: Some(now_secs),
                        });
                        earned.push(rule.achievement_id);
                    }
                }
                (next_opt, earned)
            })
        else {
            return outcome;
        };

        let offset = self.core.account_state.timezone_offset_minutes;
        let packed_date = pack_session_wow_time(now_secs as i64, offset);

        if let Some(counter) = new_counter {
            self.core.send_packet(&CriteriaUpdate(AchievementProgress {
                id: criteria_id,
                player: guid,
                quantity: counter,
                packed_date,
            }));
            outcome.criteria_updated.push((criteria_id, counter));
        }

        let realm = self.core.virtual_realm_address();
        for achievement_id in newly_earned {
            let award = EarnedAchievement {
                id: achievement_id,
                packed_date,
                owner: guid,
                realm,
            };
            self.core.send_packet(&AchievementEarned(award));
            self.broadcast_achievement_award_like_cpp(guid, award, now_secs);
            outcome.achievements_earned.push(achievement_id);
        }

        outcome
    }
}

/// C++ `Trinity::XP::GetGrayLevel` (`Formulas.h:67-86`).
#[must_use]
pub fn xp_gray_level_like_cpp(pl_level: u8) -> u8 {
    if pl_level < 7 {
        0
    } else if pl_level < 35 {
        let mut count = 0u8;
        for lvl in 15..=pl_level {
            if lvl % 5 == 0 {
                count = count.saturating_add(1);
            }
        }
        (pl_level - 7).saturating_sub(count.saturating_sub(1))
    } else {
        pl_level.saturating_sub(10)
    }
}

/// C++ `Trinity::Honor::hk_honor_at_level_f` (`Formulas.h:52-57`).
#[must_use]
pub fn hk_honor_at_level_f_like_cpp(level: u8, multiplier: f32) -> f32 {
    multiplier * f32::from(level) * 1.55
}

/// C++ `Player::RewardHonor` honorable kill formula (`Player.cpp:6604-6638`).
/// Applies `SPELL_AURA_MOD_HONOR_GAIN_PCT` (`GetMaxPositiveAuraModifier`) in `f32`
/// before integer truncation. Returns `None` when the victim is gray.
#[must_use]
pub fn calculate_honorable_kill_honor_with_aura_pct_like_cpp(
    killer_level: u8,
    victim_level: u8,
    group_size: u32,
    honor_gain_max_positive_pct: i32,
) -> Option<u32> {
    let gray = xp_gray_level_like_cpp(killer_level);
    if victim_level <= gray || killer_level <= gray {
        return None;
    }
    let base = hk_honor_at_level_f_like_cpp(killer_level, 1.0);
    let scaled =
        (base * f32::from(victim_level - gray) / f32::from(killer_level - gray)).ceil();
    let per_player = if group_size > 1 {
        scaled / (group_size as f32)
    } else {
        scaled
    };
    let pct = honor_gain_max_positive_pct.max(0);
    let boosted = per_player + per_player * (pct as f32 / 100.0_f32);
    Some(boosted.max(0.0) as u32)
}

/// C++ `Player::RewardHonor` honorable kill formula (`Player.cpp:6604-6630`).
/// Returns `None` when the victim is gray (`victim_level <= gray_level`).
#[must_use]
pub fn calculate_honorable_kill_honor_like_cpp(
    killer_level: u8,
    victim_level: u8,
    group_size: u32,
) -> Option<u32> {
    calculate_honorable_kill_honor_with_aura_pct_like_cpp(killer_level, victim_level, group_size, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn criteria_progress_modes_match_cpp_semantics() {
        assert_eq!(
            compute_next_criteria_counter_like_cpp(10, 10, CriteriaProgressModeLikeCpp::Set),
            None
        );
        assert_eq!(
            compute_next_criteria_counter_like_cpp(10, 25, CriteriaProgressModeLikeCpp::Set),
            Some(25)
        );
        assert_eq!(
            compute_next_criteria_counter_like_cpp(10, 5, CriteriaProgressModeLikeCpp::Accumulate),
            Some(15)
        );
        assert_eq!(
            compute_next_criteria_counter_like_cpp(20, 10, CriteriaProgressModeLikeCpp::Highest),
            None
        );
        assert_eq!(
            compute_next_criteria_counter_like_cpp(20, 30, CriteriaProgressModeLikeCpp::Highest),
            Some(30)
        );
    }

    #[test]
    fn builtin_wotlk_rules_cover_level_quests_hks_and_exalted() {
        let (crit_lvl, mode_lvl, lvl_rules) =
            builtin_wotlk_rules_for_criteria_type_like_cpp(CriteriaTypeLikeCpp::ReachLevel)
                .unwrap();
        assert_eq!(crit_lvl, WOTLK_REACH_LEVEL_CRITERION_ID);
        assert_eq!(mode_lvl, CriteriaProgressModeLikeCpp::Highest);
        assert_eq!(lvl_rules.len(), 8);
        assert_eq!(lvl_rules.first().unwrap().achievement_id, 6);
        assert_eq!(lvl_rules.last().unwrap().achievement_id, 13);

        let (_, mode_hk, hk_rules) =
            builtin_wotlk_rules_for_criteria_type_like_cpp(CriteriaTypeLikeCpp::EarnHonorableKill)
                .unwrap();
        assert_eq!(mode_hk, CriteriaProgressModeLikeCpp::Accumulate);
        assert_eq!(hk_rules.first().unwrap().achievement_id, 238);
        assert_eq!(hk_rules.last().unwrap().required_count, 100_000);
    }

    #[test]
    fn apply_criteria_progress_to_player_awards_milestones_without_duplicates() {
        let mut player = Player::new(None, false);
        let (crit_lvl, mode_lvl, lvl_rules) =
            builtin_wotlk_rules_for_criteria_type_like_cpp(CriteriaTypeLikeCpp::ReachLevel)
                .unwrap();

        // Level 5 updates criteria progress to 5, earns no achievement yet.
        let (c1, e1) =
            apply_criteria_progress_to_player_like_cpp(&mut player, crit_lvl, 5, mode_lvl, lvl_rules, 1000);
        assert_eq!(c1, Some(5));
        assert!(e1.is_empty());

        // Reaching Level 20 earns both Level 10 (6) and Level 20 (7).
        let (c2, e2) =
            apply_criteria_progress_to_player_like_cpp(&mut player, crit_lvl, 20, mode_lvl, lvl_rules, 2000);
        assert_eq!(c2, Some(20));
        assert_eq!(e2, vec![6, 7]);

        // Re-evaluating Level 20 is idempotent (no duplicate awards or criteria delta).
        let (c3, e3) =
            apply_criteria_progress_to_player_like_cpp(&mut player, crit_lvl, 20, mode_lvl, lvl_rules, 3000);
        assert_eq!(c3, None);
        assert!(e3.is_empty());

        // Accumulate 50 quests -> awards 50 Quests Completed (503).
        let (crit_q, mode_q, q_rules) =
            builtin_wotlk_rules_for_criteria_type_like_cpp(CriteriaTypeLikeCpp::CompleteQuestsCount)
                .unwrap();
        let (cq, eq) =
            apply_criteria_progress_to_player_like_cpp(&mut player, crit_q, 50, mode_q, q_rules, 4000);
        assert_eq!(cq, Some(50));
        assert_eq!(eq, vec![503]);
    }

    #[test]
    fn honorable_kill_honor_and_gray_level_match_cpp_343() {
        assert_eq!(xp_gray_level_like_cpp(6), 0);
        assert_eq!(xp_gray_level_like_cpp(80), 70);
        assert!((hk_honor_at_level_f_like_cpp(80, 1.0) - 124.0).abs() < 0.01);
        // Level 80 killing level 80 solo = 124 honor.
        assert_eq!(calculate_honorable_kill_honor_like_cpp(80, 80, 1), Some(124));
        // Level 80 killing level 70 (gray) = None.
        assert_eq!(calculate_honorable_kill_honor_like_cpp(80, 70, 1), None);
        // Level 80 killing level 80 in a 4-player group = 31 honor.
        assert_eq!(calculate_honorable_kill_honor_like_cpp(80, 80, 4), Some(31));
        // Level 80 vs 80 in 8-player group = 15.5 before truncation; +100% -> 31 (not 30), +25% -> 19 (not 18), negative clamped to 0 -> 15.
        assert_eq!(calculate_honorable_kill_honor_with_aura_pct_like_cpp(80, 80, 8, 100), Some(31));
        assert_eq!(calculate_honorable_kill_honor_with_aura_pct_like_cpp(80, 80, 8, 25), Some(19));
        assert_eq!(calculate_honorable_kill_honor_with_aura_pct_like_cpp(80, 80, 8, -30), Some(15));
        assert_eq!(CriteriaTypeLikeCpp::from_u16(5), Some(CriteriaTypeLikeCpp::ReachLevel));
        assert_eq!(
            CriteriaTypeLikeCpp::from_u16(165),
            Some(CriteriaTypeLikeCpp::DefeatDungeonEncounter)
        );
        assert_eq!(CriteriaTypeLikeCpp::from_u16(999), None);
    }
}
