// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.40 Dungeon Finder (`LFGMgr`) end-of-dungeon reward payouts
//! (`LFGMgr::RewardDungeonDoneFor`, `WorldSession::SendLfgPlayerReward`) and
//! daily LFG / daily quest reset scheduler (`World::DailyReset`,
//! `Player::DailyReset`, L27 / #48).

use std::collections::{BTreeSet, HashMap};

use wow_core::ObjectGuid;
use wow_data::progression_rewards::QuestMoneyRewardStore;
use wow_data::quest::{QuestStore, QuestTemplate};
use wow_data::quest_xp::QuestXpStore;
use wow_data::{LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonStoreLikeCpp};
use wow_entities::Player;
use wow_map::Map;
use wow_packet::packets::lfg::{DailyQuestsReset, LfgPlayerReward, LfgPlayerRewardEntry};
use wow_persistence::{
    PeriodicQuestResetPersistenceOutcomeLikeCpp, PeriodicQuestResetPersistencePortLikeCpp,
};

use crate::lfg_reward_grants::{
    LfgGrantedCurrencyLikeCpp, LfgGrantedItemLikeCpp, grant_lfg_reward_currency_like_cpp,
    grant_lfg_reward_item_like_cpp, grant_lfg_reward_xp_like_cpp,
};

/// C++ `LFG_SPELL_DUNGEON_COOLDOWN` (`LFGMgr.h:59`), cleared upon dungeon completion.
pub const LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP: u32 = 71_328;
/// C++ `LFG_SPELL_DUNGEON_DESERTER` (`LFGMgr.h:60`).
pub const LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP: u32 = 71_041;
/// C++ WotLK 3.4.3 heroic dungeon difficulty ID (`DIFFICULTY_HEROIC`).
pub const DIFFICULTY_HEROIC_DUNGEON_LIKE_CPP: u8 = 2;
/// C++ default daily quest / LFG reset hour (`CONFIG_DAILY_QUEST_RESET_TIME_HOUR = 3`).
pub const DAILY_QUEST_RESET_DEFAULT_HOUR_LIKE_CPP: u8 = 3;
/// C++ default weekly quest reset weekday (`CONFIG_WEEKLY_QUEST_RESET_TIME_WDAY = 3`, Wednesday; `0 = Sun .. 6 = Sat`).
pub const WEEKLY_QUEST_RESET_DEFAULT_WDAY_LIKE_CPP: u8 = 3;
/// Seconds in one calendar day (`DAY` in `Common.h`).
pub const SECONDS_PER_DAY_LIKE_CPP: i64 = 86_400;
/// Seconds in one calendar week (`WEEK` in `Common.h`).
pub const SECONDS_PER_WEEK_LIKE_CPP: i64 = 7 * SECONDS_PER_DAY_LIKE_CPP;

/// Per-player reward result emitted by [`reward_lfg_dungeon_done_on_map_like_cpp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfgDungeonRewardPayoutLikeCpp {
    pub player_guid: ObjectGuid,
    pub queued_slot: u32,
    pub actual_slot: u32,
    /// `false` for the first random dungeon of the day (`firstQuest`), `true` for repeat runs (`otherQuest`).
    pub already_done_today: bool,
    pub quest_id: u32,
    pub reward_money: u32,
    pub reward_xp: u32,
    pub xp_applied: bool,
    pub reward_items: Vec<(u32, u32)>,
    pub granted_items: Vec<LfgGrantedItemLikeCpp>,
    pub reward_currencies: Vec<(u32, u32)>,
    pub granted_currencies: Vec<LfgGrantedCurrencyLikeCpp>,
    /// Number of matched strangers (`5 - party_size_at_join`) for Heroic `CompletedLFGDungeonWithStrangers`.
    pub strangers_count: u8,
    pub cooldown_aura_removed: bool,
    pub packet: LfgPlayerReward,
}

/// Complete map-wide summary returned by [`reward_lfg_dungeon_done_on_map_like_cpp`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfgRewardCompletionSummaryLikeCpp {
    pub random_dungeon_id: u32,
    pub actual_dungeon_id: u32,
    pub payouts: Vec<LfgDungeonRewardPayoutLikeCpp>,
    /// `(player_guid, strangers_count)` recorded for every Heroic random/seasonal participant on the
    /// map with `strangers_count > 0`, even when no quest reward row exists (`LFGMgr.cpp:1539-1548`).
    pub heroic_stranger_credits: Vec<(ObjectGuid, u8)>,
    /// Visible aura slots cleared for `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`) per player,
    /// for emitting clearing `SMSG_AURA_UPDATE` packets strictly outside `MapManager` lock.
    pub cleared_cooldown_aura_slots: Vec<(ObjectGuid, Vec<u8>)>,
}

