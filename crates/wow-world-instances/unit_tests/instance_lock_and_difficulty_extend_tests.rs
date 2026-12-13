// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use super::*;

#[tokio::test]
async fn set_difficulty_id_missing_and_non_instance_maps_preserve_solo_recent_like_cpp() {
    for non_instance in [false, true] {
        let (mut host, instance_rx, send_rx) = InstancesTestHost::new_with_realm_send();
        let player_guid = ObjectGuid::create_player(1, 42);
        let fixture = install_live_reset_fixture_like_cpp(&mut host, player_guid, true);
        {
            let mut manager = fixture.canonical.lock().unwrap();
            assert!(manager.destroy_map(631, 100));
            if non_instance {
                manager.create_world_map(631, 100);
            }
        }
        install_reset_difficulty_store_like_cpp(&mut host);

        {
            let mut cx = host.instance_difficulty_cx();
            handle_set_difficulty_id_like_cpp(&mut cx, set_difficulty_request(2)).await;
        }

        assert!(instance_rx.try_recv().is_err());

        let difficulty = send_rx.try_recv().expect("difficulty packet");
        assert_eq!(
            WorldPacket::from_bytes(&difficulty).server_opcode(),
            Some(ServerOpcodes::SetDungeonDifficulty)
        );
        assert!(send_rx.try_recv().is_err());
        assert_eq!(
            host.instances
                .represented_player_recent_instance_id_like_cpp(host.hub_ref(), 631),
            100
        );
        assert_eq!(
            host.instances
                .represented_dungeon_difficulty_id_like_cpp(host.hub_ref()),
            2
        );
        assert_reset_lock_expiry_unchanged_like_cpp(&fixture, player_guid, fixture.expiry_time);
    }
}

#[tokio::test]
async fn set_difficulty_id_missing_and_non_instance_maps_preserve_group_recent_like_cpp() {
    for non_instance in [false, true] {
        let (mut host, instance_rx, send_rx) = InstancesTestHost::new_with_realm_send();
        let player_guid = ObjectGuid::create_player(1, 42);
        let fixture = install_live_reset_fixture_like_cpp(&mut host, player_guid, true);
        {
            let mut manager = fixture.canonical.lock().unwrap();
            assert!(manager.destroy_map(631, 100));
            if non_instance {
                manager.create_world_map(631, 100);
            }
        }
        let (group_registry, group_guid) = install_reset_group_like_cpp(&mut host, player_guid);
        install_reset_difficulty_store_like_cpp(&mut host);
        let port = GroupPersistenceFixtureLikeCpp::new(
            RepresentedGroupPersistenceOutcomeLikeCpp::Applied { command_count: 1 },
        );
        host.lifecycle
            .set_represented_group_persistence_port_like_cpp(port.clone());

        {
            let mut cx = host.instance_difficulty_cx();
            handle_set_difficulty_id_like_cpp(&mut cx, set_difficulty_request(2)).await;
        }

        assert!(instance_rx.try_recv().is_err());

        let difficulty = send_rx.try_recv().expect("difficulty packet");
        assert_eq!(
            WorldPacket::from_bytes(&difficulty).server_opcode(),
            Some(ServerOpcodes::SetDungeonDifficulty)
        );
        assert!(send_rx.try_recv().is_err());
        let group = group_registry.get(&group_guid).unwrap();
        assert_eq!(group.recent_instance_id_like_cpp(631), 100);
        assert_eq!(group.dungeon_difficulty_id, 2);
        drop(group);
        assert_eq!(
            host.instances
                .represented_dungeon_difficulty_id_like_cpp(host.hub_ref()),
            2
        );
        assert_eq!(port.requests.lock().unwrap().len(), 1);
        assert_reset_lock_expiry_unchanged_like_cpp(&fixture, player_guid, fixture.expiry_time);
    }
}

#[tokio::test]
async fn reset_instances_group_non_leader_is_silent_and_retains_recent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let player_guid = ObjectGuid::create_player(1, 42);
    let leader_guid = ObjectGuid::create_player(1, 43);
    let _fixture = install_live_reset_fixture_like_cpp(&mut host, player_guid, true);
    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader_guid);
    group.add_member(player_guid);
    group.link_owned_instance_like_cpp(631, 100);
    group.set_recent_instance_like_cpp(631, leader_guid, 100);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
    host.social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    host.core.directory.group_registry = Some(group_registry.clone());
    host.core.directory.pending_invites = Some(Arc::new(PendingInvites::default()));

    {
        let mut cx = host.instance_lock_ops_cx();
        handle_reset_instances_like_cpp(&mut cx, WorldPacket::from_bytes(&[])).await;
    }

    assert!(send_rx.try_recv().is_err());
    assert_eq!(
        group_registry
            .get(&group_guid)
            .unwrap()
            .recent_instance_id_like_cpp(631),
        100
    );
}

