//! Session scenarios exercising the represented instances responsibility.
//!
//! Split out of session_tests.rs under #626; assertions and registrations
//! are unchanged and the shared fixtures stay in the parent module.

use super::*;
use crate::handlers::test_support::session_helpers::{
    apply_far_sight, current_player_map_key, mutate_canonical_creature, read_creature_loot_auth,
    read_go_loot_auth, rep_seer_guid, set_player_map_pos,
};

#[test]
fn far_sight_enable_rejects_cross_instance_target_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 4260);
    let target_guid = test_creature_guid(4261);
    let previous_seer = test_creature_guid(4262);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_guid(Some(player_guid));
    session.fixtures.identity.player_name = Some("FarSightCrossInstance".into());
    session.fixtures.movement.player_position = Some(Position::new(10.0, 10.0, 0.0, 0.0));
    session.core.current_map_id = 571;
    session
        .visibility
        .set_represented_seer_guid_fixture_like_cpp(Some(previous_seer));
    insert_session_player_into_canonical_map_like_cpp(&session, &canonical, 571, 11);
    set_canonical_player_farsight_object_on_map_like_cpp(
        &canonical,
        player_guid,
        target_guid,
        571,
        11,
    );
    add_canonical_test_creature_on_map(
        &canonical,
        target_guid,
        9003,
        Position::new(12.0, 10.0, 0.0, 0.0),
        0,
        571,
        12,
    );

    apply_far_sight(&mut session, true);

    assert_eq!(rep_seer_guid(&session), Some(previous_seer));
    assert!(
        !canonical
            .lock()
            .unwrap()
            .find_map(571, 11)
            .unwrap()
            .map()
            .contains_map_object_like_cpp(target_guid)
    );
}
#[test]
fn far_sight_enable_same_nonzero_instance_sets_seer_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 4263);
    let target_guid = test_creature_guid(4264);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_player_guid(Some(player_guid));
    session.fixtures.identity.player_name = Some("FarSightSameInstance".into());
    session.fixtures.movement.player_position = Some(Position::new(10.0, 10.0, 0.0, 0.0));
    session.core.current_map_id = 571;
    insert_session_player_into_canonical_map_like_cpp(&session, &canonical, 571, 13);
    add_canonical_test_creature_on_map(
        &canonical,
        target_guid,
        9004,
        Position::new(12.0, 10.0, 0.0, 0.0),
        0,
        571,
        13,
    );
    set_canonical_player_farsight_object_on_map_like_cpp(
        &canonical,
        player_guid,
        target_guid,
        571,
        13,
    );

    apply_far_sight(&mut session, true);

    assert_eq!(rep_seer_guid(&session), Some(target_guid));
}
#[test]
fn canonical_player_logout_cleanup_preserves_other_map_objects_like_cpp() {
    run_canonical_player_owner_test(|| {
        let (mut session, _, _) = make_session();
        let (mut other_session, _, _) = make_session();
        let canonical = shared_canonical_map_manager();
        let player_guid = ObjectGuid::create_player(1, 47);
        let other_player_guid = ObjectGuid::create_player(1, 48);
        let creature_guid = test_creature_guid(19_041);

        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_player_guid(Some(player_guid));
        session.fixtures.identity.player_name = Some("LogoutOnlySelf".into());
        session.fixtures.movement.player_position = Some(Position::new(1.0, 2.0, 3.0, 0.0));
        session.core.current_map_id = 571;

        other_session.set_player_guid(Some(other_player_guid));
        other_session.fixtures.identity.player_name = Some("OtherStays".into());
        other_session.fixtures.movement.player_position = Some(Position::new(4.0, 5.0, 6.0, 0.0));
        other_session.core.current_map_id = 571;

        insert_session_player_into_canonical_map_like_cpp(&session, &canonical, 571, 0);
        assert!(s12::adopt_player(&mut session));
        insert_session_player_into_canonical_map_like_cpp(&other_session, &canonical, 571, 0);
        add_canonical_test_creature(
            &canonical,
            creature_guid,
            123,
            Position::new(7.0, 8.0, 9.0, 0.0),
            0,
        );

        session.cleanup_shared_runtime_state();

        let manager = canonical.lock().unwrap();
        let map = manager.find_map(571, 0).unwrap().map();
        assert!(map.get_typed_player(player_guid).is_none());
        assert!(map.get_typed_player(other_player_guid).is_some());
        assert!(
            map.with_creature_like_cpp(creature_guid, Clone::clone)
                .is_some()
        );
    });
}
#[test]
fn canonical_player_logout_cleanup_missing_map_is_noop_like_cpp() {
    run_canonical_player_owner_test(|| {
        let (mut session, _, _) = make_session();
        let canonical = shared_canonical_map_manager();
        let player_guid = ObjectGuid::create_player(1, 49);

        session.set_canonical_map_manager(Arc::clone(&canonical));
        session.set_player_guid(Some(player_guid));
        session.fixtures.identity.player_name = Some("NoMap".into());
        session.fixtures.movement.player_position = Some(Position::new(1.0, 2.0, 3.0, 0.0));
        session.core.current_map_id = 571;

        assert!(canonical.lock().unwrap().find_map(571, 0).is_none());
        session.cleanup_shared_runtime_state();
        assert!(canonical.lock().unwrap().find_map(571, 0).is_none());
    });
}
#[test]
fn canonical_player_logout_disconnect_cleanup_removes_player_from_map_like_cpp() {
    run_canonical_player_owner_test(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (mut session, _, _) = make_session();
                let canonical = shared_canonical_map_manager();
                let player_guid = ObjectGuid::create_player(1, 50);

                session.set_canonical_map_manager(Arc::clone(&canonical));
                session.set_player_guid(Some(player_guid));
                session.fixtures.identity.player_name = Some("DisconnectMap".into());
                session.fixtures.movement.player_position = Some(Position::new(1.0, 2.0, 3.0, 0.0));
                session.core.current_map_id = 571;

                insert_session_player_into_canonical_map_like_cpp(&session, &canonical, 571, 0);
                assert!(s12::adopt_player(&mut session));

                cleanup_shared_on_disconnect(&mut session).await;

                assert!(
                    canonical
                        .lock()
                        .unwrap()
                        .find_map(571, 0)
                        .unwrap()
                        .map()
                        .get_typed_player(player_guid)
                        .is_none()
                );
            });
    });
}
#[test]
fn legacy_turret_ai_can_attack_uses_active_map_difficulty_range_like_cpp() {
    let manager = shared_map_manager();
    let (mut session, _, _) = make_session();
    let creature_guid = test_creature_guid(91_306);
    let manager = session
        .core
        .canonical_map_manager
        .clone()
        .unwrap_or_else(|| manager.clone());
    register_test_creature(&mut session, manager.clone(), creature_guid, 25);
    mut_creature(&mut session, creature_guid, |creature| {
        creature.set_spell(0, 7_004);
        creature.unit_mut().set_combat_reach(0.0);
    })
    .unwrap();
    let mut active_misc = spell_misc_entry_like_cpp(8_303, 7_004, 72);
    active_misc.difficulty_id = 2;
    let config = CreatureAggroConfigLikeCpp {
        spell_misc_store: Some(Arc::new(wow_data::SpellMiscStore::from_entries([
            spell_misc_entry_like_cpp(8_302, 7_004, 71),
            active_misc,
        ]))),
        spell_range_store: Some(Arc::new(wow_data::SpellRangeStore::from_entries([
            spell_range_entry_like_cpp(71, 0.0, 2.0),
            spell_range_entry_like_cpp(72, 0.0, 10.0),
        ]))),
        difficulty_store: Some(Arc::new(DifficultyStore::from_entries([DifficultyEntry {
            id: 2,
            instance_type: 0,
            flags: 0,
            fallback_difficulty_id: 0,
            toggle_difficulty_id: 0,
        }]))),
        ..aggro_hostile_config_like_cpp()
    };
    let guard = manager.lock().unwrap();
    let creature = guard.find_creature(0, 0, creature_guid).unwrap();
    let mut candidate = aggro_candidate_like_cpp(
        ObjectGuid::create_player(1, 91_307),
        Position::new(16.0, 10.0, 0.0, 0.0),
    );
    candidate.player_combat_reach = 0.0;
    candidate.map_difficulty_id = 2;

    assert_eq!(
        creature_ai_can_attack_decision_like_cpp(
            &CreatureAiKindLikeCpp::TurretAI,
            &creature.creature,
            &candidate,
            &config,
        ),
        CreatureAiCanAttackDecisionLikeCpp::Allowed,
        "active difficulty range 10 must win over base range 2"
    );
    candidate.map_difficulty_id = 0;
    assert_eq!(
        creature_ai_can_attack_decision_like_cpp(
            &CreatureAiKindLikeCpp::TurretAI,
            &creature.creature,
            &candidate,
            &config,
        ),
        CreatureAiCanAttackDecisionLikeCpp::Rejected
    );
}

