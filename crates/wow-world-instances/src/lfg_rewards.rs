// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.40 Dungeon Finder (`LFGMgr`) end-of-dungeon reward payouts
//! (`LFGMgr::RewardDungeonDoneFor`, `WorldSession::SendLfgPlayerReward`) and
//! daily LFG / daily quest reset scheduler (`World::DailyReset`,
//! `Player::DailyReset`, L27 / #48).

use std::collections::BTreeSet;

use wow_core::ObjectGuid;
use wow_data::LfgDungeonStoreLikeCpp;
use wow_data::progression_rewards::QuestMoneyRewardStore;
use wow_data::quest::{QuestStore, QuestTemplate};
use wow_data::quest_xp::QuestXpStore;
use wow_entities::Player;
use wow_map::Map;
use wow_packet::packets::lfg::{DailyQuestsReset, LfgPlayerReward, LfgPlayerRewardEntry};

/// C++ `LFG_SPELL_DUNGEON_COOLDOWN` (`LFGMgr.h:59`), cleared upon dungeon completion.
pub const LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP: u32 = 71_328;
/// C++ `LFG_SPELL_DUNGEON_DESERTER` (`LFGMgr.h:60`).
pub const LFG_SPELL_DUNGEON_DESERTER_LIKE_CPP: u32 = 71_041;
/// C++ WotLK 3.4.3 heroic dungeon difficulty ID (`DIFFICULTY_HEROIC`).
pub const DIFFICULTY_HEROIC_DUNGEON_LIKE_CPP: u8 = 2;
/// C++ default daily quest / LFG reset hour (`CONFIG_DAILY_QUEST_RESET_TIME_HOUR = 3`).
pub const DAILY_QUEST_RESET_DEFAULT_HOUR_LIKE_CPP: u8 = 3;
/// Seconds in one calendar day (`DAY` in `Common.h`).
pub const SECONDS_PER_DAY_LIKE_CPP: i64 = 86_400;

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
    pub reward_items: Vec<(u32, u32)>,
    pub reward_currencies: Vec<(u32, u32)>,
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
        .and_then(|row| row.difficulty.get(quest.reward_money_difficulty as usize).copied())
        .map(|base| ((base as f32) * quest.reward_money_multiplier).round().max(0.0) as u32)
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
    let mut summary = LfgRewardCompletionSummaryLikeCpp {
        random_dungeon_id,
        actual_dungeon_id,
        payouts: Vec::new(),
    };

    let Some(actual_dungeon) = lfg_store.get(actual_dungeon_id) else {
        return summary;
    };
    if actual_dungeon.map != map.map_id() {
        return summary;
    }
    let Some(random_dungeon) = lfg_store.get(random_dungeon_id) else {
        return summary;
    };
    let queued_slot = random_dungeon.entry_like_cpp();
    let actual_slot = actual_dungeon.entry_like_cpp();
    let is_heroic = random_dungeon.difficulty == DIFFICULTY_HEROIC_DUNGEON_LIKE_CPP
        || actual_dungeon.difficulty == DIFFICULTY_HEROIC_DUNGEON_LIKE_CPP;

    for &(player_guid, party_size_at_join) in participants {
        let Some(player) = map.get_typed_player_mut(player_guid) else {
            continue;
        };

        let cooldown_aura_removed = !player
            .unit_mut()
            .subsystems_mut()
            .auras
            .remove_auras_due_to_spell_like_cpp(
                LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP,
                ObjectGuid::EMPTY,
                0,
            )
            .is_empty();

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

        let mut reward_items = Vec::new();
        let mut reward_currencies = Vec::new();
        let mut packet_entries = Vec::new();

        for (idx, &item_id) in quest.reward_items.iter().enumerate() {
            if item_id == 0 {
                continue;
            }
            let qty = quest.reward_amounts.get(idx).copied().unwrap_or(0);
            if qty == 0 {
                continue;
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
            reward_currencies.push((currency_id, qty));
            packet_entries.push(LfgPlayerRewardEntry::currency(currency_id as i32, qty, 0));
        }

        let strangers_count = if is_heroic {
            if party_size_at_join == 0 {
                4
            } else {
                5u8.saturating_sub(party_size_at_join.min(5))
            }
        } else {
            0
        };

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
            reward_items,
            reward_currencies,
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

#[cfg(test)]
mod tests {
    use wow_data::quest::{
        QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
        QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
        QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP,
    };
    use wow_data::progression_rewards::QuestMoneyRewardEntry;
    use wow_data::{
        LFG_TYPE_HEROIC_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonRewardLikeCpp,
        LfgDungeonRewardRowLikeCpp, LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry,
        MapDifficultyStore,
    };
    use wow_entities::MapObjectRecord;
    use wow_packet::ServerPacket;

    use super::*;

    fn test_df_quest(
        id: u32,
        money_diff: u32,
        bonus_money: u32,
        currency_id: u32,
        currency_qty: u32,
    ) -> QuestTemplate {
        let mut reward_currencies = [0; QUEST_REWARD_CURRENCY_COUNT];
        let mut reward_currency_amounts = [0; QUEST_REWARD_CURRENCY_COUNT];
        reward_currencies[0] = currency_id;
        reward_currency_amounts[0] = currency_qty;
        QuestTemplate {
            id,
            quest_type: 2,
            quest_level: 80,
            quest_max_scaling_level: 80,
            quest_package_id: 0,
            min_level: 80,
            quest_sort_id: 0,
            quest_info_id: 0,
            suggested_group_num: 5,
            reward_next_quest: 0,
            reward_xp_difficulty: 0,
            reward_xp_multiplier: 1.0,
            reward_money_difficulty: money_diff,
            reward_money_multiplier: 1.0,
            reward_bonus_money: bonus_money,
            reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
            reward_spell: 0,
            reward_honor: 0,
            reward_title_id: 0,
            reward_skill_line_id: 0,
            reward_skill_points: 0,
            reward_mail_template_id: 0,
            reward_mail_delay_secs: 0,
            reward_mail_sender_entry: 0,
            reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
            reward_faction_flags: 0,
            source_item_id: 0,
            source_item_count: 0,
            source_spell_id: 0,
            limit_time_secs: 0,
            expansion: 2,
            flags: 0,
            flags_ex: 0,
            flags_ex2: 0,
            special_flags: QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP,
            event_id_for_quest: 0,
            reward_items: [0; QUEST_REWARD_ITEM_COUNT],
            reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
            reward_currencies,
            reward_currency_amounts,
            item_drop: [0; QUEST_ITEM_DROP_COUNT],
            item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
            log_title: format!("DF Quest {id}"),
            log_description: String::new(),
            quest_description: String::new(),
            area_description: String::new(),
            quest_completion_log: String::new(),
            objectives: Vec::new(),
            allowable_races: 0,
            allowable_classes: 0,
            max_level: 80,
            prev_quest_id: 0,
            next_quest_id: 0,
            exclusive_group: 0,
            breadcrumb_for_quest_id: 0,
            dependent_previous_quests: Vec::new(),
            dependent_breadcrumb_quests: Vec::new(),
            required_min_rep_faction: 0,
            required_min_rep_value: 0,
            required_max_rep_faction: 0,
            required_max_rep_value: 0,
            required_skill_id: 0,
            required_skill_points: 0,
            reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
            reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
        }
    }

    fn lfg_entry(id: u32, type_id: u8, map_id: i16, difficulty_id: u8) -> LfgDungeonsEntry {
        LfgDungeonsEntry {
            id,
            name: format!("Dungeon {id}"),
            description: String::new(),
            min_level: 80,
            max_level: 80,
            type_id,
            subtype: 0,
            faction: 0,
            icon_texture_file_id: 0,
            rewards_bg_texture_file_id: 0,
            popup_bg_texture_file_id: 0,
            expansion_level: 2,
            map_id,
            difficulty_id,
            min_gear: 0.0,
            group_id: 0,
            order_index: 0,
            required_player_condition_id: 0,
            target_level: 80,
            target_level_min: 80,
            target_level_max: 80,
            random_id: 0,
            scenario_id: 0,
            final_encounter_id: 0,
            count_tank: 1,
            count_healer: 1,
            count_damage: 3,
            min_count_tank: 1,
            min_count_healer: 1,
            min_count_damage: 3,
            bonus_reputation_amount: 0,
            mentor_item_level: 0,
            mentor_char_level: 0,
            flags: [0; 2],
        }
    }

    #[test]
    fn random_heroic_first_and_repeat_rewards_and_daily_reset_match_cpp() {
        let mut map = Map::new(574, 1, Default::default(), 300_000);
        let guid = ObjectGuid::create_player(1, 801);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().world_mut().set_map(574, 1).unwrap();
        player.unit_mut().set_level(80);
        player.set_money(10_000);
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();

        // First Heroic of the day: 2 Emblem of Frost (341) + 13g23s + 13g23s bonus;
        // Subsequent Heroics: 2 Emblem of Triumph (301) + 13g23s.
        let q_first = test_df_quest(24_788, 1, 132_300, 341, 2);
        let q_other = test_df_quest(24_789, 1, 0, 301, 2);
        let quest_store = QuestStore::from_template_rows_like_cpp(vec![q_first, q_other]);

        let db2 = LfgDungeonsStore::from_entries([
            lfg_entry(242, LFG_TYPE_HEROIC_LIKE_CPP, 574, 2), // Utgarde Keep Heroic
            lfg_entry(262, LFG_TYPE_RANDOM_LIKE_CPP, -1, 2),  // Random Lich King Heroic
        ]);
        let diffs = MapDifficultyStore::from_entries([MapDifficultyEntry {
            id: 1,
            message: String::new(),
            map_id: 574,
            difficulty_id: 2,
            lock_id: 0,
            reset_interval: 1,
            max_players: 5,
            flags: 0,
        }]);
        let lfg_store = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &diffs,
            [],
            [LfgDungeonRewardRowLikeCpp {
                dungeon_id: 262,
                reward: LfgDungeonRewardLikeCpp {
                    max_level: 80,
                    first_quest_id: 24_788,
                    other_quest_id: 24_789,
                },
            }],
            &quest_store,
        )
        .store;

        let mut money_diff = [0u32; 10];
        money_diff[1] = 132_300;
        let money_store = QuestMoneyRewardStore::from_entries([QuestMoneyRewardEntry {
            id: 80,
            difficulty: money_diff,
        }]);

        // Run #1: First Heroic of the Day (joined solo -> 4 strangers).
        let run1 = reward_lfg_dungeon_done_on_map_like_cpp(
            &mut map,
            &lfg_store,
            &quest_store,
            Some(&money_store),
            None,
            262,
            242,
            &[(guid, 1)],
            80,
            1_700_000_000,
        );
        assert_eq!(run1.payouts.len(), 1);
        let p1 = &run1.payouts[0];
        assert!(!p1.already_done_today);
        assert_eq!(p1.quest_id, 24_788);
        assert_eq!(p1.reward_money, 264_600);
        assert_eq!(p1.reward_currencies, vec![(341, 2)]);
        assert_eq!(p1.strangers_count, 4);
        assert!(!p1.packet.to_bytes().is_empty());
        assert_eq!(map.get_typed_player(guid).unwrap().money(), 10_000 + 264_600);

        // Run #2 same day: falls back to other_quest_id (Emblem of Triumph, no bonus gold).
        let run2 = reward_lfg_dungeon_done_on_map_like_cpp(
            &mut map,
            &lfg_store,
            &quest_store,
            Some(&money_store),
            None,
            262,
            242,
            &[(guid, 3)],
            80,
            1_700_003_600,
        );
        assert_eq!(run2.payouts.len(), 1);
        let p2 = &run2.payouts[0];
        assert!(p2.already_done_today);
        assert_eq!(p2.quest_id, 24_789);
        assert_eq!(p2.reward_money, 132_300);
        assert_eq!(p2.reward_currencies, vec![(301, 2)]);
        assert_eq!(p2.strangers_count, 2);

        // Daily reset triggers once clock crosses next_daily_reset_unix -> restores first-of-day!
        let mut next_reset = next_daily_reset_timestamp_like_cpp(1_700_003_600, 3);
        assert!(next_reset > 1_700_003_600);
        let before_reset = next_reset - 1;
        assert!(
            apply_daily_reset_on_map_if_due_like_cpp(
                &mut map,
                &[guid],
                &mut next_reset,
                before_reset,
                3,
            )
            .is_empty()
        );
        let due_now = next_reset;
        let reset_outcomes = apply_daily_reset_on_map_if_due_like_cpp(
            &mut map,
            &[guid],
            &mut next_reset,
            due_now,
            3,
        );
        assert_eq!(reset_outcomes.len(), 1);
        assert_eq!(reset_outcomes[0].1.cleared_df_quests, 1);
        assert_eq!(next_reset, due_now + SECONDS_PER_DAY_LIKE_CPP);

        // Run #3 after daily reset: first-of-day reward is eligible again!
        let run3 = reward_lfg_dungeon_done_on_map_like_cpp(
            &mut map,
            &lfg_store,
            &quest_store,
            Some(&money_store),
            None,
            262,
            242,
            &[(guid, 1)],
            80,
            due_now + 60,
        );
        assert!(!run3.payouts[0].already_done_today);
        assert_eq!(run3.payouts[0].quest_id, 24_788);
    }
}