/// Outcome of resetting one player's daily quests and daily LFG random completions (`Player::DailyReset`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DailyQuestResetOutcomeLikeCpp {
    pub cleared_daily_quests: usize,
    pub cleared_df_quests: usize,
    pub packet: DailyQuestsReset,
}

fn compute_lfg_quest_money_like_cpp(
    quest: &QuestTemplate,
    player_level: u8,
    max_player_level: u8,
    money_store: Option<&QuestMoneyRewardStore>,
    xp_store: Option<&QuestXpStore>,
) -> (u32, u32) {
    let effective_level = if quest.quest_level > 0 {
        quest.quest_level as u32
    } else {
        u32::from(player_level)
    };
    let base_money = money_store
        .and_then(|s| s.get(effective_level))
        .and_then(|row| {
            row.difficulty
                .get(quest.reward_money_difficulty as usize)
                .copied()
        })
        .map(|base| {
            ((base as f32) * quest.reward_money_multiplier)
                .round()
                .max(0.0) as u32
        })
        .unwrap_or(0);

    let raw_xp = xp_store
        .map(|s| {
            s.calculate_xp(
                effective_level as i32,
                player_level,
                quest.reward_xp_difficulty,
                quest.reward_xp_multiplier,
                0,
            )
        })
        .unwrap_or(0);

    // C++ `Player::GetQuestMoneyReward` / `GetQuestXPReward`: at max level, quest XP
    // converts into bonus money (`reward_bonus_money`) and `AddedXP` becomes 0.
    if player_level >= max_player_level {
        (base_money.saturating_add(quest.reward_bonus_money), 0)
    } else {
        (base_money, raw_xp)
    }
}

/// Execute C++ `LFGMgr::RewardDungeonDoneFor` (`LFGMgr.cpp:1500-1577`) against all
/// eligible participants currently present on the canonical instance `Map`.
///
/// For each participant on the matching dungeon map:
/// 1. Removes `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`).
/// 2. Computes `strangers_count` for heroic runs (`5 - party_size_at_join`).
/// 3. Resolves `first_quest_id` vs `other_quest_id` via `player.gameplay_state().quests.df_quest_ids_like_cpp()`.
/// 4. Marks the first-of-the-day DF quest completed (`set_df_quest_like_cpp` + `last_daily_quest_time_secs`),
///    credits copper directly onto the canonical `Player`, and builds `SMSG_LFG_PLAYER_REWARD`.
#[allow(clippy::too_many_arguments)]
pub fn reward_lfg_dungeon_done_on_map_like_cpp(
    map: &mut Map,
    lfg_store: &LfgDungeonStoreLikeCpp,
    quest_store: &QuestStore,
    money_store: Option<&QuestMoneyRewardStore>,
    xp_store: Option<&QuestXpStore>,
    random_dungeon_id: u32,
    actual_dungeon_id: u32,
    participants: &[(ObjectGuid, u8)],
    max_player_level: u8,
    now_unix_secs: i64,
) -> LfgRewardCompletionSummaryLikeCpp {
    reward_lfg_dungeon_done_with_selected_on_map_like_cpp(
        map,
        lfg_store,
        quest_store,
        money_store,
        xp_store,
        random_dungeon_id,
        actual_dungeon_id,
        participants,
        None,
        max_player_level,
        now_unix_secs,
    )
}

