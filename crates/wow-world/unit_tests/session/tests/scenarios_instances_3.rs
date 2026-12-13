//! Session scenarios exercising the represented instances responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_helpers::{
    load_instance_time_restriction_rows, with_owned_player,
};

#[test]
fn instance_time_restriction_load_rows_match_cpp_insert_semantics() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    session
        .instances
        .insert_represented_instance_reset_time_for_test_like_cpp(99, 9_999);

    load_instance_time_restriction_rows(&mut session, [(10, 1_000), (20, 2_000), (10, 3_000)]);

    assert_eq!(
        session
            .instances
            .represented_instance_reset_times_for_test_like_cpp()
            .len(),
        2
    );
    assert_eq!(
        session
            .instances
            .represented_instance_reset_times_for_test_like_cpp()
            .get(&10),
        Some(&1_000)
    );
    assert_eq!(
        session
            .instances
            .represented_instance_reset_times_for_test_like_cpp()
            .get(&20),
        Some(&2_000)
    );
    assert!(
        !session
            .instances
            .represented_instance_reset_times_for_test_like_cpp()
            .contains_key(&99)
    );
}

#[test]
fn canonical_instance_reset_times_are_owned_by_player_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 88);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "PlayerInstanceTimes".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    assert!(ensure_world_map(&mut session).is_some());

    add_instance_enter_time(&mut session, 9001, 1_000);

    assert_eq!(
        with_owned_player(&session, |player| {
            player.instance_reset_times_like_cpp().get(&9001).copied()
        }),
        Some(Some(4_600))
    );
    assert!(
        session
            .instances
            .represented_instance_reset_times_for_test_like_cpp()
            .is_empty()
    );
}

#[test]
fn canonical_player_dungeon_encounter_lock_query_uses_catalog_and_instance_lock_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 91);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "EncounterLockQuery".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    install_create_map_encounter_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    let entries = create_map_db2_entries(&session, 631, 3).unwrap();
    let now = u64::try_from(unix_now()).unwrap_or(0);
    let mut lock_mgr = wow_instances::InstanceLockMgr::default();
    lock_mgr
        .update_instance_lock_for_player_at(
            player_guid,
            &entries,
            wow_instances::InstanceLockUpdateEvent {
                instance_id: 9001,
                new_data: String::new(),
                instance_completed_encounters_mask: 0,
                completed_encounter_bit: Some(1),
                entrance_world_safe_loc_id: None,
            },
            wow_instances::ResetSchedule::default(),
            now,
        )
        .expect("active encounter lock");
    session.set_instance_lock_mgr(Arc::new(std::sync::RwLock::new(lock_mgr)));
    session.set_dungeon_encounter_store(Arc::new(wow_data::DungeonEncounterStore::from_entries([
        wow_data::DungeonEncounterEntry {
            id: 733,
            map_id: 631,
            difficulty_id: 3,
            order_index: 0,
            bit: 1,
            flags: 0,
            faction: -1,
        },
    ])));

    assert!(ensure_world_map(&mut session).is_some());
    assert_eq!(locked_to_encounter(&session, player_guid, 733), Some(true));
    assert_eq!(
        locked_to_encounter(&session, player_guid, u32::MAX),
        Some(false)
    );
    session.set_instance_lock_mgr(Arc::new(std::sync::RwLock::new(
        wow_instances::InstanceLockMgr::default(),
    )));
    assert_eq!(locked_to_encounter(&session, player_guid, 733), Some(false));
}

