// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[test]
fn instance_script_boss_transitions_door_conjunctions_and_persistence_match_cpp() {
    // Naxxramas-like script with 3 bosses and 2 doors.
    let mut script = InstanceScriptStateLikeCpp::new_like_cpp(533, 42, [b'N', b'X'], 3);
    script.bind_dungeon_encounter_like_cpp(0, 1107);
    script.bind_dungeon_encounter_like_cpp(1, 1110);
    // Entry door 181126 closes while boss 0 is InProgress.
    script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
        go_entry: 181126,
        boss_id: 0,
        behavior: EncounterDoorBehaviorLikeCpp::OpenWhenNotInProgress,
    });
    // Inner gate 181127 requires BOTH boss 0 AND boss 1 to be Done.
    script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
        go_entry: 181127,
        boss_id: 0,
        behavior: EncounterDoorBehaviorLikeCpp::OpenWhenDone,
    });
    script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
        go_entry: 181127,
        boss_id: 1,
        behavior: EncounterDoorBehaviorLikeCpp::OpenWhenDone,
    });

    assert_eq!(script.is_door_open_like_cpp(181126), Some(true));
    assert_eq!(script.is_door_open_like_cpp(181127), Some(false));

    // Engage boss 0 -> entry door closes, combat res initialized.
    let engage = script.set_boss_state_like_cpp(0, EncounterStateLikeCpp::InProgress);
    assert!(engage.transitioned);
    assert!(script.is_encounter_in_progress_like_cpp());
    assert_eq!(script.combat_res_charges, 1);
    assert_eq!(script.is_door_open_like_cpp(181126), Some(false));

    // Defeat boss 0 -> entry door reopens, inner gate still closed (boss 1 not done).
    let kill0 = script.set_boss_state_like_cpp(0, EncounterStateLikeCpp::Done);
    assert!(kill0.transitioned);
    assert_eq!(kill0.dungeon_encounter_completed, Some(1107));
    assert_eq!(script.is_door_open_like_cpp(181126), Some(true));
    assert_eq!(script.is_door_open_like_cpp(181127), Some(false));
    assert_eq!(script.completed_encounters_mask_like_cpp(), 0b001);

    // C++ blocks reverting a Done boss back to Fail or NotStarted.
    let blocked = script.set_boss_state_like_cpp(0, EncounterStateLikeCpp::Fail);
    assert!(!blocked.transitioned);
    assert_eq!(script.boss_state_like_cpp(0), EncounterStateLikeCpp::Done);

    // Defeat boss 1 -> inner gate opens!
    let kill1 = script.set_boss_state_like_cpp(1, EncounterStateLikeCpp::Done);
    assert!(kill1.transitioned);
    assert_eq!(script.is_door_open_like_cpp(181127), Some(true));
    assert_eq!(script.completed_encounters_mask_like_cpp(), 0b011);

    // Save/load roundtrip resets InProgress to NotStarted and preserves Done + custom data.
    script.set_boss_state_like_cpp(2, EncounterStateLikeCpp::InProgress);
    script.set_data_like_cpp(10, 77);
    let saved = script.serialize_save_data_like_cpp();
    assert_eq!(saved, "N X D D N 10=77");

    let mut restored = InstanceScriptStateLikeCpp::new_like_cpp(533, 42, [b'N', b'X'], 3);
    assert!(restored.load_save_data_like_cpp(&saved));
    assert_eq!(restored.boss_state_like_cpp(0), EncounterStateLikeCpp::Done);
    assert_eq!(restored.boss_state_like_cpp(1), EncounterStateLikeCpp::Done);
    assert_eq!(
        restored.boss_state_like_cpp(2),
        EncounterStateLikeCpp::NotStarted
    );
    assert_eq!(restored.get_data_like_cpp(10), 77);
    assert!(!restored.load_save_data_like_cpp("B A D D N"));
}

#[test]
fn smart_inst_data_dispatch_updates_custom_data_and_boss_doors() {
    let mut script = InstanceScriptStateLikeCpp::new_like_cpp(574, 9001, [b'U', b'K'], 2);
    script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
        go_entry: 186944,
        boss_id: 0,
        behavior: EncounterDoorBehaviorLikeCpp::OpenWhenDone,
    });
    instance_script_register_like_cpp(script);

    assert_eq!(
        instance_script_apply_smart_inst_data_like_cpp(574, 9001, 5, 1, false),
        Some(Vec::new())
    );
    assert_eq!(
        instance_script_apply_smart_inst_data_like_cpp(574, 9001, 0, 3, true),
        Some(vec![(186944, true)])
    );
    assert_eq!(
        instance_script_completed_encounters_mask_like_cpp(574, 9001),
        0b01
    );
    assert_eq!(
        instance_script_apply_smart_inst_data_like_cpp(574, 9001, 0, 99, true),
        None
    );

    instance_script_clear_like_cpp(574, 9001);
}

#[test]
fn encounter_completion_awards_criteria_tree_achievements_to_map_players() {
    use wow_entities::{MapObjectRecord, Player};
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp,
    };

    let mut catalog = CriteriaTreeCatalogLikeCpp::new();
    catalog.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 5001,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1106, // The Lich King
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 6001,
        parent_id: 0,
        criteria_id: Some(5001),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(4530), // The Frozen Throne (10 player)
    });

    let mut map = Map::new(631, 63199, Default::default(), 300_000);
    let p_guid = ObjectGuid::create_player(1, 801);
    let mut player = Player::new(None, false);
    player.unit_mut().world_mut().object_mut().create(p_guid);
    let _ = player.unit_mut().world_mut().set_map(631, 63199);
    map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
        .unwrap();

    let awarded = instance_script_award_encounter_achievements_on_map_like_cpp(
        &mut map,
        &[p_guid],
        &catalog,
        1106,
        9_999,
    );
    assert_eq!(awarded.len(), 1);
    assert_eq!(awarded[0].0, p_guid);
    assert_eq!(awarded[0].1.achievements_earned, vec![4530]);
}