/// Per-player `GetSelectedDungeons` variant (`LFGMgr.cpp:1499-1513`): rewards only participants
/// whose own selected dungeon is `LFG_TYPE_RANDOM` or `seasonal`, while clearing cooldown on all.
#[allow(clippy::too_many_arguments)]
pub fn reward_lfg_dungeon_done_with_selected_on_map_like_cpp(
    map: &mut Map,
    lfg_store: &LfgDungeonStoreLikeCpp,
    quest_store: &QuestStore,
    money_store: Option<&QuestMoneyRewardStore>,
    xp_store: Option<&QuestXpStore>,
    random_dungeon_id: u32,
    actual_dungeon_id: u32,
    participants: &[(ObjectGuid, u8)],
    participant_selected: Option<&HashMap<ObjectGuid, u32>>,
    max_player_level: u8,
    now_unix_secs: i64,
) -> LfgRewardCompletionSummaryLikeCpp {
    let mut summary = LfgRewardCompletionSummaryLikeCpp {
        random_dungeon_id,
        actual_dungeon_id,
        payouts: Vec::new(),
        heroic_stranger_credits: Vec::new(),
        cleared_cooldown_aura_slots: Vec::new(),
    };
    let Some(actual_dungeon) = lfg_store.get(actual_dungeon_id) else {
        return summary;
    };
    if actual_dungeon.map != map.map_id() {
        return summary;
    }
    let actual_slot = actual_dungeon.entry_like_cpp();

    for &(player_guid, party_size_at_join) in participants {
        let Some(player) = map.get_typed_player_mut(player_guid) else {
            continue;
        };

        let auras = &mut player.unit_mut().subsystems_mut().auras;
        let removed_applied = !auras
            .remove_auras_due_to_spell_like_cpp(
                LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP,
                ObjectGuid::EMPTY,
                0,
            )
            .is_empty();
        let mut cleared_slots: Vec<u8> = auras
            .runtime_applications_like_cpp()
            .iter()
            .filter_map(|(&slot, app)| {
                (app.spell_id == LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP as i32).then_some(slot)
            })
            .collect();
        cleared_slots.sort_unstable();
        for &slot in &cleared_slots {
            let _ = auras.remove_runtime_application_like_cpp(slot);
        }
        let cooldown_aura_removed = removed_applied || !cleared_slots.is_empty();
        if !cleared_slots.is_empty() {
            summary
                .cleared_cooldown_aura_slots
                .push((player_guid, cleared_slots));
        }
        let sel_id = participant_selected
            .and_then(|m| m.get(&player_guid).copied())
            .unwrap_or(random_dungeon_id);
        let Some(random_dungeon) = lfg_store.get(sel_id) else {
            continue;
        };
        if random_dungeon.type_id != LFG_TYPE_RANDOM_LIKE_CPP && !random_dungeon.seasonal {
            continue;
        }
        let queued_slot = random_dungeon.entry_like_cpp();
        let is_heroic = random_dungeon.difficulty == DIFFICULTY_HEROIC_DUNGEON_LIKE_CPP;
        let strangers_count = if is_heroic {
            if party_size_at_join == 0 {
                4
            } else {
                5u8.saturating_sub(party_size_at_join.min(5))
            }
        } else {
            0
        };
        if strangers_count > 0 {
            summary
                .heroic_stranger_credits
                .push((player_guid, strangers_count));
        }

        let player_level = u8::try_from(player.unit().data().level.max(1)).unwrap_or(1);
        let Some(reward) = lfg_store.random_dungeon_reward_like_cpp(queued_slot, player_level)
        else {
            continue;
        };
        let Some(first_quest) = quest_store.get(reward.first_quest_id) else {
            continue;
        };

        let can_claim_first = !player
            .gameplay_state()
            .quests
            .df_quest_ids_like_cpp()
            .contains(&first_quest.id);

        let (already_done_today, quest) = if can_claim_first {
            let qs = &mut player.gameplay_state_mut().quests;
            qs.set_df_quest_like_cpp(first_quest.id, true);
            qs.set_last_daily_quest_time_secs_like_cpp(now_unix_secs);
            (false, first_quest)
        } else {
            if reward.other_quest_id == 0 {
                continue;
            }
            let Some(other_quest) = quest_store.get(reward.other_quest_id) else {
                continue;
            };
            (true, other_quest)
        };

        let (reward_money, reward_xp) = compute_lfg_quest_money_like_cpp(
            quest,
            player_level,
            max_player_level,
            money_store,
            xp_store,
        );
        if reward_money > 0 {
            let _ = player.modify_money(i64::from(reward_money));
        }
        let xp_applied = grant_lfg_reward_xp_like_cpp(player, reward_xp, max_player_level);

        let mut reward_items = Vec::new();
        let mut granted_items = Vec::new();
        let mut reward_currencies = Vec::new();
        let mut granted_currencies = Vec::new();
        let mut packet_entries = Vec::new();

        for (idx, &item_id) in quest.reward_items.iter().enumerate() {
            if item_id == 0 {
                continue;
            }
            let qty = quest.reward_amounts.get(idx).copied().unwrap_or(0);
            if qty == 0 {
                continue;
            }
            if let Some(granted) = grant_lfg_reward_item_like_cpp(player, player_guid, item_id, qty)
            {
                granted_items.push(granted);
            }
            reward_items.push((item_id, qty));
            packet_entries.push(LfgPlayerRewardEntry::item(item_id as i32, qty, 0));
        }

        for (idx, &currency_id) in quest.reward_currencies.iter().enumerate() {
            if currency_id == 0 {
                continue;
            }
            let qty = quest.reward_currency_amounts.get(idx).copied().unwrap_or(0);
            if qty == 0 {
                continue;
            }
            let granted = grant_lfg_reward_currency_like_cpp(player, currency_id, qty);
            granted_currencies.push(granted);
            reward_currencies.push((currency_id, qty));
            packet_entries.push(LfgPlayerRewardEntry::currency(currency_id as i32, qty, 0));
        }

        let packet = LfgPlayerReward {
            queued_slot,
            actual_slot,
            reward_money: reward_money as i32,
            added_xp: reward_xp as i32,
            rewards: packet_entries,
        };

        summary.payouts.push(LfgDungeonRewardPayoutLikeCpp {
            player_guid,
            queued_slot,
            actual_slot,
            already_done_today,
            quest_id: quest.id,
            reward_money,
            reward_xp,
            xp_applied,
            reward_items,
            granted_items,
            reward_currencies,
            granted_currencies,
            strangers_count,
            cooldown_aura_removed,
            packet,
        });
    }

    summary
}

