// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unit tests split from `src/lfg_rewards.rs` to keep the runtime module under 1,000 lines.

use wow_data::progression_rewards::QuestMoneyRewardEntry;
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QUEST_SPECIAL_FLAGS_DF_QUEST_LIKE_CPP,
};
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
    let live_p = map.get_typed_player(guid).unwrap();
    assert_eq!(live_p.money(), 10_000 + 264_600);
    assert_eq!(
        live_p
            .gameplay_state()
            .currencies
            .get(&341)
            .unwrap()
            .quantity,
        2
    );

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
    assert_eq!(
        map.get_typed_player(guid)
            .unwrap()
            .gameplay_state()
            .currencies
            .get(&301)
            .unwrap()
            .quantity,
        2
    );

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
    let reset_outcomes =
        apply_daily_reset_on_map_if_due_like_cpp(&mut map, &[guid], &mut next_reset, due_now, 3);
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
    assert_eq!(
        map.get_typed_player(guid)
            .unwrap()
            .gameplay_state()
            .currencies
            .get(&341)
            .unwrap()
            .quantity,
        4
    );
}

#[test]
fn weekly_and_monthly_reset_calendar_rollovers_and_map_scheduler_match_cpp() {
    let feb28_0230 = days_from_civil_utc(2024, 2, 28) * SECONDS_PER_DAY_LIKE_CPP + 2 * 3600 + 1800;
    let feb28_0300 = days_from_civil_utc(2024, 2, 28) * SECONDS_PER_DAY_LIKE_CPP + 3 * 3600;
    let mar01_0300 = days_from_civil_utc(2024, 3, 1) * SECONDS_PER_DAY_LIKE_CPP + 3 * 3600;
    assert_eq!(
        next_weekly_reset_timestamp_like_cpp(feb28_0230, 3, 3),
        feb28_0300
    );
    assert_eq!(
        next_weekly_reset_timestamp_like_cpp(feb28_0300, 3, 3),
        feb28_0300 + SECONDS_PER_WEEK_LIKE_CPP
    );
    assert_eq!(
        next_monthly_reset_timestamp_like_cpp(feb28_0300, 3),
        mar01_0300
    );

    let dec31_0400 = days_from_civil_utc(2023, 12, 31) * SECONDS_PER_DAY_LIKE_CPP + 4 * 3600;
    let jan01_0300 = days_from_civil_utc(2024, 1, 1) * SECONDS_PER_DAY_LIKE_CPP + 3 * 3600;
    let feb01_0300 = days_from_civil_utc(2024, 2, 1) * SECONDS_PER_DAY_LIKE_CPP + 3 * 3600;
    assert_eq!(
        next_monthly_reset_timestamp_like_cpp(dec31_0400, 3),
        jan01_0300
    );
    assert_eq!(
        next_monthly_reset_timestamp_like_cpp(jan01_0300, 3),
        feb01_0300
    );

    let mut map = Map::new(571, 1, Default::default(), 300_000);
    let guid = ObjectGuid::create_player(1, 901);
    let mut player = Player::new(Some(1), false);
    player.unit_mut().world_mut().object_mut().create(guid);
    player.unit_mut().world_mut().set_map(571, 1).unwrap();
    {
        let qs = &mut player.gameplay_state_mut().quests;
        qs.replace_daily_quest_ids_like_cpp(BTreeSet::from([10_001, 10_002]));
        qs.replace_weekly_quest_ids_like_cpp(BTreeSet::from([24_579]));
        qs.replace_monthly_quest_ids_like_cpp(BTreeSet::from([30_001]));
    }
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
        .unwrap();

    let mut sched = PeriodicQuestResetScheduleLikeCpp::init_for_now_like_cpp(feb28_0230, 3, 3);
    let none_due = apply_periodic_resets_on_map_if_due_like_cpp(
        &mut map,
        &[guid],
        &mut sched,
        feb28_0230 + 60,
    );
    assert!(
        !none_due.daily_reset_triggered
            && !none_due.weekly_reset_triggered
            && !none_due.monthly_reset_triggered
    );

    let all_due =
        apply_periodic_resets_on_map_if_due_like_cpp(&mut map, &[guid], &mut sched, mar01_0300);
    assert!(all_due.daily_reset_triggered);
    assert!(all_due.weekly_reset_triggered);
    assert!(all_due.monthly_reset_triggered);
    assert_eq!(all_due.daily_outcomes[0].1.cleared_daily_quests, 2);
    assert_eq!(all_due.weekly_cleared_by_player, vec![(guid, 1)]);
    assert_eq!(all_due.monthly_cleared_by_player, vec![(guid, 1)]);
    assert!(sched.next_daily_reset_unix > mar01_0300);
    assert!(sched.next_weekly_reset_unix > mar01_0300);
    assert!(sched.next_monthly_reset_unix > mar01_0300);
    let qs = &map.get_typed_player(guid).unwrap().gameplay_state().quests;
    assert!(qs.daily_quest_ids_like_cpp().is_empty());
    assert!(qs.weekly_quest_ids_like_cpp().is_empty());
    assert!(qs.monthly_quest_ids_like_cpp().is_empty());
}

#[tokio::test]
async fn persist_due_periodic_quest_resets_dispatches_only_triggered_tiers() {
    use std::sync::Mutex;
    use wow_persistence::PersistenceFutureLikeCpp;

    struct MockPort(Mutex<Vec<&'static str>>);
    impl PeriodicQuestResetPersistencePortLikeCpp for MockPort {
        fn reset_daily_quests_db_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
            Box::pin(async {
                self.0.lock().unwrap().push("daily");
                PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
            })
        }
        fn reset_weekly_quests_db_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
            Box::pin(async {
                self.0.lock().unwrap().push("weekly");
                PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
            })
        }
        fn reset_monthly_quests_db_like_cpp(
            &self,
        ) -> PersistenceFutureLikeCpp<'_, PeriodicQuestResetPersistenceOutcomeLikeCpp> {
            Box::pin(async {
                self.0.lock().unwrap().push("monthly");
                PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
            })
        }
    }

    let port = MockPort(Mutex::new(Vec::new()));
    let only_daily = PeriodicQuestResetTickOutcomeLikeCpp {
        daily_reset_triggered: true,
        ..Default::default()
    };
    let res = persist_due_periodic_quest_resets_like_cpp(&port, &only_daily).await;
    assert_eq!(res.len(), 1);
    assert_eq!(
        res[0],
        (
            "daily",
            PeriodicQuestResetPersistenceOutcomeLikeCpp::Committed
        )
    );
    assert_eq!(*port.0.lock().unwrap(), vec!["daily"]);

    let all_three = PeriodicQuestResetTickOutcomeLikeCpp {
        daily_reset_triggered: true,
        weekly_reset_triggered: true,
        monthly_reset_triggered: true,
        ..Default::default()
    };
    let res_all = persist_due_periodic_quest_resets_like_cpp(&port, &all_three).await;
    assert_eq!(res_all.len(), 3);
    assert_eq!(
        *port.0.lock().unwrap(),
        vec!["daily", "daily", "weekly", "monthly"]
    );
}
