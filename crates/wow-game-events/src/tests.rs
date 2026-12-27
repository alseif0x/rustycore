use std::collections::BTreeMap;

use crate::{
    GameEventConditionLikeCpp, GameEventConditionProgressOutcomeLikeCpp, GameEventDataLikeCpp,
    GameEventDataStoreLikeCpp, GameEventMgrLikeCpp, GameEventNpcFlagRecordLikeCpp,
    GameEventNpcFlagsLikeCpp, GameEventNpcVendorRecordLikeCpp, GameEventNpcVendorsLikeCpp,
    GameEventQuestCompleteOutcomeLikeCpp, GameEventQuestConditionRecordLikeCpp,
    GameEventQuestRelationRecordLikeCpp, GameEventQuestRelationsLikeCpp,
    GameEventStartOutcomeLikeCpp, GameEventStateLikeCpp, GameEventStopOutcomeLikeCpp,
};

#[test]
fn periodic_event_activates_and_deactivates_via_update_tick() {
    let mut mgr = GameEventMgrLikeCpp::default();
    let event = GameEventDataLikeCpp {
        event_id: 1,
        start: 100,
        end: 1_000,
        occurence: 10, // 600s period
        length: 2,     // 120s active window
        state_raw: GameEventStateLikeCpp::Normal as u8,
        ..GameEventDataLikeCpp::default()
    };
    mgr.set_game_events_like_cpp(
        GameEventDataStoreLikeCpp::from_game_event_max_entry_like_cpp(Some(1))
            .with_event_like_cpp(event),
    );

    // At t=150 (within [100, 220)): event activates.
    let tick_active = mgr.update_game_events_like_cpp(150, true, |_| false);
    assert_eq!(tick_active.queued_activation_event_ids, vec![1]);
    assert!(
        mgr.game_event_active_set_like_cpp()
            .is_active_event_like_cpp(1)
    );

    // At t=250 (outside [100, 220)): event deactivates.
    let tick_inactive = mgr.update_game_events_like_cpp(250, false, |_| false);
    assert_eq!(tick_inactive.queued_deactivation_event_ids, vec![1]);
    assert!(
        !mgr.game_event_active_set_like_cpp()
            .is_active_event_like_cpp(1)
    );
}