/// Compute the next UTC daily reset timestamp strictly greater than `now_unix_secs`
/// aligned to `reset_hour_utc` (0..=23), matching C++ `GetNextDailyResetTime`
/// (`World.cpp:3516-3519`, `now < next`).
#[must_use]
pub const fn next_daily_reset_timestamp_like_cpp(now_unix_secs: i64, reset_hour_utc: u8) -> i64 {
    let hour = if reset_hour_utc >= 24 {
        DAILY_QUEST_RESET_DEFAULT_HOUR_LIKE_CPP
    } else {
        reset_hour_utc
    };
    let day_start = now_unix_secs.div_euclid(SECONDS_PER_DAY_LIKE_CPP) * SECONDS_PER_DAY_LIKE_CPP;
    let today_reset = day_start + (hour as i64) * 3600;
    if today_reset > now_unix_secs {
        today_reset
    } else {
        today_reset + SECONDS_PER_DAY_LIKE_CPP
    }
}

/// Execute C++ `Player::DailyReset` (`Player.cpp:24083-24096`) on a canonical `Player`:
/// clears daily completed quests and `m_DFQuests` (restoring First Random Dungeon of the
/// Day reward eligibility) and builds `SMSG_DAILY_QUESTS_RESET`.
pub fn reset_player_daily_lfg_and_quests_like_cpp(
    player: &mut Player,
) -> DailyQuestResetOutcomeLikeCpp {
    let qs = &mut player.gameplay_state_mut().quests;
    let cleared_daily_quests = qs.daily_quest_ids_like_cpp().len();
    let cleared_df_quests = qs.df_quest_ids_like_cpp().len();
    qs.replace_daily_quest_ids_like_cpp(BTreeSet::new());
    qs.replace_df_quest_ids_like_cpp(BTreeSet::new());
    qs.set_last_daily_quest_time_secs_like_cpp(0);

    DailyQuestResetOutcomeLikeCpp {
        cleared_daily_quests,
        cleared_df_quests,
        packet: DailyQuestsReset {
            count: cleared_daily_quests as i32,
        },
    }
}

/// Check `World::CheckScheduledResetTimes` (`World.cpp:3621-3630`) for daily reset on
/// `map`: if `now_unix_secs >= *next_daily_reset_unix`, resets all online `player_guids`
/// and advances `*next_daily_reset_unix` to the next scheduled reset strictly after `now_unix_secs`.
pub fn apply_daily_reset_on_map_if_due_like_cpp(
    map: &mut Map,
    player_guids: &[ObjectGuid],
    next_daily_reset_unix: &mut i64,
    now_unix_secs: i64,
    reset_hour_utc: u8,
) -> Vec<(ObjectGuid, DailyQuestResetOutcomeLikeCpp)> {
    if now_unix_secs < *next_daily_reset_unix {
        return Vec::new();
    }
    let mut outcomes = Vec::new();
    for &guid in player_guids {
        if let Some(player) = map.get_typed_player_mut(guid) {
            outcomes.push((guid, reset_player_daily_lfg_and_quests_like_cpp(player)));
        }
    }
    *next_daily_reset_unix = next_daily_reset_timestamp_like_cpp(now_unix_secs, reset_hour_utc);
    outcomes
}

