use super::*;

fn icc_lock_data(states: [u8; 13], entrance_world_safe_loc_id: u32) -> InstanceLockData {
    InstanceLockData {
        data: format!(
            "{{\"Header\":\"ICCv1\",\"BossStates\":[{}]}}",
            states
                .into_iter()
                .map(|state| state.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ),
        completed_encounters_mask: 0,
        entrance_world_safe_loc_id,
    }
}

#[test]
fn icc_instance_script_new_and_empty_attached_lock_create_all_encounters() {
    let new_script = IccInstanceScriptLikeCpp::initialize_for_binding_like_cpp(4, None);
    assert_eq!(
        new_script.boss_state_like_cpp(0),
        EncounterState::NotStarted
    );
    assert_eq!(
        new_script.boss_state_like_cpp(12),
        EncounterState::NotStarted
    );
    assert_eq!(new_script.entrance_location_like_cpp(), 0);

    let empty_lock = InstanceLockData {
        data: String::new(),
        completed_encounters_mask: 0,
        entrance_world_safe_loc_id: 817,
    };
    let attached_script =
        IccInstanceScriptLikeCpp::initialize_for_binding_like_cpp(4, Some(&empty_lock));

    assert_eq!(
        attached_script.boss_state_like_cpp(0),
        EncounterState::NotStarted
    );
    assert_eq!(
        attached_script.boss_state_like_cpp(12),
        EncounterState::NotStarted
    );
    assert_eq!(attached_script.entrance_location_like_cpp(), 817);
}

#[test]
fn icc_instance_script_saved_states_normalize_and_repair_required_bosses() {
    let mut saved_states = [0; 13];
    saved_states[0] = 3;
    saved_states[1] = 1;
    saved_states[2] = 2;
    saved_states[3] = 4;
    saved_states[4] = 5;
    saved_states[11] = 3;
    let lock_data = icc_lock_data(saved_states, 919);

    let script = IccInstanceScriptLikeCpp::initialize_for_binding_like_cpp(4, Some(&lock_data));

    assert_eq!(script.boss_state_like_cpp(0), EncounterState::Done);
    for boss_id in 1..=3 {
        assert_eq!(
            script.boss_state_like_cpp(boss_id),
            EncounterState::NotStarted,
            "transient encounter {boss_id} is normalized on load"
        );
    }
    assert_eq!(script.boss_state_like_cpp(4), EncounterState::ToBeDecided);
    assert_eq!(
        script.boss_state_like_cpp(11),
        EncounterState::NotStarted,
        "Lich King DONE is cleared when ICC prerequisites are missing"
    );
    assert_eq!(script.entrance_location_like_cpp(), 919);
    assert_eq!(script.coldflame_jets_state_like_cpp(), None);
    assert_eq!(script.upper_spire_teleporter_active_state_like_cpp(), None);
}

#[test]
fn icc_instance_script_preserves_valid_completion_chain_and_post_load_fields() {
    let lock_data = icc_lock_data([3; 13], 77);

    let script = IccInstanceScriptLikeCpp::initialize_for_binding_like_cpp(6, Some(&lock_data));

    assert!(script.check_required_bosses_like_cpp(11));
    assert_eq!(script.boss_state_like_cpp(11), EncounterState::Done);
    assert_eq!(script.boss_state_like_cpp(12), EncounterState::Done);
    assert_eq!(script.coldflame_jets_state_like_cpp(), Some(3));
    assert_eq!(
        script.upper_spire_teleporter_active_state_like_cpp(),
        Some(3)
    );
    assert_eq!(script.entrance_location_like_cpp(), 77);
    assert_eq!(
        script.get_save_data_like_cpp(),
        "{\"Header\":\"ICCv1\",\"BossStates\":[3,3,3,3,3,3,3,3,3,3,3,3,3]}"
    );
}

#[test]
fn icc_instance_script_required_bosses_follow_cpp_gates() {
    let script = IccInstanceScriptLikeCpp::initialize_for_binding_like_cpp(3, None);

    assert!(script.check_required_bosses_like_cpp(0));
    assert!(!script.check_required_bosses_like_cpp(1));
    assert!(!script.check_required_bosses_like_cpp(2));
    assert!(script.check_required_bosses_like_cpp(12));
}

#[test]
fn load_from_rows_skips_missing_shared_instance_data_like_cpp() {
    let realm_id = 0;
    let entries = raid_entries();
    let mut mgr = InstanceLockMgr::default();

    let issues = mgr.load_from_rows_like_cpp(
        realm_id,
        [],
        [CharacterInstanceLockRow {
            player_guid_counter: 55,
            map_id: entries.map_id,
            lock_id: entries.lock_id,
            instance_id: 9001,
            difficulty_id: entries.difficulty_id,
            data: "player".to_string(),
            completed_encounters_mask: 0,
            entrance_world_safe_loc_id: 0,
            expiry_time: 500,
            extended: false,
        }],
        |_, _| Some(entries),
    );

    assert_eq!(
        issues,
        vec![InstanceLockLoadIssue::MissingSharedInstanceData {
            player_guid_counter: 55,
            instance_id: 9001
        }]
    );
    assert!(
        mgr.get_instance_locks_for_player(ObjectGuid::create_player(realm_id, 55))
            .is_empty()
    );
    assert_eq!(mgr.registered_instance_ids_like_cpp_order(), vec![9001]);
}

#[test]
fn cleanup_unreferenced_shared_instance_data_matches_cpp_delete_path() {
    let realm_id = 0;
    let mut mgr = InstanceLockMgr::default();

    let issues = mgr.load_from_rows_like_cpp(
        realm_id,
        [SharedInstanceLockRow {
            instance_id: 9001,
            data: "orphan".to_string(),
            completed_encounters_mask: 0,
            entrance_world_safe_loc_id: 0,
        }],
        [],
        |_, _| None,
    );

    assert!(issues.is_empty());
    assert_eq!(mgr.statistics().instance_count, 1);

    let mutation = mgr
        .cleanup_unreferenced_shared_instance_lock_data_like_cpp(9001)
        .unwrap();

    assert_eq!(
        mutation,
        InstanceLockPersistenceMutationLikeCpp::DeleteSharedInstance { instance_id: 9001 }
    );
    assert_eq!(mgr.statistics().instance_count, 0);
}

#[test]
fn cleanup_keeps_referenced_shared_instance_data_like_cpp() {
    let realm_id = 0;
    let entries = raid_entries();
    let mut mgr = InstanceLockMgr::default();

    mgr.load_from_rows_like_cpp(
        realm_id,
        [SharedInstanceLockRow {
            instance_id: 9001,
            data: "shared".to_string(),
            completed_encounters_mask: 0,
            entrance_world_safe_loc_id: 0,
        }],
        [CharacterInstanceLockRow {
            player_guid_counter: 55,
            map_id: entries.map_id,
            lock_id: entries.lock_id,
            instance_id: 9001,
            difficulty_id: entries.difficulty_id,
            data: "player".to_string(),
            completed_encounters_mask: 0,
            entrance_world_safe_loc_id: 0,
            expiry_time: 500,
            extended: false,
        }],
        |_, _| Some(entries),
    );

    assert!(
        mgr.cleanup_unreferenced_shared_instance_lock_data_like_cpp(9001)
            .is_none()
    );
    assert_eq!(mgr.statistics().instance_count, 1);
}

#[test]
fn update_shared_instance_lock_plan_appends_delete_insert_like_cpp() {
    let entries = raid_entries();
    let mut mgr = InstanceLockMgr::default();
    let mut plan = InstanceLockPersistencePlanLikeCpp::default();

    mgr.create_instance_lock_for_new_instance_at(
        player(1),
        &entries,
        9001,
        ResetSchedule::default(),
        100,
    );

    let shared = mgr
        .update_shared_instance_lock_with_persistence(&mut plan, update_event(9001, Some(2)))
        .unwrap();

    assert_eq!(plan.len(), 2);
    assert!(matches!(
        plan.mutations.as_slice(),
        [
            InstanceLockPersistenceMutationLikeCpp::DeleteSharedInstance { .. },
            InstanceLockPersistenceMutationLikeCpp::InsertSharedInstance { .. }
        ]
    ));
    assert_eq!(shared.instance_id, 9001);
    assert_eq!(shared.data.completed_encounters_mask, 0b100);
}

#[test]
fn can_join_instance_lock_blocks_different_non_encounter_instance_like_cpp() {
    let entries = raid_entries();
    let mut mgr = InstanceLockMgr::default();

    mgr.update_instance_lock_for_player_at(
        player(1),
        &entries,
        update_event(100, None),
        ResetSchedule::default(),
        100,
    );
    let target_lock = InstanceLock::new(entries.map_id, entries.difficulty_id, 10_000, 200);

    assert_eq!(
        mgr.can_join_instance_lock_at(player(1), &entries, &target_lock, 100),
        TransferAbortReason::LockedToDifferentInstance
    );
}

#[test]
fn can_join_instance_lock_checks_flex_completed_masks_like_cpp() {
    let entries = flex_entries();
    let mut mgr = InstanceLockMgr::default();

    mgr.update_instance_lock_for_player_at(
        player(1),
        &entries,
        InstanceLockUpdateEvent {
            instance_completed_encounters_mask: 0,
            completed_encounter_bit: Some(2),
            ..update_event(100, None)
        },
        ResetSchedule::default(),
        100,
    );
    let target_lock = InstanceLock {
        data: InstanceLockData {
            completed_encounters_mask: 0,
            ..InstanceLockData::default()
        },
        ..InstanceLock::new(entries.map_id, entries.difficulty_id, 10_000, 100)
    };

    assert_eq!(
        mgr.can_join_instance_lock_at(player(1), &entries, &target_lock, 100),
        TransferAbortReason::AlreadyCompletedEncounter
    );
}

#[test]
fn update_instance_lock_extension_plan_appends_update_like_cpp() {
    let entries = raid_entries();
    let mut mgr = InstanceLockMgr::default();
    let mut plan = InstanceLockPersistencePlanLikeCpp::default();
    let schedule = ResetSchedule::default();
    let now = 10 * 86_400;

    mgr.update_instance_lock_for_player_at(
        player(1),
        &entries,
        update_event(100, None),
        schedule,
        now,
    );

    let (old_expiry, new_expiry) = mgr
        .update_instance_lock_extension_for_player_with_persistence_at(
            &mut plan,
            player(1),
            &entries,
            true,
            schedule,
            now,
        )
        .unwrap();

    assert_eq!(plan.len(), 1);
    assert!(new_expiry > old_expiry);
}

#[test]
fn reset_instance_locks_skips_in_use_and_expires_reset_locks_like_cpp() {
    let entries = raid_entries();
    let mut mgr = InstanceLockMgr::default();
    let schedule = ResetSchedule::default();
    let now = 10 * 86_400;

    mgr.update_instance_lock_for_player_at(
        player(1),
        &entries,
        update_event(100, None),
        schedule,
        now,
    );
    mgr.update_instance_lock_for_player_at(
        player(2),
        &entries,
        update_event(200, None),
        schedule,
        now,
    );
    mgr.instance_locks_by_player
        .get_mut(&player(2))
        .unwrap()
        .get_mut(&entries.key())
        .unwrap()
        .is_in_use = true;
    let entries_by_key = HashMap::from([(entries.key(), entries)]);

    let reset_one = mgr.reset_instance_locks_for_player_at(
        player(1),
        None,
        None,
        &entries_by_key,
        schedule,
        now,
    );
    assert_eq!(reset_one.reset.len(), 1);
    assert!(reset_one.failed_to_reset.is_empty());
    assert!(
        mgr.find_active_instance_lock_at(player(1), &entries, now)
            .is_none()
    );

    let reset_two = mgr.reset_instance_locks_for_player_at(
        player(2),
        None,
        None,
        &entries_by_key,
        schedule,
        now,
    );
    assert!(reset_two.reset.is_empty());
    assert_eq!(reset_two.failed_to_reset.len(), 1);
}

#[test]
fn reset_instance_locks_plan_appends_force_expire_like_cpp() {
    let entries = raid_entries();
    let mut mgr = InstanceLockMgr::default();
    let mut plan = InstanceLockPersistencePlanLikeCpp::default();
    let schedule = ResetSchedule::default();
    let now = 10 * 86_400;

    mgr.update_instance_lock_for_player_at(
        player(1),
        &entries,
        update_event(100, None),
        schedule,
        now,
    );
    let entries_by_key = HashMap::from([(entries.key(), entries)]);

    let result = mgr.reset_instance_locks_for_player_with_persistence_at(
        &mut plan,
        player(1),
        None,
        None,
        &entries_by_key,
        schedule,
        now,
    );

    assert_eq!(result.reset.len(), 1);
    assert_eq!(plan.len(), 1);
    assert!(
        mgr.find_active_instance_lock_at(player(1), &entries, now)
            .is_none()
    );
}

#[test]
fn player_lock_map_difficulties_are_unique_and_sorted() {
    let entries = raid_entries();
    let mut mgr = InstanceLockMgr::default();
    let schedule = ResetSchedule::default();
    let now = 10 * 86_400;

    mgr.update_instance_lock_for_player_at(
        player(1),
        &entries,
        update_event(100, None),
        schedule,
        now,
    );

    assert_eq!(mgr.player_lock_map_difficulties(player(1)), vec![(631, 4)]);
    assert!(mgr.player_lock_map_difficulties(player(2)).is_empty());
}

#[test]
fn instance_script_create_sets_all_bosses_not_started_like_cpp() {
    let mut script = InstanceScriptBase::new(4, 3);

    script.create_like_cpp();

    assert_eq!(script.boss_state(0), EncounterState::NotStarted);
    assert_eq!(script.boss_state(1), EncounterState::NotStarted);
    assert_eq!(script.boss_state(2), EncounterState::NotStarted);
}

#[test]
fn instance_script_save_data_matches_cpp_json_shape() {
    let mut script = InstanceScriptBase::new(4, 2);
    script.set_header("TEST");
    script.set_boss_state_like_cpp(0, EncounterState::Done);
    script.set_boss_state_like_cpp(1, EncounterState::InProgress);
    script.register_persistent_value_like_cpp("Kills", PersistentInstanceScriptValue::I64(7));
    script.register_persistent_value_like_cpp("Ratio", PersistentInstanceScriptValue::F64(2.5));

    assert_eq!(
        script.get_save_data_like_cpp(),
        "{\"Header\":\"TEST\",\"BossStates\":[3,1],\"AdditionalData\":{\"Kills\":7,\"Ratio\":2.5}}"
    );
}

#[test]
fn instance_script_load_normalizes_transient_boss_states_like_cpp() {
    let mut script = InstanceScriptBase::new(4, 5);
    script.set_header("TEST");
    script.create_like_cpp();

    script
        .load_save_data_like_cpp(
            "{\"Header\":\"TEST\",\"BossStates\":[1,2,3,4,5],\"AdditionalData\":{}}",
        )
        .unwrap();

    assert_eq!(script.boss_state(0), EncounterState::NotStarted);
    assert_eq!(script.boss_state(1), EncounterState::NotStarted);
    assert_eq!(script.boss_state(2), EncounterState::Done);
    assert_eq!(script.boss_state(3), EncounterState::NotStarted);
    assert_eq!(script.boss_state(4), EncounterState::NotStarted);
}