#[test]
fn world_event_quest_condition_progress_completes_event_synchronously() {
    let mut mgr = GameEventMgrLikeCpp::default();
    let mut conditions = BTreeMap::new();
    conditions.insert(
        7,
        GameEventConditionLikeCpp {
            req_num: 2.0,
            done: 0.0,
            max_world_state: 0,
            done_world_state: 0,
        },
    );
    let event = GameEventDataLikeCpp {
        event_id: 2,
        start: 0,
        end: u64::MAX,
        length: 5,
        state_raw: GameEventStateLikeCpp::WorldConditions as u8,
        conditions,
        ..GameEventDataLikeCpp::default()
    };
    mgr.set_game_events_like_cpp(
        GameEventDataStoreLikeCpp::from_game_event_max_entry_like_cpp(Some(2))
            .with_event_like_cpp(event),
    );
    let mut quest_conditions = BTreeMap::new();
    quest_conditions.insert(
        9001,
        GameEventQuestConditionRecordLikeCpp {
            quest_id: 9001,
            event_id: 2,
            condition_id: 7,
            num: 1.0,
        },
    );
    mgr.set_game_event_quest_conditions_like_cpp(quest_conditions);

    assert!(matches!(
        mgr.start_game_event_like_cpp(2, false, 1_000, false),
        GameEventStartOutcomeLikeCpp::Started(_)
    ));

    let first = mgr.represented_handle_game_event_quest_complete_like_cpp(9001, 1_010);
    match first {
        GameEventQuestCompleteOutcomeLikeCpp::Progress(
            GameEventConditionProgressOutcomeLikeCpp::Progressed(summary),
        ) => {
            assert_eq!(summary.done_after, 1.0);
            assert!(!summary.completed_event);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }

    let second = mgr.represented_handle_game_event_quest_complete_like_cpp(9001, 1_020);
    match second {
        GameEventQuestCompleteOutcomeLikeCpp::Progress(
            GameEventConditionProgressOutcomeLikeCpp::Progressed(summary),
        ) => {
            assert_eq!(summary.done_after, 2.0);
            assert!(summary.completed_event);
            assert!(summary.save_world_event_state_requested);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }

    assert!(matches!(
        mgr.stop_game_event_like_cpp(2, true, 1_030),
        GameEventStopOutcomeLikeCpp::Stopped(_)
    ));
}

#[test]
fn quest_relations_vendor_cache_and_npc_flags_activate_and_clean_up() {
    let mut mgr = GameEventMgrLikeCpp::default();

    let mut quests = GameEventQuestRelationsLikeCpp::from_game_event_max_entry_like_cpp(Some(2));
    assert!(quests.push_creature_record_like_cpp(
        1,
        GameEventQuestRelationRecordLikeCpp {
            giver_id: 100,
            quest_id: 500,
        }
    ));
    assert_eq!(quests.creature_events_touched_like_cpp(), 1);
    mgr.set_game_event_quest_relations_like_cpp(quests);

    let mut vendors = GameEventNpcVendorsLikeCpp::from_game_event_max_entry_like_cpp(Some(2));
    assert!(vendors.push_record_like_cpp(
        1,
        GameEventNpcVendorRecordLikeCpp {
            spawn_id: 10,
            guid: 10,
            entry: 200,
            item: 300,
            maxcount: 0,
            incrtime: 0,
            extended_cost: 0,
            vendor_type: 1,
            item_type: 1,
            bonus_list_ids: Vec::new(),
            player_condition_id: 0,
            ignore_filtering: false,
            event_npc_flag_low32: 0,
        }
    ));
    mgr.set_game_event_npc_vendors_like_cpp(vendors);

    let mut flags = GameEventNpcFlagsLikeCpp::from_game_event_max_entry_like_cpp(Some(2));
    assert!(flags.push_record_like_cpp(
        1,
        GameEventNpcFlagRecordLikeCpp {
            spawn_id: 10,
            npcflag: 0x80,
        }
    ));
    assert_eq!(flags.events_touched_like_cpp(), 1);
    mgr.set_game_event_npc_flags_like_cpp(flags);

    let q_on = mgr.update_game_event_quest_relation_cache_like_cpp(1, true);
    assert_eq!(q_on.creature_inserted, 1);
    assert_eq!(
        mgr.game_event_active_creature_quest_relations_like_cpp(100)
            .len(),
        1
    );
    let q_off = mgr.update_game_event_quest_relation_cache_like_cpp(1, false);
    assert_eq!(q_off.creature_removed, 1);
    assert!(
        mgr.game_event_active_creature_quest_relations_like_cpp(100)
            .is_empty()
    );

    let v_on = mgr.update_game_event_npc_vendor_cache_like_cpp(1, true);
    assert_eq!(v_on.items_added, 1);
    assert_eq!(
        mgr.game_event_active_npc_vendor_items_like_cpp(200).len(),
        1
    );
    let v_off = mgr.update_game_event_npc_vendor_cache_like_cpp(1, false);
    assert_eq!(v_off.items_removed, 1);
    assert!(
        mgr.game_event_active_npc_vendor_items_like_cpp(200)
            .is_empty()
    );

    assert_eq!(mgr.game_event_npc_flag_mask_like_cpp(10, &[1]), 0x80);
    assert_eq!(mgr.game_event_npc_flag_mask_like_cpp(10, &[]), 0);
}

#[test]
fn update_game_events_with_catalog_conditions_evaluates_real_thresholds_like_cpp() {
    let mut mgr = GameEventMgrLikeCpp::default();
    let mut unmet_conditions = BTreeMap::new();
    unmet_conditions.insert(
        1,
        GameEventConditionLikeCpp {
            req_num: 10.0,
            done: 4.0,
            max_world_state: 0,
            done_world_state: 0,
        },
    );
    let mut met_conditions = BTreeMap::new();
    met_conditions.insert(
        2,
        GameEventConditionLikeCpp {
            req_num: 5.0,
            done: 5.0,
            max_world_state: 0,
            done_world_state: 0,
        },
    );

    let unmet_event = GameEventDataLikeCpp {
        event_id: 1,
        start: 0,
        end: u64::MAX,
        length: 30,
        state_raw: GameEventStateLikeCpp::WorldConditions as u8,
        conditions: unmet_conditions,
        ..GameEventDataLikeCpp::default()
    };
    let met_event = GameEventDataLikeCpp {
        event_id: 2,
        start: 0,
        end: u64::MAX,
        length: 10,
        state_raw: GameEventStateLikeCpp::WorldConditions as u8,
        conditions: met_conditions,
        ..GameEventDataLikeCpp::default()
    };
    mgr.set_game_events_like_cpp(
        GameEventDataStoreLikeCpp::from_game_event_max_entry_like_cpp(Some(2))
            .with_event_like_cpp(unmet_event)
            .with_event_like_cpp(met_event),
    );

    assert!(!mgr.are_world_event_conditions_met_like_cpp(1));
    assert!(mgr.are_world_event_conditions_met_like_cpp(2));
    assert!(!mgr.are_world_event_conditions_met_like_cpp(99));

    let outcome = mgr.update_game_events_with_catalog_conditions_like_cpp(1_000, true);
    // Unmet event stays in WorldConditions; met event advances to WorldNextPhase with next_start = 1000 + 10*60.
    assert_eq!(
        mgr.game_event_like_cpp(1).unwrap().state_raw,
        GameEventStateLikeCpp::WorldConditions as u8
    );
    let advanced = mgr.game_event_like_cpp(2).unwrap();
    assert_eq!(
        advanced.state_raw,
        GameEventStateLikeCpp::WorldNextPhase as u8
    );
    assert_eq!(advanced.next_start, 1_600);
    assert_eq!(outcome.world_conditions_save_requested.len(), 1);
    assert_eq!(outcome.world_conditions_save_requested[0].event_id, 2);
}
