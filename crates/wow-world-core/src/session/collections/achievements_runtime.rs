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
use super::wotlk_achievement_rules::{
    AchievementThresholdRuleLikeCpp, builtin_wotlk_rules_for_criteria_type_like_cpp,
};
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
        | CriteriaTypeLikeCpp::WinAnyRankedArena
        | CriteriaTypeLikeCpp::EarnTeamArenaRating
        | CriteriaTypeLikeCpp::EarnPersonalArenaRating
        | CriteriaTypeLikeCpp::MostMoneyOwned => CriteriaProgressModeLikeCpp::Highest,
        CriteriaTypeLikeCpp::SkillRaised
        | CriteriaTypeLikeCpp::EarnAchievement
        | CriteriaTypeLikeCpp::CompleteQuest
        | CriteriaTypeLikeCpp::LearnOrKnowSpell
        | CriteriaTypeLikeCpp::AchieveSkillStep
        | CriteriaTypeLikeCpp::RevealWorldMapOverlay
        | CriteriaTypeLikeCpp::ReputationGained
        | CriteriaTypeLikeCpp::TotalExaltedFactions
        | CriteriaTypeLikeCpp::TotalReveredFactions
        | CriteriaTypeLikeCpp::TotalHonoredFactions
        | CriteriaTypeLikeCpp::HonorableKills => CriteriaProgressModeLikeCpp::Set,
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
    /// C++ `CriteriaType::PVPKillInArea` (`DBCEnums.h:493`, `Player.cpp:6613`).
    PVPKillInArea = 31,
    WinArena = 32,
    LearnOrKnowSpell = 34,
    EarnHonorableKill = 35,
    AcquireItem = 36,
    /// C++ `CriteriaType::WinAnyRankedArena` (`DBCEnums.h:499`, `Arena.cpp:249, 259`).
    WinAnyRankedArena = 37,
    /// C++ `CriteriaType::EarnTeamArenaRating` (`DBCEnums.h:500`, `ArenaTeam.cpp:608`).
    EarnTeamArenaRating = 38,
    /// C++ `CriteriaType::EarnPersonalArenaRating` (`DBCEnums.h:501`, `ArenaTeam.cpp:448`).
    EarnPersonalArenaRating = 39,
    AchieveSkillStep = 40,
    UseItem = 41,
    LootItem = 42,
    RevealWorldMapOverlay = 43,
    ReputationGained = 46,
    TotalExaltedFactions = 47,
    /// C++ `CriteriaType::GotHaircut` (`DBCEnums.h:513`, `CharacterHandler.cpp:1730`).
    GotHaircut = 48,
    /// C++ `CriteriaType::DeliverKillingBlowToClass` (`DBCEnums.h:517`, `Player.cpp:6611`).
    DeliverKillingBlowToClass = 52,
    /// C++ `CriteriaType::DeliverKillingBlowToRace` (`DBCEnums.h:518`, `Player.cpp:6612`).
    DeliverKillingBlowToRace = 53,
    HealingDone = 55,
    DeliveredKillingBlow = 56,
    /// C++ `CriteriaType::MoneyEarnedFromQuesting` (`DBCEnums.h:527`, `Player.cpp:14773`).
    MoneyEarnedFromQuesting = 62,
    /// C++ `CriteriaType::MoneySpentAtBarberShop` (`DBCEnums.h:530`, `CharacterHandler.cpp:1719`).
    MoneySpentAtBarberShop = 65,
    MoneyLootedFromCreatures = 67,
    /// C++ `CriteriaType::KillPlayer` (`DBCEnums.h:535`, `Player.cpp:6615`).
    KillPlayer = 70,
    PlayerTriggerGameEvent = 73,
    WinDuel = 76,
    LoseDuel = 77,
    KillAnyCreature = 78,
    MostMoneyOwned = 86,
    TotalReveredFactions = 87,
    TotalHonoredFactions = 88,
    /// C++ `CriteriaType::AnyoneTriggerGameEventScenario` (`DBCEnums.h:554`, `GameEventSender.cpp:66`).
    AnyoneTriggerGameEventScenario = 92,
    DefeatDungeonEncounterWhileEligibleForLoot = 97,
    /// C++ `CriteriaType::HonorableKills` (`DBCEnums.h:578`, `Player.cpp:6610`).
    HonorableKills = 113,
    /// C++ `CriteriaType::CompletedLFGDungeonWithStrangers` (`DBCEnums.h:584`, `LFGMgr.cpp:1544`).
    CompletedLFGDungeonWithStrangers = 119,
    /// C++ `CriteriaType::CompleteQuestsCountForGuild` (`DBCEnums.h:599`).
    /// Contract note: TrinityCore 3.4.3 lists `134`/`135` as `FIXME: not triggered in code`;
    /// RustyCore triggers them strictly under `CRITERIA_FLAG_CU_GUILD` via `GuildAchievementMgr`.
    CompleteQuestsCountForGuild = 134,
    /// C++ `CriteriaType::HonorableKillsForGuild` (`DBCEnums.h:600`).
    /// Contract note: see [`Self::CompleteQuestsCountForGuild`].
    HonorableKillsForGuild = 135,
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
            31 => Some(Self::PVPKillInArea),
            32 => Some(Self::WinArena),
            34 => Some(Self::LearnOrKnowSpell),
            35 => Some(Self::EarnHonorableKill),
            36 => Some(Self::AcquireItem),
            37 => Some(Self::WinAnyRankedArena),
            38 => Some(Self::EarnTeamArenaRating),
            39 => Some(Self::EarnPersonalArenaRating),
            40 => Some(Self::AchieveSkillStep),
            41 => Some(Self::UseItem),
            42 => Some(Self::LootItem),
            43 => Some(Self::RevealWorldMapOverlay),
            46 => Some(Self::ReputationGained),
            47 => Some(Self::TotalExaltedFactions),
            48 => Some(Self::GotHaircut),
            52 => Some(Self::DeliverKillingBlowToClass),
            53 => Some(Self::DeliverKillingBlowToRace),
            55 => Some(Self::HealingDone),
            56 => Some(Self::DeliveredKillingBlow),
            62 => Some(Self::MoneyEarnedFromQuesting),
            65 => Some(Self::MoneySpentAtBarberShop),
            67 => Some(Self::MoneyLootedFromCreatures),
            70 => Some(Self::KillPlayer),
            73 => Some(Self::PlayerTriggerGameEvent),
            76 => Some(Self::WinDuel),
            77 => Some(Self::LoseDuel),
            78 => Some(Self::KillAnyCreature),
            86 => Some(Self::MostMoneyOwned),
            87 => Some(Self::TotalReveredFactions),
            88 => Some(Self::TotalHonoredFactions),
            92 => Some(Self::AnyoneTriggerGameEventScenario),
            97 => Some(Self::DefeatDungeonEncounterWhileEligibleForLoot),
            113 => Some(Self::HonorableKills),
            119 => Some(Self::CompletedLFGDungeonWithStrangers),
            134 => Some(Self::CompleteQuestsCountForGuild),
            135 => Some(Self::HonorableKillsForGuild),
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