#[test]
fn timed_criteria_trigger_tick_prune_and_smart_inst_data_doors() {
    use wow_world_core::session::CriteriaEntryLikeCpp;

    let mut catalog = CriteriaTreeCatalogLikeCpp::new();
    catalog.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 8101,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: 1118,
        start_event: CRITERIA_START_EVENT_SEND_EVENT_LIKE_CPP,
        start_asset: 20_001,
        start_timer_secs: 10,
        fail_event: CRITERIA_FAIL_EVENT_SEND_EVENT_LIKE_CPP,
        fail_asset: 20_002,
        reset_on_start: true,
    });
    let mut script = InstanceScriptStateLikeCpp::new_like_cpp(533, 9876, [b'N', b'X'], 2);
    script.add_door_rule_like_cpp(InstanceDoorRuleLikeCpp {
        go_entry: 181_126,
        boss_id: 0,
        behavior: EncounterDoorBehaviorLikeCpp::OpenWhenDone,
    });
    let door_guid = ObjectGuid::create_gameobject_like_cpp(1, 0, 181_126, 44);
    let _ = script.register_door_guid_like_cpp(181_126, door_guid);
    let p1 = ObjectGuid::create_player(1, 701);
    let p2 = ObjectGuid::create_player(1, 702);

    let start = script.trigger_game_event_like_cpp(20_001, None, &[p1, p2], Some(&catalog));
    assert_eq!(start.started_criteria_count, 2);
    assert_eq!(start.started_criteria, vec![(p1, 8101), (p2, 8101)]);

    let fail = script.trigger_game_event_like_cpp(20_002, Some(p1), &[], Some(&catalog));
    assert_eq!(fail.failed_criteria, vec![(p1, 8101)]);
    assert!(!script.player_timed_criteria.contains_key(&p1));

    assert!(script.tick_timed_criteria_like_cpp(4_000).is_empty());
    assert_eq!(script.tick_timed_criteria_like_cpp(6_000), vec![(p2, 8101)]);
    assert!(script.player_timed_criteria.is_empty());

    // Re-start for global registry tick + door-guid smart inst data helper.
    let _ = script.trigger_game_event_like_cpp(20_001, Some(p1), &[], Some(&catalog));
    script.bind_dungeon_encounter_like_cpp(1, 1118);
    let save_before = script.serialize_save_data_like_cpp();
    script.set_guid_data_like_cpp(7, p1);
    assert_eq!(script.get_guid_data_like_cpp(7), Some(p1));
    assert_eq!(script.serialize_save_data_like_cpp(), save_before);
    instance_script_register_like_cpp(script);
    assert_eq!(
        instance_script_apply_smart_inst_data_with_door_guids_like_cpp(533, 9876, 3, 99, false),
        Some((Vec::new(), [0; 4], false, false))
    );
    assert_eq!(
        instance_script_apply_smart_inst_data_with_door_guids_like_cpp(533, 9876, 0, 1, true),
        Some((vec![(door_guid, false)], [0; 4], false, true))
    );
    assert!(instance_script_initialize_combat_resurrections_like_cpp(
        533, 9876, 1, 540_000
    ));
    let cres = instance_script_combat_resurrections_like_cpp(533, 9876).unwrap();
    assert_eq!(
        (cres.charges(), cres.timer_ms(), cres.timer_started()),
        (1, 540_000, true)
    );
    assert_eq!(
        instance_script_apply_smart_inst_data_with_door_guids_like_cpp(533, 9876, 0, 3, true),
        Some((vec![(door_guid, true)], [0; 4], true, false))
    );
    let cres_after = instance_script_combat_resurrections_like_cpp(533, 9876).unwrap();
    assert_eq!(
        (
            cres_after.charges(),
            cres_after.timer_ms(),
            cres_after.timer_started()
        ),
        (0, 0, false)
    );
    assert_eq!(
        instance_script_apply_smart_inst_data_with_door_guids_like_cpp(533, 9876, 1, 3, true),
        Some((Vec::new(), [1118, 0, 0, 0], true, false))
    );
    // Duplicate Done returns zero encounter array (transitioned == false).
    assert_eq!(
        instance_script_apply_smart_inst_data_with_door_guids_like_cpp(533, 9876, 1, 3, true),
        Some((Vec::new(), [0; 4], false, false))
    );
    assert!(instance_script_set_guid_data_like_cpp(533, 9876, 9, p2));
    assert_eq!(
        instance_script_get_guid_data_like_cpp(533, 9876, 9),
        Some(p2)
    );
    assert_eq!(instance_script_get_guid_data_like_cpp(533, 9876, 10), None);
    let expired = instance_script_tick_all_timed_criteria_like_cpp(10_000);
    assert!(expired.contains(&(p1, 8101)));
    assert_eq!(
        instance_script_player_timed_criteria_remaining_ms_like_cpp(533, 9876, p1, 8101),
        None
    );
    instance_script_clear_like_cpp(533, 9876);
}