#[tokio::test]
async fn reset_instances_inside_instance_is_silent_and_retains_recent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let player_guid = ObjectGuid::create_player(1, 42);
    let _fixture = install_live_reset_fixture_like_cpp(&mut host, player_guid, true);
    host.hub_mut()
        .set_player_map_position_like_cpp(631, Position::ZERO);

    {
        let mut cx = host.instance_lock_ops_cx();
        handle_reset_instances_like_cpp(&mut cx, WorldPacket::from_bytes(&[])).await;
    }

    assert!(send_rx.try_recv().is_err());
    assert_eq!(
        host.instances
            .represented_player_recent_instance_id_like_cpp(host.hub_ref(), 631),
        100
    );
}

#[tokio::test]
async fn set_difficulty_id_group_persistence_failure_does_not_roll_back_reset_like_cpp() {
    let (mut host, instance_rx, send_rx) = InstancesTestHost::new_with_realm_send();
    let player_guid = ObjectGuid::create_player(1, 42);
    let fixture = install_live_reset_fixture_like_cpp(&mut host, player_guid, true);
    let (group_registry, group_guid) = install_reset_group_like_cpp(&mut host, player_guid);
    install_reset_difficulty_store_like_cpp(&mut host);
    let port = GroupPersistenceFixtureLikeCpp::new(
        RepresentedGroupPersistenceOutcomeLikeCpp::FailedAfterPrefix {
            applied: 0,
            reason: "fixture difficulty persistence failure".to_string(),
        },
    );
    host.lifecycle
        .set_represented_group_persistence_port_like_cpp(port.clone());

    {
        let mut cx = host.instance_difficulty_cx();
        handle_set_difficulty_id_like_cpp(&mut cx, set_difficulty_request(2)).await;
    }

    assert!(instance_rx.try_recv().is_err());

    let reset = send_rx.try_recv().expect("map reset precedes persistence");
    assert_eq!(
        WorldPacket::from_bytes(&reset).server_opcode(),
        Some(ServerOpcodes::InstanceReset)
    );
    let difficulty = send_rx
        .try_recv()
        .expect("difficulty publication is retained");
    assert_eq!(
        WorldPacket::from_bytes(&difficulty).server_opcode(),
        Some(ServerOpcodes::SetDungeonDifficulty)
    );
    assert!(send_rx.try_recv().is_err());
    let group = group_registry.get(&group_guid).unwrap();
    assert_eq!(group.recent_instance_id_like_cpp(631), 0);
    assert_eq!(group.dungeon_difficulty_id, 2);
    drop(group);
    assert_eq!(
        host.instances
            .represented_dungeon_difficulty_id_like_cpp(host.hub_ref()),
        2
    );
    assert_eq!(port.requests.lock().unwrap().len(), 1);
    assert_reset_lock_expiry_unchanged_like_cpp(&fixture, player_guid, fixture.expiry_time);
}

#[tokio::test]
async fn reset_instances_expired_attached_non_new_lock_is_cannot_reset_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    host.core.set_realm_id(7);
    let realm_id = host.core.realm_id();
    let player_guid = ObjectGuid::create_player(realm_id, 42);
    let mut fixture = install_live_reset_fixture_like_cpp(&mut host, player_guid, false);
    let mut expired = wow_instances::InstanceLockMgr::default();
    let entries = fixture.entries.clone();
    let issues = expired.load_from_rows_like_cpp(
        realm_id,
        [],
        [wow_instances::CharacterInstanceLockRow {
            player_guid_counter: player_guid.counter() as u64,
            map_id: 631,
            lock_id: 10,
            instance_id: 100,
            difficulty_id: 4,
            data: String::new(),
            completed_encounters_mask: 0,
            entrance_world_safe_loc_id: 0,
            expiry_time: 10,
            extended: false,
        }],
        |_, _| Some(entries),
    );
    assert!(issues.is_empty());
    fixture.locks = Arc::new(RwLock::new(expired));
    fixture.expiry_time = 10;
    host.core.instance_lock_mgr = Some(Arc::clone(&fixture.locks));
    let attached = fixture
        .locks
        .read()
        .unwrap()
        .find_instance_lock_exact_like_cpp(player_guid, 631, 4, 100)
        .expect("expired fixture must retain its exact attached lock")
        .clone();
    assert!(!attached.is_new);
    assert!(
        fixture
            .locks
            .read()
            .unwrap()
            .find_active_instance_lock_at(player_guid, &fixture.entries, fixture.now)
            .is_none(),
        "the expired attached lock is not generally active for admission"
    );

    {
        let mut cx = host.instance_lock_ops_cx();
        handle_reset_instances_like_cpp(&mut cx, WorldPacket::from_bytes(&[])).await;
    }

    assert!(send_rx.try_recv().is_err());
    assert_eq!(
        host.instances
            .represented_player_recent_instance_id_like_cpp(host.hub_ref(), 631),
        100
    );
    assert_reset_lock_expiry_unchanged_like_cpp(&fixture, player_guid, 10);
}

