// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[test]
fn criteria_tree_evaluates_all_operators_faction_gates_meta_cascade_and_timers() {
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    // Bosses 1107 (Anub) & 1110 (Faerlina) -> Arachnid Wing achievement 562 (CompleteAll)
    // Meta achievement 576 (Fall of Naxx) requires EarnAchievement(562) (Complete).
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 101,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1107,
        start_event: 5,
        start_asset: 1107,
        start_timer_secs: 60,
        fail_event: 2,
        fail_asset: 1107,
        reset_on_start: true,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 102,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1110,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 103,
        criteria_type: CriteriaTypeLikeCpp::EarnAchievement,
        asset: 562,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });

    // Root 1000 -> Achievement 562 (CompleteAll of 1001, 1002)
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 1000,
        parent_id: 0,
        criteria_id: None,
        operator: CriteriaTreeOperatorLikeCpp::CompleteAll,
        amount: 0,
        flags: 0,
        achievement_id: Some(562),
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 1001,
        parent_id: 1000,
        criteria_id: Some(101),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: None,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 1002,
        parent_id: 1000,
        criteria_id: Some(102),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: None,
    });
    // Meta root 2000 -> Achievement 576 (Complete of criteria 103, AllianceOnly)
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 2000,
        parent_id: 0,
        criteria_id: Some(103),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: criteria_tree_flags::ALLIANCE_ONLY,
        achievement_id: Some(576),
    });

    // Also test Sum & CompleteAtLeast on a 2-child tree (3000 -> Sum >= 5).
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 3000,
        parent_id: 0,
        criteria_id: None,
        operator: CriteriaTreeOperatorLikeCpp::Sum,
        amount: 5,
        flags: 0,
        achievement_id: None,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 3001,
        parent_id: 3000,
        criteria_id: Some(101),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: None,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 3002,
        parent_id: 3000,
        criteria_id: Some(102),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: None,
    });

    // Horde player completes Anub + Faerlina -> earns 562, but NOT AllianceOnly meta 576.
    let mut horde = Player::new(None, false);
    let o1 = cat.evaluate_event_on_player_like_cpp(
        &mut horde,
        CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        1107,
        1,
        CriteriaProgressModeLikeCpp::Accumulate,
        false,
        1000,
    );
    assert!(o1.achievements_earned.is_empty());
    let o2 = cat.evaluate_event_on_player_like_cpp(
        &mut horde,
        CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        1110,
        1,
        CriteriaProgressModeLikeCpp::Accumulate,
        false,
        1010,
    );
    assert_eq!(o2.achievements_earned, vec![562]);

    // Alliance player completes both -> earns 562 AND cascades meta-achievement 576!
    let mut ally = Player::new(None, false);
    cat.evaluate_event_on_player_like_cpp(
        &mut ally,
        CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        1107,
        3,
        CriteriaProgressModeLikeCpp::Accumulate,
        true,
        2000,
    );
    let oa = cat.evaluate_event_on_player_like_cpp(
        &mut ally,
        CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        1110,
        2,
        CriteriaProgressModeLikeCpp::Accumulate,
        true,
        2010,
    );
    assert_eq!(oa.achievements_earned, vec![562, 576]);
    // Sum operator: 3 + 2 = 5 >= 5.
    assert!(
        cat.is_tree_completed_like_cpp(3000, true, &|cid| match cid {
            101 => 3,
            102 => 2,
            _ => 0,
        })
    );

    // Timed criteria start / tick / expire.
    let mut timer = TimedCriteriaTrackerLikeCpp::default();
    assert!(timer.is_empty());
    assert_eq!(timer.start_event_like_cpp(&cat, 5, 1107, 0), vec![101]);
    assert!(!timer.is_empty());
    assert_eq!(timer.remaining_ms(101), Some(60_000));
    assert!(timer.tick_like_cpp(30_000).is_empty());
    assert_eq!(timer.tick_like_cpp(30_000), vec![101]);
    assert_eq!(timer.remaining_ms(101), None);
    assert!(timer.is_empty());

    // CriteriaHandler.cpp:895: untimed criteria (`start_timer_secs == 0`) are not started.
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 104,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1107,
        start_event: 5,
        start_asset: 1107,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: true,
    });
    assert_eq!(timer.start_event_like_cpp(&cat, 5, 1107, 0), vec![101]);
    assert_eq!(timer.remaining_ms(104), None);
}