#[test]
fn login_map_selection_skips_transfer_access_condition_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 87_001);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "LoginAdmissionPhase".to_string(),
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
    session.set_instance_ignore_raid_like_cpp(true);
    install_create_map_active_lock_stores_with_expansion_and_max_players_like_cpp(
        &mut session,
        631,
        3,
        77,
        2,
        2,
        25,
    );
    session.set_map_difficulty_x_condition_store(Arc::new(
        wow_data::MapDifficultyXConditionStore::from_entries([
            wow_data::MapDifficultyXConditionEntry {
                id: 222,
                failure_description: String::new(),
                player_condition_id: 333,
                order_index: 0,
                map_difficulty_id: 900,
            },
        ]),
    ));
    session.set_player_condition_store(Arc::new(wow_data::PlayerConditionStore::from_entries([
        wow_data::PlayerConditionEntry {
            id: 333,
            class_mask: 1 << 1,
            ..Default::default()
        },
    ])));

    let decision =
        wow_world_instances::ensure_canonical_login_map_for_current_player_like_cpp(&mut session)
            .expect("login map creation follows Player::LoadFromDB admission");
    let key = decision.map_key().expect("dungeon map was selected");
    assert_eq!(key.map_id, 631);
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(key.map_id, key.instance_id)
            .is_some()
    );
    assert!(send_rx.try_recv().is_err());
}