#[tokio::test]
async fn set_saved_instance_extend_updates_lock_and_sends_calendar_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let player_guid = ObjectGuid::create_player(1, 42);
    let entries = wow_instances::MapDb2Entries {
        map_id: 631,
        difficulty_id: 4,
        lock_id: 10,
        reset_interval: wow_instances::MapDifficultyResetInterval::Weekly,
        max_players: 10,
        is_flex_locking: true,
        is_using_encounter_locks: false,
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let mut mgr = wow_instances::InstanceLockMgr::default();
    mgr.update_instance_lock_for_player_at(
        player_guid,
        &entries,
        wow_instances::InstanceLockUpdateEvent {
            instance_id: 100,
            new_data: String::new(),
            instance_completed_encounters_mask: 0,
            completed_encounter_bit: None,
            entrance_world_safe_loc_id: None,
        },
        wow_instances::ResetSchedule::default(),
        now,
    );

    host.core.player_guid = Some(player_guid);
    host.hub_mut()
        .set_player_map_position_like_cpp(0, Position::ZERO);
    host.catalogs.maps.store = Some(Arc::new(MapStore::from_entries([
        map_entry(0, 0),
        MapEntry {
            id: 631,
            instance_type: 2,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: wow_data::map::MAP_FLAG_FLEXIBLE_RAID_LOCKING,
            flags2: 0,
        },
    ])));
    host.catalogs.difficulty_store =
        Some(Arc::new(DifficultyStore::from_entries([difficulty_entry(
            4,
            2,
            DifficultyFlags::empty(),
        )])));
    host.catalogs.maps.difficulty_store = Some(Arc::new(MapDifficultyStore::from_entries([
        MapDifficultyEntry {
            id: 1,
            message: String::new(),
            map_id: 631,
            difficulty_id: 4,
            lock_id: 10,
            reset_interval: 2,
            max_players: 0,
            flags: 0,
        },
    ])));
    let mgr = Arc::new(RwLock::new(mgr));
    host.core.instance_lock_mgr = Some(Arc::clone(&mgr));
    let port = Arc::new(InstanceLockPersistenceFixtureLikeCpp::new(
        InstanceLockPersistenceOutcomeLikeCpp::Committed,
    ));
    host.lifecycle
        .set_instance_lock_persistence_port_like_cpp(port.clone());

    {
        let mut cx = host.instance_lock_ops_cx();
        handle_set_saved_instance_extend_like_cpp(
            &mut cx,
            SetSavedInstanceExtend {
                map_id: 631,
                difficulty_id: 4,
                extend: true,
            },
        )
        .await;
    }

    let sent = send_rx.try_recv().unwrap();
    assert_eq!(
        u16::from_le_bytes([sent[0], sent[1]]),
        ServerOpcodes::CalendarRaidLockoutUpdated as u16
    );
    let mut pkt = WorldPacket::from_bytes(&sent[2..]);
    let server_time = pkt.read_uint32().unwrap();
    assert_eq!((server_time >> 29) & 0x03, 0x03);
    assert_eq!(pkt.read_int32().unwrap(), 631);
    assert_eq!(pkt.read_uint32().unwrap(), 4);
    let old_remaining = pkt.read_int32().unwrap();
    let new_remaining = pkt.read_int32().unwrap();
    assert!(new_remaining > old_remaining);
    assert!(
        mgr.read()
            .unwrap()
            .find_active_instance_lock_at(player_guid, &entries, now)
            .unwrap()
            .extended
    );
    assert!(matches!(
        port.plans.lock().unwrap()[0].mutations.as_slice(),
        [InstanceLockPersistenceMutationLikeCpp::UpdateCharacterLockExtension { .. }]
    ));
}

#[tokio::test]
async fn set_saved_instance_extend_current_map_is_silent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    host.core.player_guid = Some(ObjectGuid::create_player(1, 42));
    host.hub_mut()
        .set_player_map_position_like_cpp(631, Position::ZERO);

    {
        let mut cx = host.instance_lock_ops_cx();
        handle_set_saved_instance_extend_like_cpp(
            &mut cx,
            SetSavedInstanceExtend {
                map_id: 631,
                difficulty_id: 4,
                extend: true,
            },
        )
        .await;
    }

    assert!(send_rx.try_recv().is_err());
}