#[test]
fn from_db2_stores_builds_catalog_with_faction_gates_meta_cascade_and_counter_skip() {
    use wow_data::progression_rewards::{AchievementEntry, CriteriaEntry, CriteriaTreeEntry};

    let mk_ach = |id, faction, flags, criteria_tree| AchievementEntry {
        id,
        description: String::new(),
        title: format!("Ach {id}"),
        reward: String::new(),
        instance_id: -1,
        faction,
        supercedes: 0,
        category: 92,
        minimum_criteria: 0,
        points: 10,
        flags,
        ui_order: 1,
        icon_file_id: 0,
        criteria_tree,
        shares_criteria: 0,
    };
    let mk_crit = |id, ctype: CriteriaTypeLikeCpp, asset, timer, flags| CriteriaEntry {
        id,
        criteria_type: ctype as i16,
        asset,
        modifier_tree_id: 0,
        start_event: if timer > 0 { 5 } else { 0 },
        start_asset: if timer > 0 { asset } else { 0 },
        start_timer: timer,
        fail_event: 0,
        fail_asset: 0,
        flags,
        eligibility_world_state_id: 0,
        eligibility_world_state_value: 0,
    };
    let mk_tree = |id, criteria_id| CriteriaTreeEntry {
        id,
        description: String::new(),
        parent: 0,
        amount: 1,
        operator: CriteriaTreeOperatorLikeCpp::Complete as i32,
        criteria_id,
        order_index: 0,
        flags: 0,
    };

    let achievements = AchievementStore::from_entries([
        mk_ach(600, 1, 0, 5000),                                  // Alliance-only
        mk_ach(601, -1, 0, 5100),                                 // Meta achievement
        mk_ach(602, -1, ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP, 5200), // Statistic counter
    ]);
    let criteria = CriteriaStore::from_entries([
        mk_crit(
            700,
            CriteriaTypeLikeCpp::KillCreature,
            36_597,
            120,
            CRITERIA_FLAG_RESET_ON_START_LIKE_CPP,
        ),
        mk_crit(701, CriteriaTypeLikeCpp::EarnAchievement, 600, 0, 0),
    ]);
    let trees = CriteriaTreeStore::from_entries([
        mk_tree(5000, 700),
        mk_tree(5100, 701),
        mk_tree(5200, 700),
    ]);

    let cat =
        CriteriaTreeCatalogLikeCpp::from_db2_stores_like_cpp(&achievements, &criteria, &trees);
    assert_eq!(cat.criteria_count(), 2);
    assert_eq!(cat.node_count(), 3);
    assert!(cat.criteria(700).unwrap().reset_on_start);
    assert_eq!(cat.node(5200).unwrap().achievement_id, None);

    let mut horde = Player::new(None, false);
    let horde_out = cat.evaluate_event_on_player_like_cpp(
        &mut horde,
        CriteriaTypeLikeCpp::KillCreature,
        36_597,
        1,
        CriteriaProgressModeLikeCpp::Accumulate,
        false,
        10_000,
    );
    assert!(horde_out.achievements_earned.is_empty());

    let mut ally = Player::new(None, false);
    let ally_out = cat.evaluate_event_on_player_like_cpp(
        &mut ally,
        CriteriaTypeLikeCpp::KillCreature,
        36_597,
        1,
        CriteriaProgressModeLikeCpp::Accumulate,
        true,
        10_000,
    );
    assert_eq!(ally_out.achievements_earned, vec![600, 601]);
}

#[test]
fn from_real_343_db2_stores_awards_wotlk_level_10_achievement_when_fixture_present() {
    let data_dir = "/home/server/woltk-server-core/Data";
    let locale = "esES";
    let dbc_dir = std::path::Path::new(data_dir).join("dbc").join(locale);
    if !dbc_dir.join("Achievement.db2").exists()
        || !dbc_dir.join("Criteria.db2").exists()
        || !dbc_dir.join("CriteriaTree.db2").exists()
    {
        return;
    }
    let ach = AchievementStore::load(data_dir, locale).expect("Achievement.db2");
    let crit = CriteriaStore::load(data_dir, locale).expect("Criteria.db2");
    let tree = CriteriaTreeStore::load(data_dir, locale).expect("CriteriaTree.db2");
    let cat = CriteriaTreeCatalogLikeCpp::from_db2_stores_like_cpp(&ach, &crit, &tree);
    assert!(cat.criteria_count() > 500);
    assert!(cat.node_count() > 1000);

    let mut player = Player::new(None, false);
    let out = cat.evaluate_event_on_player_like_cpp(
        &mut player,
        CriteriaTypeLikeCpp::ReachLevel,
        0,
        10,
        CriteriaProgressModeLikeCpp::Highest,
        true,
        1_700_000_000,
    );
    assert!(
        out.achievements_earned.contains(&6),
        "expected Level 10 (6) to be earned from real 3.4.3 DB2 stores, got {:?}",
        out.achievements_earned
    );
}