/// Convert days since Unix epoch (1970-01-01) into proleptic Gregorian `(year, month, day)`.
const fn civil_from_days_utc(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m as u32, d as u32)
}

/// Convert proleptic Gregorian `(year, month, day)` into days since Unix epoch (1970-01-01).
const fn days_from_civil_utc(year: i64, month: u32, day: u32) -> i64 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + (day as u64) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

/// Compute the next UTC weekly reset timestamp strictly greater than `now_unix_secs`
/// aligned to `reset_hour_utc` (0..=23) and `target_wday` (0 = Sun .. 6 = Sat, default 3 = Wed),
/// matching C++ `GetNextWeeklyResetTime` (`World.cpp:3546-3556`).
#[must_use]
pub const fn next_weekly_reset_timestamp_like_cpp(
    now_unix_secs: i64,
    reset_hour_utc: u8,
    target_wday: u8,
) -> i64 {
    let target = if target_wday > 6 {
        WEEKLY_QUEST_RESET_DEFAULT_WDAY_LIKE_CPP
    } else {
        target_wday
    };
    let next_daily = next_daily_reset_timestamp_like_cpp(now_unix_secs, reset_hour_utc);
    let days = next_daily.div_euclid(SECONDS_PER_DAY_LIKE_CPP);
    // 1970-01-01 was Thursday (wday = 4).
    let wday = (days + 4).rem_euclid(7);
    let delta_days = (target as i64 - wday).rem_euclid(7);
    next_daily + delta_days * SECONDS_PER_DAY_LIKE_CPP
}

/// Compute the next UTC monthly reset timestamp (1st of month at `reset_hour_utc`)
/// strictly greater than `now_unix_secs`, matching C++ `GetNextMonthlyResetTime`
/// (`World.cpp:3585-3595`), with exact leap-year and Dec->Jan rollover handling.
#[must_use]
pub const fn next_monthly_reset_timestamp_like_cpp(now_unix_secs: i64, reset_hour_utc: u8) -> i64 {
    let next_daily = next_daily_reset_timestamp_like_cpp(now_unix_secs, reset_hour_utc);
    let days = next_daily.div_euclid(SECONDS_PER_DAY_LIKE_CPP);
    let sec_of_day = next_daily.rem_euclid(SECONDS_PER_DAY_LIKE_CPP);
    let (year, month, day) = civil_from_days_utc(days);
    if day == 1 {
        return next_daily;
    }
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    days_from_civil_utc(next_year, next_month, 1) * SECONDS_PER_DAY_LIKE_CPP + sec_of_day
}

/// Execute C++ `Player::ResetWeeklyQuestStatus` (`Player.cpp`): clears weekly completed quests.
pub fn reset_player_weekly_quests_like_cpp(player: &mut Player) -> usize {
    let qs = &mut player.gameplay_state_mut().quests;
    let cleared = qs.weekly_quest_ids_like_cpp().len();
    qs.replace_weekly_quest_ids_like_cpp(BTreeSet::new());
    cleared
}

/// Execute C++ `Player::ResetMonthlyQuestStatus` (`Player.cpp`): clears monthly completed quests.
pub fn reset_player_monthly_quests_like_cpp(player: &mut Player) -> usize {
    let qs = &mut player.gameplay_state_mut().quests;
    let cleared = qs.monthly_quest_ids_like_cpp().len();
    qs.replace_monthly_quest_ids_like_cpp(BTreeSet::new());
    cleared
}

/// Combined daily/weekly/monthly scheduled reset timestamps (`World::CheckScheduledResetTimes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodicQuestResetScheduleLikeCpp {
    pub daily_reset_hour_utc: u8,
    pub weekly_reset_wday: u8,
    pub next_daily_reset_unix: i64,
    pub next_weekly_reset_unix: i64,
    pub next_monthly_reset_unix: i64,
}