/// Result returned by [`HubRef::update_achievement_criteria_like_cpp`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AchievementCriteriaUpdateOutcomeLikeCpp {
    pub criteria_updated: Vec<(u32, u64)>,
    pub achievements_earned: Vec<u32>,
}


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
    update_achievement_criteria_with_asset_canonical_like_cpp(core, criteria_type, 0, value)
}

/// Canonical `SessionCore` achievement criteria evaluation with explicit DB2 `asset`
/// (`CriteriaHandler::UpdateCriteria`, `CriteriaHandler.cpp:515-745`).
pub fn update_achievement_criteria_with_asset_canonical_like_cpp(
    core: &SessionCore,
    criteria_type: CriteriaTypeLikeCpp,
    asset: u32,
    value: u64,
) -> AchievementCriteriaUpdateOutcomeLikeCpp {
    let mut outcome = AchievementCriteriaUpdateOutcomeLikeCpp::default();
    if matches!(
        criteria_type,
        CriteriaTypeLikeCpp::CompleteQuestsCountForGuild
            | CriteriaTypeLikeCpp::HonorableKillsForGuild
    ) {
        let guild_out = super::guild_criteria_eval::evaluate_session_guild_criteria_like_cpp(
            core,
            criteria_type,
            asset,
            value,
        );
        outcome.criteria_updated = guild_out
            .criteria_updated
            .into_iter()
            .map(|(cid, qty, _)| (cid, qty))
            .collect();
        outcome.achievements_earned = guild_out.achievements_earned;
        return outcome;
    }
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
                    asset,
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
    if asset != 0 {
        return outcome;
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
        self.update_achievement_criteria_with_asset_like_cpp(criteria_type, 0, value)
    }

    /// C++ `AchievementMgr::UpdateCriteria` with explicit DB2 `asset` (`AchievementMgr.cpp`,
    /// `CriteriaHandler.cpp:1590-1658`).
    pub fn update_achievement_criteria_with_asset_like_cpp(
        &self,
        criteria_type: CriteriaTypeLikeCpp,
        asset: u32,
        value: u64,
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        if matches!(
            criteria_type,
            CriteriaTypeLikeCpp::CompleteQuestsCountForGuild
                | CriteriaTypeLikeCpp::HonorableKillsForGuild
        ) {
            let guild_out = super::guild_criteria_eval::evaluate_session_guild_criteria_like_cpp(
                self.core,
                criteria_type,
                asset,
                value,
            );
            return AchievementCriteriaUpdateOutcomeLikeCpp {
                criteria_updated: guild_out
                    .criteria_updated
                    .into_iter()
                    .map(|(cid, qty, _)| (cid, qty))
                    .collect(),
                achievements_earned: guild_out.achievements_earned,
            };
        }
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
                        asset,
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
        if asset != 0 {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        }
        let Some((criteria_id, mode, rules)) =
            builtin_wotlk_rules_for_criteria_type_like_cpp(criteria_type)
        else {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        };
        self.apply_criteria_progress_and_rules_like_cpp(criteria_id, value, mode, rules)
    }

    /// Evaluate `CriteriaTypeLikeCpp::PVPKillInArea` (`31`) across `area_id` and its
    /// `AreaTableStore` ancestor chain (C++ `DB2Manager::IsInArea(areaId, criteriaAreaId)`,
    /// `CriteriaHandler.cpp:1602-1606`), falling back to `zone_id` when `area_id == 0`.
    pub fn update_pvp_kill_in_area_criteria_like_cpp(&self, area_id: u32, zone_id: u32) {
        let mut candidate_areas: Vec<u32> = Vec::new();
        let primary = if area_id != 0 { area_id } else { zone_id };
        if primary != 0 {
            candidate_areas.push(primary);
            if let Some(area_store) = self.catalogs.area_table_store.as_deref() {
                for parent in area_store.parent_area_ids_like_cpp(primary) {
                    if !candidate_areas.contains(&parent) {
                        candidate_areas.push(parent);
                    }
                }
            }
            if zone_id != 0 && !candidate_areas.contains(&zone_id) {
                candidate_areas.push(zone_id);
            }
        }
        for candidate in candidate_areas {
            let _ = self.update_achievement_criteria_with_asset_like_cpp(
                CriteriaTypeLikeCpp::PVPKillInArea,
                candidate,
                1,
            );
        }
    }

    /// Dispatch C++ 3.4.3 PvP killing-blow & honorable-kill achievement criteria
    /// (`Unit.cpp:10609`, `Player.cpp:6607-6615`) strictly outside `MapManager`.
    pub fn reward_pvp_kill_criteria_like_cpp(
        &self,
        honorable: bool,
        victim_class: u8,
        victim_race: u8,
        killer_area_id: u32,
        killer_zone_id: u32,
    ) {
        // C++ `Unit::Kill` (`Unit.cpp:10609`): fires on any player killing blow.
        let _ = self.update_achievement_criteria_like_cpp(
            CriteriaTypeLikeCpp::DeliveredKillingBlow,
            1,
        );
        if !honorable {
            return;
        }
        // C++ `Player::RewardHonor` (`Player.cpp:6607-6615`).
        let lifetime_hks = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                let gs = player.gameplay_state_mut();
                gs.today_honorable_kills = gs.today_honorable_kills.saturating_add(1);
                gs.lifetime_honorable_kills = gs.lifetime_honorable_kills.saturating_add(1);
                u64::from(gs.lifetime_honorable_kills)
            })
            .unwrap_or(0);
        if lifetime_hks > 0 {
            let _ = self.update_achievement_criteria_like_cpp(
                CriteriaTypeLikeCpp::HonorableKills,
                lifetime_hks,
            );
        }
        if victim_class != 0 {
            let _ = self.update_achievement_criteria_with_asset_like_cpp(
                CriteriaTypeLikeCpp::DeliverKillingBlowToClass,
                u32::from(victim_class),
                1,
            );
        }
        if victim_race != 0 {
            let _ = self.update_achievement_criteria_with_asset_like_cpp(
                CriteriaTypeLikeCpp::DeliverKillingBlowToRace,
                u32::from(victim_race),
                1,
            );
        }
        self.update_pvp_kill_in_area_criteria_like_cpp(killer_area_id, killer_zone_id);
        let _ = self.update_achievement_criteria_like_cpp(CriteriaTypeLikeCpp::KillPlayer, 1);
        let _ = self
            .update_achievement_criteria_like_cpp(CriteriaTypeLikeCpp::HonorableKillsForGuild, 1);
    }

    /// Evaluate `CriteriaType::DamageDealt` (`13`) or `CriteriaType::HealingDone` (`55`)
    /// (`Unit.cpp:925,6338`, `CriteriaHandler.cpp:571-572,1565-1579`), enforcing the C++
    /// `CriteriaFailEvent::LeaveBattleground` (`3`) player-target + battleground filter
    /// strictly outside `MapManager`.
    pub fn update_damage_or_heal_criteria_like_cpp(
        &self,
        criteria_type: CriteriaTypeLikeCpp,
        effective_amount: u64,
        target_is_player: bool,
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        if !self.can_earn_loot_money_criteria() || effective_amount == 0 {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        }
        let (Some(catalog), Some(guid)) = (
            self.core.directory.criteria_tree_catalog.as_ref(),
            self.core.player_guid(),
        ) else {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        };
        let now_secs = unix_now().max(0) as u64;
        let outcome = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                let is_alliance = player_is_alliance_race_like_cpp(player.unit().data().race);
                let in_battleground = player.battleground_instance_id_like_cpp().is_some();
                catalog.evaluate_event_on_player_with_options_like_cpp(
                    player,
                    criteria_type,
                    0,
                    effective_amount,
                    CriteriaProgressModeLikeCpp::Accumulate,
                    is_alliance,
                    now_secs,
                    super::criteria_tree::CriteriaEventEvalOptionsLikeCpp {
                        exclude_criteria_id: None,
                        in_battleground,
                        target_is_player,
                    },
                )
            })
            .unwrap_or_default();
        if !outcome.criteria_updated.is_empty() || !outcome.achievements_earned.is_empty() {
            let offset = self.core.account_state.timezone_offset_minutes;
            let packed_date = pack_session_wow_time(now_secs as i64, offset);
            for &(criteria_id, quantity) in &outcome.criteria_updated {
                self.core.send_packet(&CriteriaUpdate(AchievementProgress {
                    id: criteria_id,
                    player: guid,
                    quantity,
                    packed_date,
                }));
            }
            let realm = self.core.virtual_realm_address();
            for &achievement_id in &outcome.achievements_earned {
                let award = EarnedAchievement {
                    id: achievement_id,
                    packed_date,
                    owner: guid,
                    realm,
                };
                self.core.send_packet(&AchievementEarned(award));
                self.broadcast_achievement_award_like_cpp(guid, award, now_secs);
            }
        }
        outcome
    }

    /// Evaluate a player criteria event on another online player (`target_guid`) via
    /// canonical `MapManager` and deliver `SMSG_CRITERIA_UPDATE` + `SMSG_ACHIEVEMENT_EARNED`
    /// over `PlayerRegistry` strictly outside `MapManager` (`Spell.cpp:3105`).
    pub fn update_remote_player_criteria_with_asset_like_cpp(
        &self,
        target_guid: wow_core::ObjectGuid,
        criteria_type: CriteriaTypeLikeCpp,
        asset: u32,
        value: u64,
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        use wow_packet::ServerPacket;
        if target_guid.is_empty() || !target_guid.is_player() || value == 0 {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        }
        if self.core.player_guid() == Some(target_guid) {
            return self.update_achievement_criteria_with_asset_like_cpp(
                criteria_type,
                asset,
                value,
            );
        }
        let Some(catalog) = self.core.directory.criteria_tree_catalog.as_ref() else {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        };
        let now_secs = unix_now().max(0) as u64;
        let mode = default_progress_mode_for_criteria_type_like_cpp(criteria_type);
        let outcome = self
            .core
            .mutate_canonical_player_by_guid_like_cpp(target_guid, |player| {
                if player.is_game_master_like_cpp() {
                    return AchievementCriteriaUpdateOutcomeLikeCpp::default();
                }
                let is_alliance = player_is_alliance_race_like_cpp(player.unit().data().race);
                catalog.evaluate_event_on_player_like_cpp(
                    player,
                    criteria_type,
                    asset,
                    value,
                    mode,
                    is_alliance,
                    now_secs,
                )
            })
            .unwrap_or_default();
        if !outcome.criteria_updated.is_empty() || !outcome.achievements_earned.is_empty() {
            let offset = self.core.account_state.timezone_offset_minutes;
            let packed_date = pack_session_wow_time(now_secs as i64, offset);
            for &(criteria_id, quantity) in &outcome.criteria_updated {
                let pkt = CriteriaUpdate(AchievementProgress {
                    id: criteria_id,
                    player: target_guid,
                    quantity,
                    packed_date,
                });
                let _ = crate::session::directory::send_online_packet_from_core_like_cpp(
                    self.core,
                    target_guid,
                    pkt.to_bytes(),
                );
            }
            let realm = self.core.virtual_realm_address();
            for &achievement_id in &outcome.achievements_earned {
                let pkt = AchievementEarned(EarnedAchievement {
                    id: achievement_id,
                    packed_date,
                    owner: target_guid,
                    realm,
                });
                let _ = crate::session::directory::send_online_packet_from_core_like_cpp(
                    self.core,
                    target_guid,
                    pkt.to_bytes(),
                );
            }
        }
        outcome
    }

    /// Evaluate `CriteriaType::MoneyLootedFromCreatures` (`67`, `LootHandler.cpp:178,192`)
    /// across the DB2 `CriteriaTreeCatalogLikeCpp`, optionally skipping
    /// `LOOT_MONEY_CRITERION` (`4093`) when the dedicated durable loot-money path already
    /// applied it (preventing double-counting).
    pub fn update_loot_money_extra_criteria_like_cpp(
        &self,
        copper_delta: u64,
        skip_legacy_4093: bool,
    ) -> AchievementCriteriaUpdateOutcomeLikeCpp {
        if !self.can_earn_loot_money_criteria() || copper_delta == 0 {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        }
        let (Some(catalog), Some(guid)) = (
            self.core.directory.criteria_tree_catalog.as_ref(),
            self.core.player_guid(),
        ) else {
            return AchievementCriteriaUpdateOutcomeLikeCpp::default();
        };
        let exclude = skip_legacy_4093.then_some(wow_persistence::LOOT_MONEY_CRITERION);
        let now_secs = unix_now().max(0) as u64;
        let outcome = self
            .core
            .with_owned_player_mut_like_cpp(|player| {
                let is_alliance = player_is_alliance_race_like_cpp(player.unit().data().race);
                catalog.evaluate_event_on_player_excluding_criteria_like_cpp(
                    player,
                    CriteriaTypeLikeCpp::MoneyLootedFromCreatures,
                    0,
                    copper_delta,
                    CriteriaProgressModeLikeCpp::Accumulate,
                    is_alliance,
                    now_secs,
                    exclude,
                )
            })
            .unwrap_or_default();
        if !outcome.criteria_updated.is_empty() || !outcome.achievements_earned.is_empty() {
            let offset = self.core.account_state.timezone_offset_minutes;
            let packed_date = pack_session_wow_time(now_secs as i64, offset);
            for &(criteria_id, quantity) in &outcome.criteria_updated {
                self.core.send_packet(&CriteriaUpdate(AchievementProgress {
                    id: criteria_id,
                    player: guid,
                    quantity,
                    packed_date,
                }));
            }
            let realm = self.core.virtual_realm_address();
            for &achievement_id in &outcome.achievements_earned {
                let award = EarnedAchievement {
                    id: achievement_id,
                    packed_date,
                    owner: guid,
                    realm,
                };
                self.core.send_packet(&AchievementEarned(award));
                self.broadcast_achievement_award_like_cpp(guid, award, now_secs);
            }
        }
        outcome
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
#[path = "../../../unit_tests/session/collections/achievements_runtime.rs"]
mod tests;