#[test]
fn canonical_instance_count_blocks_new_distinct_instance_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 89);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "InstanceCap".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    session.set_max_instances_per_hour_like_cpp(5);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    for instance_id in 100..105 {
        session
            .instances
            .insert_represented_instance_reset_time_for_test_like_cpp(instance_id, u64::MAX);
    }

    assert_eq!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Reject {
            side_effects: Vec::new()
        })
    );
    assert_eq!(
        send_rx.try_recv().expect("too many instances abort"),
        wow_packet::packets::misc::TransferAborted {
            map_id: 631,
            arg: 0,
            map_difficulty_x_condition_id: 0,
            transfer_abort: TRANSFER_ABORT_TOO_MANY_INSTANCES_LIKE_CPP,
        }
        .to_bytes()
    );
}
#[test]
fn canonical_instance_count_rejection_marks_new_map_existing_lock_in_use_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    session.core.set_realm_id(7);
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(7, 92);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "RejectedInstanceCap".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    session.set_max_instances_per_hour_like_cpp(5);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    install_active_instance_lock_mgr_like_cpp(&mut session, player_guid, 631, 3, 9001);
    for instance_id in 100..105 {
        session
            .instances
            .insert_represented_instance_reset_time_for_test_like_cpp(instance_id, u64::MAX);
    }

    assert_eq!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Reject {
            side_effects: Vec::new()
        })
    );

    let entries = create_map_db2_entries(&session, 631, 3).unwrap();
    let now = u64::try_from(unix_now()).unwrap_or(0);
    let locks = session
        .core
        .instance_lock_mgr
        .as_ref()
        .unwrap()
        .read()
        .unwrap();
    assert!(
        locks
            .find_active_instance_lock_at(player_guid, &entries, now)
            .unwrap()
            .is_in_use
    );
}
#[test]
fn canonical_instance_count_allows_dead_player_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 90);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "DeadInstanceCap".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    wow_world_entities::set_player_alive_like_cpp(&mut session, false);
    session.set_max_instances_per_hour_like_cpp(1);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    session
        .instances
        .insert_represented_instance_reset_time_for_test_like_cpp(100, u64::MAX);

    assert!(matches!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Create { .. })
    ));
    assert!(send_rx.try_recv().is_err());
}
#[test]
fn canonical_instance_count_honors_ignore_farm_limit_flag_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 91);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "IgnoreFarmLimit".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    session.set_max_instances_per_hour_like_cpp(1);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 631,
            instance_type: wow_data::map::MAP_RAID,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: wow_data::map::MAP_FLAG2_IGNORE_INSTANCE_FARM_LIMIT,
        },
    ])));
    session
        .instances
        .insert_represented_instance_reset_time_for_test_like_cpp(100, u64::MAX);

    assert!(matches!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Create { .. })
    ));
    assert!(send_rx.try_recv().is_err());
}
#[test]
fn canonical_instance_entry_records_enter_time_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 92);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "InstanceEnterTime".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);

    assert!(matches!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Create { key, .. }) if key.instance_id != 0
    ));
    assert_eq!(
        with_owned_player(&session, |player| {
            player.instance_reset_times_like_cpp().contains_key(&1)
        }),
        Some(true)
    );
    assert!(send_rx.try_recv().is_err());
}
#[test]
fn canonical_instance_ignore_raid_config_bypasses_raid_group_requirement_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 82);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "RaidIgnoreConfig".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session.set_instance_ignore_raid_like_cpp(true);
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    install_create_map_active_lock_stores_with_expansion_and_max_players_like_cpp(
        &mut session,
        631,
        3,
        77,
        2,
        2,
        25,
    );

    assert!(matches!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Create { .. })
    ));
    assert!(send_rx.try_recv().is_err());
}
#[test]
fn canonical_player_dungeon_create_map_creates_temporary_lock_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let owner = ObjectGuid::create_player(1, 64);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        owner,
        "DungeonCreate".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    session.set_instance_lock_mgr(Arc::new(std::sync::RwLock::new(
        wow_instances::InstanceLockMgr::default(),
    )));

    let decision = ensure_world_map(&mut session).unwrap();
    let lock_context =
        wow_world_instances::create_map_active_instance_lock_context_like_cpp(&session, 631, 3)
            .unwrap();

    assert_eq!(
        decision,
        wow_map::CreateMapDecision::Create {
            key: wow_map::MapKey::new(631, 1),
            difficulty_id: 3,
            kind: wow_map::ManagedMapKind::Dungeon {
                has_reset_schedule: true,
            },
            side_effects: vec![
                wow_map::CreateMapSideEffect::CreateInstanceLockForNewInstance {
                    owner_guid_counter: owner.counter() as u64,
                    instance_id: 1,
                },
                wow_map::CreateMapSideEffect::SetPlayerRecentInstance { instance_id: 1 },
            ],
        }
    );
    assert_eq!(lock_context.instance_id, 1);
    assert_eq!(rep_recent_instance_id(&session, 631), 1);

    let manager = canonical.lock().unwrap();
    let map = manager.find_map(631, 1).unwrap();
    assert_eq!(map.instance_lock_token(), Some(lock_context.token));
    assert_eq!(map.instance_lock_context(), Some(lock_context));
    assert_eq!(map.owning_group_guid_like_cpp(), None);
    assert!(
        map.map().get_typed_player(owner).is_some(),
        "player snapshot should be synchronized into the created dungeon map"
    );
    drop(manager);

    let entries = create_map_db2_entries(&session, 631, 3).unwrap();
    let now = u64::try_from(unix_now()).unwrap_or(0);
    let locks = session
        .core
        .instance_lock_mgr
        .as_ref()
        .unwrap()
        .read()
        .unwrap();
    assert!(
        locks
            .find_active_instance_lock_at(owner, &entries, now)
            .unwrap()
            .is_in_use
    );
}
#[test]
fn canonical_player_dungeon_create_map_missing_lock_manager_does_not_invent_lock_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let owner = ObjectGuid::create_player(1, 72);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        owner,
        "DungeonMissingLocks".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    session.core.instance_lock_mgr = None;

    let decision = ensure_world_map(&mut session).unwrap();

    assert!(matches!(
        decision,
        wow_map::CreateMapDecision::Create { key, .. }
            if key == wow_map::MapKey::new(631, 1)
    ));
    assert!(session.core.instance_lock_mgr.is_none());
    assert!(
        wow_world_instances::create_map_active_instance_lock_context_like_cpp(&session, 631, 3)
            .is_none()
    );
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(631, 1)
            .unwrap()
            .instance_lock_context(),
        None
    );
}
#[test]
fn canonical_player_dungeon_create_map_reuses_active_lock_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let owner = ObjectGuid::create_player(1, 65);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        owner,
        "DungeonReuse".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    let expected_token =
        install_active_instance_lock_mgr_like_cpp(&mut session, owner, 631, 3, 9001);
    let entries = create_map_db2_entries(&session, 631, 3).unwrap();
    let now = u64::try_from(unix_now()).unwrap_or(0);
    session
        .core
        .instance_lock_mgr
        .as_ref()
        .unwrap()
        .write()
        .unwrap()
        .update_instance_lock_for_player_at(
            owner,
            &entries,
            wow_instances::InstanceLockUpdateEvent {
                instance_id: 9001,
                new_data: String::new(),
                instance_completed_encounters_mask: 0,
                completed_encounter_bit: None,
                entrance_world_safe_loc_id: None,
            },
            wow_instances::ResetSchedule::default(),
            now,
        )
        .unwrap();

    let decision = ensure_world_map(&mut session).unwrap();

    assert_eq!(
        decision,
        wow_map::CreateMapDecision::Create {
            key: wow_map::MapKey::new(631, 9001),
            difficulty_id: 3,
            kind: wow_map::ManagedMapKind::Dungeon {
                has_reset_schedule: true,
            },
            side_effects: vec![wow_map::CreateMapSideEffect::SetPlayerRecentInstance {
                instance_id: 9001,
            }],
        }
    );

    let manager = canonical.lock().unwrap();
    let map = manager.find_map(631, 9001).unwrap();
    assert_eq!(
        map.instance_lock_context(),
        Some(wow_map::CreateMapInstanceLockContext {
            instance_id: 9001,
            difficulty_id: 3,
            token: expected_token,
            owner_guid_counter: owner.counter() as u64,
        })
    );
    assert_eq!(map.owning_group_guid_like_cpp(), None);
    drop(manager);

    let locks = session
        .core
        .instance_lock_mgr
        .as_ref()
        .unwrap()
        .read()
        .unwrap();
    assert!(
        locks
            .get_instance_locks_for_player(owner)
            .iter()
            .find(|lock| lock.instance_id == 9001)
            .unwrap()
            .is_in_use
    );
}
#[test]
fn canonical_player_group_create_and_adopt_link_owned_instance_once_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let leader = ObjectGuid::create_player(1, 70);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        leader,
        "DungeonGroup".to_string(),
        Position::new(3700.0, 1500.0, 120.0, 0.0),
        631,
        1,
        1,
        80,
        0,
    ));
    session
        .instances
        .set_fixture_raid_difficulty_for_test_like_cpp(3);
    install_create_map_active_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    session.set_instance_lock_mgr(Arc::new(std::sync::RwLock::new(
        wow_instances::InstanceLockMgr::default(),
    )));
    let group_registry = Arc::new(GroupRegistry::default());
    let group = GroupInfo::new(leader);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_group_registry(
        Arc::clone(&group_registry),
        Arc::new(PendingInvites::default()),
    );

    let created = ensure_world_map(&mut session).unwrap();
    let wow_map::CreateMapDecision::Create { key, .. } = created else {
        panic!("group must create its first canonical instance map");
    };
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(key.map_id, key.instance_id)
            .unwrap()
            .owning_group_guid_like_cpp(),
        Some(group_guid)
    );
    assert_eq!(
        group_registry
            .get(&group_guid)
            .unwrap()
            .owned_instances_like_cpp()
            .count(),
        1
    );

    let adopted = ensure_world_map(&mut session).unwrap();
    assert!(matches!(
        adopted,
        wow_map::CreateMapDecision::Existing { key: adopted_key, .. } if adopted_key == key
    ));
    assert_eq!(
        canonical
            .lock()
            .unwrap()
            .find_map(key.map_id, key.instance_id)
            .unwrap()
            .owning_group_guid_like_cpp(),
        Some(group_guid)
    );
    assert_eq!(
        group_registry
            .get(&group_guid)
            .unwrap()
            .owned_instances_like_cpp()
            .count(),
        1
    );
}
#[test]
fn canonical_player_group_adopts_existing_unowned_instance_map_like_cpp() {
    let canonical = shared_canonical_map_manager();
    let group_registry = Arc::new(GroupRegistry::default());
    let configure_group_session = |session: &mut WorldSession, leader, name: &str| {
        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.attach_player_controller_like_cpp(SessionPlayerController::new(
            leader,
            name.to_string(),
            Position::new(3700.0, 1500.0, 120.0, 0.0),
            631,
            1,
            1,
            80,
            0,
        ));
        session
            .instances
            .set_fixture_raid_difficulty_for_test_like_cpp(3);
        install_create_map_active_lock_stores_like_cpp(session, 631, 3, 77, 2);

        let group = GroupInfo::new(leader);
        let group_guid = group.group_guid;
        group_registry.register_group_like_cpp(group_guid, group);
        session
            .social
            .set_group_guid_for_test_like_cpp(Some(group_guid));
        session.set_group_registry(
            Arc::clone(&group_registry),
            Arc::new(PendingInvites::default()),
        );
        group_guid
    };
    let assert_selects_same_map =
        |session: &mut WorldSession,
         map_owner_group_guid,
         selected_group_guid,
         expected_group_instances: &[(u32, u32)]| {
            for _ in 0..2 {
                assert!(matches!(
                    ensure_world_map(session),
                    Some(wow_map::CreateMapDecision::Existing { key, .. })
                        if key == wow_map::MapKey::new(631, 1)
                ));
                let manager = canonical.lock().unwrap();
                assert_eq!(
                    manager
                        .find_map(631, 1)
                        .unwrap()
                        .owning_group_guid_like_cpp(),
                    Some(map_owner_group_guid)
                );
                drop(manager);

                let owner_instances = group_registry
                    .get(&map_owner_group_guid)
                    .unwrap()
                    .owned_instances_like_cpp()
                    .map(|owned| (owned.map_id, owned.instance_id))
                    .collect::<Vec<_>>();
                assert_eq!(owner_instances, vec![(631, 1)]);
                let selected_group_instances = group_registry
                    .get(&selected_group_guid)
                    .unwrap()
                    .owned_instances_like_cpp()
                    .map(|owned| (owned.map_id, owned.instance_id))
                    .collect::<Vec<_>>();
                assert_eq!(
                    selected_group_instances.as_slice(),
                    expected_group_instances
                );
            }
        };

    let leader = ObjectGuid::create_player(1, 71);
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let group_guid = configure_group_session(&mut session, leader, "DungeonAdopt");
    let token = install_active_instance_lock_mgr_like_cpp(&mut session, leader, 631, 3, 1);
    canonical
        .lock()
        .unwrap()
        .create_map_entry(
            631,
            1,
            3,
            wow_map::ManagedMapKind::Dungeon {
                has_reset_schedule: true,
            },
        )
        .set_instance_lock_context(Some(wow_map::CreateMapInstanceLockContext {
            instance_id: 1,
            difficulty_id: 3,
            token,
            owner_guid_counter: leader.counter() as u64,
        }));
    assert_selects_same_map(&mut session, group_guid, group_guid, &[(631, 1)]);

    let second_leader = ObjectGuid::create_player(1, 72);
    let (mut second_session, _second_pkt_tx, _second_send_rx) = make_session();
    let second_group_guid =
        configure_group_session(&mut second_session, second_leader, "DungeonSecondGroup");
    let second_entries = create_map_db2_entries(&second_session, 631, 3).unwrap();
    assert!(second_entries.is_instance_id_bound());
    let shared_instance_lock_mgr = Arc::clone(
        session
            .core
            .instance_lock_mgr
            .as_ref()
            .expect("first group's instance lock manager"),
    );
    second_session.set_instance_lock_mgr(Arc::clone(&shared_instance_lock_mgr));
    assert!(Arc::ptr_eq(
        session.core.instance_lock_mgr.as_ref().unwrap(),
        second_session.core.instance_lock_mgr.as_ref().unwrap(),
    ));
    let now = u64::try_from(unix_now()).unwrap_or(0);
    shared_instance_lock_mgr
        .write()
        .unwrap()
        .update_instance_lock_for_player_at(
            second_leader,
            &second_entries,
            wow_instances::InstanceLockUpdateEvent {
                instance_id: 1,
                new_data: String::new(),
                instance_completed_encounters_mask: 0,
                completed_encounter_bit: None,
                entrance_world_safe_loc_id: None,
            },
            wow_instances::ResetSchedule::default(),
            now,
        )
        .expect("second group leader's shared instance lock");
    assert_eq!(
        shared_instance_lock_mgr
            .read()
            .unwrap()
            .find_active_instance_lock_at(second_leader, &second_entries, now)
            .map(|lock| lock.instance_id),
        Some(1)
    );
    assert_ne!(group_guid, second_group_guid);
    assert_selects_same_map(&mut second_session, group_guid, second_group_guid, &[]);
}