impl PeriodicQuestResetScheduleLikeCpp {
    #[must_use]
    pub const fn init_for_now_like_cpp(
        now_unix_secs: i64,
        daily_reset_hour_utc: u8,
        weekly_reset_wday: u8,
    ) -> Self {
        Self {
            daily_reset_hour_utc,
            weekly_reset_wday,
            next_daily_reset_unix: next_daily_reset_timestamp_like_cpp(
                now_unix_secs,
                daily_reset_hour_utc,
            ),
            next_weekly_reset_unix: next_weekly_reset_timestamp_like_cpp(
                now_unix_secs,
                daily_reset_hour_utc,
                weekly_reset_wday,
            ),
            next_monthly_reset_unix: next_monthly_reset_timestamp_like_cpp(
                now_unix_secs,
                daily_reset_hour_utc,
            ),
        }
    }
}

/// Summary of a `World::CheckScheduledResetTimes` tick on a `Map`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeriodicQuestResetTickOutcomeLikeCpp {
    pub daily_reset_triggered: bool,
    pub weekly_reset_triggered: bool,
    pub monthly_reset_triggered: bool,
    pub daily_outcomes: Vec<(ObjectGuid, DailyQuestResetOutcomeLikeCpp)>,
    pub weekly_cleared_by_player: Vec<(ObjectGuid, usize)>,
    pub monthly_cleared_by_player: Vec<(ObjectGuid, usize)>,
}

/// Execute C++ `World::CheckScheduledResetTimes` (`World.cpp:3621-3630`) across daily,
/// weekly, and monthly quest/LFG reset schedules for all online players on `map`.
pub fn apply_periodic_resets_on_map_if_due_like_cpp(
    map: &mut Map,
    player_guids: &[ObjectGuid],
    schedule: &mut PeriodicQuestResetScheduleLikeCpp,
    now_unix_secs: i64,
) -> PeriodicQuestResetTickOutcomeLikeCpp {
    let mut outcome = PeriodicQuestResetTickOutcomeLikeCpp::default();
    if now_unix_secs >= schedule.next_daily_reset_unix {
        outcome.daily_reset_triggered = true;
        outcome.daily_outcomes = apply_daily_reset_on_map_if_due_like_cpp(
            map,
            player_guids,
            &mut schedule.next_daily_reset_unix,
            now_unix_secs,
            schedule.daily_reset_hour_utc,
        );
    }
    if now_unix_secs >= schedule.next_weekly_reset_unix {
        outcome.weekly_reset_triggered = true;
        for &guid in player_guids {
            if let Some(player) = map.get_typed_player_mut(guid) {
                outcome
                    .weekly_cleared_by_player
                    .push((guid, reset_player_weekly_quests_like_cpp(player)));
            }
        }
        schedule.next_weekly_reset_unix = next_weekly_reset_timestamp_like_cpp(
            now_unix_secs,
            schedule.daily_reset_hour_utc,
            schedule.weekly_reset_wday,
        );
    }
    if now_unix_secs >= schedule.next_monthly_reset_unix {
        outcome.monthly_reset_triggered = true;
        for &guid in player_guids {
            if let Some(player) = map.get_typed_player_mut(guid) {
                outcome
                    .monthly_cleared_by_player
                    .push((guid, reset_player_monthly_quests_like_cpp(player)));
            }
        }
        schedule.next_monthly_reset_unix =
            next_monthly_reset_timestamp_like_cpp(now_unix_secs, schedule.daily_reset_hour_utc);
    }
    outcome
}

/// Persist triggered periodic quest-table clears to `character_queststatus_{daily,weekly,monthly}`
/// outside any map/player lock (`World::DailyReset` / `ResetWeeklyQuests` / `ResetMonthlyQuests`).
pub async fn persist_due_periodic_quest_resets_like_cpp(
    port: &dyn PeriodicQuestResetPersistencePortLikeCpp,
    outcome: &PeriodicQuestResetTickOutcomeLikeCpp,
) -> Vec<(&'static str, PeriodicQuestResetPersistenceOutcomeLikeCpp)> {
    let mut results = Vec::new();
    if outcome.daily_reset_triggered {
        results.push(("daily", port.reset_daily_quests_db_like_cpp().await));
    }
    if outcome.weekly_reset_triggered {
        results.push(("weekly", port.reset_weekly_quests_db_like_cpp().await));
    }
    if outcome.monthly_reset_triggered {
        results.push(("monthly", port.reset_monthly_quests_db_like_cpp().await));
    }
    results
}

#[cfg(test)]
#[path = "../unit_tests/lfg_rewards_tests.rs"]
mod tests;