#[test]
fn login_map_selection_skips_transfer_raid_group_preflight_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 87_002);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "LoginRaidGroupPhase".to_string(),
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
    install_create_map_active_lock_stores_with_expansion_and_max_players_like_cpp(
        &mut session,
        631,
        3,
        77,
        2,
        2,
        25,
    );

    assert_eq!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Reject {
            side_effects: Vec::new()
        })
    );
    assert_eq!(
        send_rx.try_recv().expect("raid-group transfer abort"),
        wow_packet::packets::misc::TransferAborted {
            map_id: 631,
            arg: 0,
            map_difficulty_x_condition_id: 0,
            transfer_abort: wow_world_instances::TRANSFER_ABORT_NEED_GROUP_LIKE_CPP,
        }
        .to_bytes()
    );

    let decision =
        wow_world_instances::ensure_canonical_login_map_for_current_player_like_cpp(&mut session)
            .expect("login map creation does not apply the transfer raid-group gate");
    let key = decision.map_key().expect("dungeon map was selected");
    assert_eq!(key.map_id, 631);
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(key.map_id, key.instance_id)
            .is_some()
    );
    assert!(send_rx.try_recv().is_err());
}

#[test]
fn instance_count_allows_under_limit_and_existing_instance_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    session.set_max_instances_per_hour_like_cpp(5);
    for instance_id in 100..104 {
        add_instance_enter_time(&mut session, instance_id, 1_000);
    }

    assert!(check_instance_count_at(&mut session, 200, 1_000));
    add_instance_enter_time(&mut session, 104, 1_000);
    assert!(check_instance_count_at(&mut session, 102, 1_000));
    assert!(!check_instance_count_at(&mut session, 200, 1_000));
}
#[test]
fn instance_count_prunes_expired_entries_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    session.set_max_instances_per_hour_like_cpp(2);
    session
        .instances
        .insert_represented_instance_reset_time_for_test_like_cpp(1, 10);
    session
        .instances
        .insert_represented_instance_reset_time_for_test_like_cpp(2, 5_000);

    assert!(check_instance_count_at(&mut session, 3, 20));
    assert!(
        !session
            .instances
            .represented_instance_reset_times_for_test_like_cpp()
            .contains_key(&1)
    );
    assert!(
        session
            .instances
            .represented_instance_reset_times_for_test_like_cpp()
            .contains_key(&2)
    );
}

#[test]
fn canonical_player_existing_instance_map_rejects_incompatible_player_lock_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    session.core.set_realm_id(7);
    let canonical = shared_canonical_map_manager();
    let leader = ObjectGuid::create_player(7, 67);
    let member = ObjectGuid::create_player(7, 68);
    let instance_owner = ObjectGuid::create_player(7, 69);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        member,
        "DungeonLockReject".to_string(),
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

    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    group.add_member(member);
    group.set_recent_instance_like_cpp(631, instance_owner, 9001);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));

    let entries = create_map_db2_entries(&session, 631, 3).unwrap();
    let now = u64::try_from(unix_now()).unwrap_or(0);
    let mut mgr = wow_instances::InstanceLockMgr::default();
    let target_lock = mgr
        .create_instance_lock_for_new_instance_at(
            instance_owner,
            &entries,
            9001,
            wow_instances::ResetSchedule::default(),
            now,
        )
        .unwrap()
        .clone();
    mgr.update_instance_lock_for_player_at(
        member,
        &entries,
        wow_instances::InstanceLockUpdateEvent {
            instance_id: 9002,
            new_data: String::new(),
            instance_completed_encounters_mask: 0,
            completed_encounter_bit: None,
            entrance_world_safe_loc_id: None,
        },
        wow_instances::ResetSchedule::default(),
        now,
    )
    .unwrap();
    session.set_instance_lock_mgr(Arc::new(std::sync::RwLock::new(mgr)));

    let target_context = wow_map::CreateMapInstanceLockContext {
        instance_id: 9001,
        difficulty_id: 3,
        token: create_map_instance_lock_token_like_cpp(instance_owner, &entries, &target_lock),
        owner_guid_counter: instance_owner.counter() as u64,
    };
    {
        let mut manager = canonical.lock().unwrap();
        manager
            .create_map_entry(
                631,
                9001,
                3,
                wow_map::ManagedMapKind::Dungeon {
                    has_reset_schedule: true,
                },
            )
            .set_instance_lock_context(Some(target_context));
    }

    assert_eq!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Reject {
            side_effects: Vec::new()
        })
    );
    assert_eq!(
        send_rx.try_recv().expect("SMSG_TRANSFER_ABORTED"),
        wow_packet::packets::misc::TransferAborted {
            map_id: 631,
            arg: 0,
            map_difficulty_x_condition_id: 0,
            transfer_abort: wow_instances::TransferAbortReason::LockedToDifferentInstance as u32,
        }
        .to_bytes()
    );
    assert!(
        canonical
            .lock()
            .unwrap()
            .find_map(631, 9001)
            .unwrap()
            .map()
            .get_typed_player(member)
            .is_none(),
        "rejected player must not be synchronized into the incompatible instance map"
    );
}
#[test]
fn canonical_player_dungeon_create_map_regenerates_conflicting_encounter_lock_instance_like_cpp() {
    let (mut session, _pkt_tx, _send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let owner = ObjectGuid::create_player(1, 66);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        owner,
        "DungeonConflict".to_string(),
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
    install_create_map_encounter_lock_stores_like_cpp(&mut session, 631, 3, 77, 2);
    let active_token = install_active_instance_lock_mgr_like_cpp(&mut session, owner, 631, 3, 9001);

    {
        let mut manager = canonical.lock().unwrap();
        manager.init_instance_ids(9001);
        for instance_id in 1..=9001 {
            manager.register_instance_id(instance_id);
        }
        manager
            .create_map_entry(
                631,
                9001,
                3,
                wow_map::ManagedMapKind::Dungeon {
                    has_reset_schedule: true,
                },
            )
            .set_instance_lock_token(Some(active_token.wrapping_add(1)));
    }

    let decision = ensure_world_map(&mut session).unwrap();
    let lock_context =
        wow_world_instances::create_map_active_instance_lock_context_like_cpp(&session, 631, 3)
            .unwrap();

    assert_eq!(
        decision,
        wow_map::CreateMapDecision::Create {
            key: wow_map::MapKey::new(631, 9002),
            difficulty_id: 3,
            kind: wow_map::ManagedMapKind::Dungeon {
                has_reset_schedule: true,
            },
            side_effects: vec![
                wow_map::CreateMapSideEffect::SetInstanceLockInstanceId { instance_id: 9002 },
                wow_map::CreateMapSideEffect::SetPlayerRecentInstance { instance_id: 9002 },
            ],
        }
    );
    assert_eq!(lock_context.instance_id, 9002);
    assert_eq!(rep_recent_instance_id(&session, 631), 9002);

    let manager = canonical.lock().unwrap();
    assert_eq!(
        manager.find_map(631, 9001).unwrap().instance_lock_token(),
        Some(active_token.wrapping_add(1))
    );
    assert_eq!(
        manager.find_map(631, 9002).unwrap().instance_lock_token(),
        Some(lock_context.token)
    );
    assert!(
        manager
            .find_map(631, 9002)
            .unwrap()
            .map()
            .get_typed_player(owner)
            .is_some(),
        "player snapshot should enter the regenerated instance map"
    );
}
#[test]
fn canonical_world_map_login_binding_rejects_dungeon_missing_difficulty_like_cpp() {
    let (mut session, _pkt_tx, send_rx) = make_session();
    let canonical = shared_canonical_map_manager();
    let guid = ObjectGuid::create_player(1, 42);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.set_map_store(Arc::new(wow_data::MapStore::from_entries([
        wow_data::MapEntry {
            id: 33,
            instance_type: wow_data::map::MAP_INSTANCE,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        guid,
        "Player".to_string(),
        Position::new(1.0, 2.0, 3.0, 0.0),
        33,
        1,
        1,
        10,
        0,
    ));

    assert_eq!(
        ensure_world_map(&mut session),
        Some(wow_map::CreateMapDecision::Reject {
            side_effects: Vec::new()
        })
    );
    assert_eq!(
        send_rx.try_recv().expect("SMSG_TRANSFER_ABORTED"),
        wow_packet::packets::misc::TransferAborted {
            map_id: 33,
            arg: 0,
            map_difficulty_x_condition_id: 0,
            transfer_abort: TRANSFER_ABORT_DIFFICULTY_LIKE_CPP,
        }
        .to_bytes()
    );
    assert!(send_rx.try_recv().is_err());
    assert!(canonical.lock().unwrap().find_map(33, 0).is_none());
}
#[test]
fn canonical_loot_object_lookups_and_mutations_use_player_instance_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_700);
    let creature_guid = test_creature_guid(61_701);
    let gameobject_guid = test_gameobject_guid(61_702, 61_702);
    let position = Position::new(10.0, 20.0, 30.0, 1.0);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "InstanceOwner".to_string(),
        position,
        571,
        1,
        1,
        80,
        0,
    ));
    add_canonical_test_player_on_map(&canonical, player_guid, position, 571, 7);
    add_canonical_test_creature_on_map(&canonical, creature_guid, 9_100, position, 0, 571, 0);
    add_canonical_test_creature_on_map(&canonical, creature_guid, 9_107, position, 0, 571, 7);
    add_canonical_test_gameobject_on_map(&canonical, gameobject_guid, 9_200, position, 571, 0);
    add_canonical_test_gameobject_on_map(&canonical, gameobject_guid, 9_207, position, 571, 7);

    assert_eq!(
        creature_access(&session, creature_guid).map(|access| access.entry),
        Some(9_107)
    );
    assert_eq!(
        canonical_go_access(&session, gameobject_guid).map(|access| access.entry),
        Some(9_207)
    );
    assert_eq!(
        mutate_canonical_creature(&mut session, creature_guid, |creature| {
            creature.unit_mut().set_health(37);
            creature.current_health()
        }),
        Some(37)
    );
    assert!(
        mut_gameobject(&mut session, gameobject_guid, |gameobject| {
            gameobject.set_created_by(player_guid)
        },)
        .is_some()
    );

    let guard = canonical.lock().unwrap();
    let default_map = guard.find_map(571, 0).unwrap().map();
    assert_eq!(
        default_map
            .with_creature_like_cpp(creature_guid, Clone::clone)
            .unwrap()
            .current_health(),
        100
    );
    assert!(
        default_map
            .get_typed_game_object(gameobject_guid)
            .unwrap()
            .owner_guid()
            .is_empty()
    );
    let player_map = guard.find_map(571, 7).unwrap().map();
    assert_eq!(
        player_map
            .with_creature_like_cpp(creature_guid, Clone::clone)
            .unwrap()
            .current_health(),
        37
    );
    assert_eq!(
        player_map
            .get_typed_game_object(gameobject_guid)
            .unwrap()
            .owner_guid(),
        player_guid
    );
}
#[test]
fn canonical_loot_lookup_fails_closed_while_player_is_in_two_maps_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_703);
    let creature_guid = test_creature_guid(61_704);
    let gameobject_guid = test_gameobject_guid(61_705, 61_705);
    let position = Position::new(10.0, 20.0, 30.0, 1.0);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "TransferringOwner".to_string(),
        position,
        571,
        1,
        1,
        80,
        0,
    ));
    add_canonical_test_player_on_map(&canonical, player_guid, position, 571, 7);
    add_canonical_test_player_on_map(&canonical, player_guid, position, 571, 8);
    add_canonical_test_creature_on_map(&canonical, creature_guid, 9_107, position, 0, 571, 7);
    add_canonical_test_gameobject_on_map(&canonical, gameobject_guid, 9_207, position, 571, 7);

    assert_eq!(current_player_map_key(&session), None);
    assert_eq!(
        session.core.canonical_object_lookup_map_key_like_cpp(571),
        None
    );
    assert!(read_creature_loot_auth(&session, creature_guid).is_none());
    assert!(read_go_loot_auth(&session, gameobject_guid).is_none());
}
/// The designated loot owner is the incarnation on the player's own map
/// instance: claiming the spawn's loot in instance 7 leaves the same spawn's
/// loot in instance 0 untouched.
///
/// #1263 F6-8E: ported from the legacy-store lookup to the canonical maps.
#[tokio::test]
async fn loot_authority_lookup_uses_player_instance_like_cpp() {
    let (mut session, _, _) = make_session();
    let canonical = shared_canonical_map_manager();
    let player_guid = ObjectGuid::create_player(1, 61_705);
    let creature_guid = test_creature_guid(61_706);
    let position = Position::new(15.0, 25.0, 35.0, 1.5);

    session.set_canonical_map_manager(Arc::clone(&canonical));
    session.attach_player_controller_like_cpp(SessionPlayerController::new(
        player_guid,
        "InstanceOwner".to_string(),
        position,
        571,
        1,
        1,
        80,
        0,
    ));
    add_canonical_test_player_on_map(&canonical, player_guid, position, 571, 7);
    for instance_id in [0, 7] {
        add_canonical_test_creature_indexed_on_map_with_level(
            &canonical,
            creature_guid,
            9_257,
            position,
            571,
            instance_id,
            33,
        );
    }

    let make_loot = |coins| CreatureLoot {
        loot_guid: creature_guid,
        coins,
        unlooted_count: 0,
        loot_type: LOOT_TYPE_CORPSE_LIKE_CPP,
        dungeon_encounter_id: 0,
        loot_method: 0,
        loot_master: ObjectGuid::EMPTY,
        round_robin_player: ObjectGuid::EMPTY,
        player_ffa_items: Vec::new(),
        players_looting: Vec::new(),
        allowed_looters: vec![player_guid],
        items: Vec::new(),
        looted_by_player: false,
    };
    {
        let mut manager = canonical.lock().unwrap();
        for (instance_id, coins) in [(0, 100), (7, 700)] {
            let _ = manager
                .find_map_mut(571, instance_id)
                .unwrap()
                .map_mut()
                .get_typed_creature_mut(creature_guid)
                .unwrap()
                .initialize_shared_loot_authority_like_cpp(make_loot(coins));
        }
    }

    let wow_world_core::session::OwnedLootAuthorityLookupOutcomeLikeCpp::Found(selected_authority) =
        owned_loot_auth_outcome(&mut session, creature_guid)
    else {
        panic!("the player's instance owns the creature's loot");
    };
    assert_eq!(
        selected_authority
            .shared_snapshot_like_cpp()
            .unwrap()
            .loot
            .coins,
        700
    );

    let claim = selected_authority
        .reserve_money_like_cpp(player_guid)
        .await
        .expect("instance 7 money pool is claimable");
    assert!(claim.commit_like_cpp().unwrap());

    let manager = canonical.lock().unwrap();
    let coins = |instance_id| {
        manager
            .find_map(571, instance_id)
            .unwrap()
            .map()
            .get_typed_creature(creature_guid)
            .unwrap()
            .loot_authority_like_cpp()
            .shared_snapshot_like_cpp()
            .unwrap()
            .loot
            .coins
    };
    assert_eq!(
        coins(0),
        100,
        "claiming instance 7 must not steal from the same spawn in instance 0"
    );
    assert_eq!(coins(7), 0);
}
#[test]
fn player_registry_publishes_instance_group_party_type_like_cpp() {
    let (mut session, _, _) = make_session();
    let guid = ObjectGuid::create_player(1, 49);
    let registry = Arc::new(PlayerRegistry::default());
    let canonical = shared_canonical_map_manager();
    assert!(registry.bind_canonical_map_manager(Arc::clone(&canonical)));
    session.set_canonical_map_manager(Arc::clone(&canonical));
    add_canonical_test_player_on_map(&canonical, guid, Position::new(1.0, 2.0, 3.0, 0.0), 571, 0);
    let group_registry = Arc::new(GroupRegistry::default());
    let position = Position::new(1.0, 2.0, 3.0, 0.0);

    let home_group = GroupInfo::new(guid);
    let home_group_guid = home_group.group_guid;
    group_registry.register_group_like_cpp(home_group_guid, home_group);

    let mut instance_group = GroupInfo::new(guid);
    instance_group.group_category = wow_social::group::GROUP_CATEGORY_INSTANCE_LIKE_CPP;
    let instance_group_guid = instance_group.group_guid;
    group_registry.register_group_like_cpp(instance_group_guid, instance_group);

    session.set_player_guid(Some(guid));
    set_player_map_pos(&mut session, 571, position);
    session.fixtures.identity.player_name = Some("InstancePartyTypeTester".to_string());
    session
        .social
        .set_group_guid_for_test_like_cpp(Some(home_group_guid));
    session.set_player_registry(Arc::clone(&registry));
    session.set_group_registry(group_registry, Arc::new(PendingInvites::default()));

    session.register_in_player_registry();

    let party_type = canonical_party_type_for_test(&canonical, guid);
    assert_eq!(
        party_type,
        [
            wow_social::group::GROUP_TYPE_NORMAL_LIKE_CPP,
            wow_social::group::GROUP_TYPE_NORMAL_LIKE_CPP
        ]
    );
}
