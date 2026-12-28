// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Dungeon-finding and LFG instance-gate handler regression tests migrated
//! from `wow-world` under `#1441` T3b onto [`InstancesTestHost`].

use std::sync::Arc;

use wow_constants::ServerOpcodes;
use wow_constants::shared::DifficultyFlags;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    DifficultyEntry, DifficultyStore, MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
};
use wow_packet::WorldPacket;
use wow_social::group::{GROUP_FLAG_LFG_LIKE_CPP, GroupInfo, GroupRegistry, PendingInvites};

use crate::test_host_support::InstancesTestHost;
use crate::{
    DIFFICULTY_NORMAL_LIKE_CPP, handle_reset_instances_like_cpp, handle_set_difficulty_id_like_cpp,
};

fn set_difficulty_request(difficulty_id: u32) -> WorldPacket {
    let mut request = WorldPacket::new_empty();
    request.write_uint32(difficulty_id);
    request.reset_read();
    request
}

fn difficulty_entry(id: u32, instance_type: u8, flags: DifficultyFlags) -> DifficultyEntry {
    DifficultyEntry {
        id,
        instance_type,
        flags: flags.bits(),
        fallback_difficulty_id: 0,
        toggle_difficulty_id: 0,
    }
}

fn map_entry(id: u32, instance_type: i8) -> MapEntry {
    MapEntry {
        id,
        instance_type,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }
}

#[tokio::test]
async fn set_difficulty_id_group_lfg_is_silent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let leader = ObjectGuid::create_player(1, 100);
    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    group.group_flags |= GROUP_FLAG_LFG_LIKE_CPP;
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);

    host.core.player_guid = Some(leader);
    host.social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    host.core.directory.group_registry = Some(group_registry.clone());
    host.core.directory.pending_invites = Some(Arc::new(PendingInvites::default()));
    host.catalogs.difficulty_store =
        Some(Arc::new(DifficultyStore::from_entries([difficulty_entry(
            2,
            1,
            DifficultyFlags::CAN_SELECT,
        )])));
    host.catalogs.maps.store = Some(Arc::new(MapStore::from_entries([map_entry(
        0,
        wow_data::map::MAP_COMMON,
    )])));

    {
        let mut cx = host.instance_difficulty_cx();
        handle_set_difficulty_id_like_cpp(&mut cx, set_difficulty_request(2)).await;
    }

    assert_eq!(
        group_registry
            .get(&group_guid)
            .expect("group")
            .dungeon_difficulty_id,
        DIFFICULTY_NORMAL_LIKE_CPP
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn lfg_list_get_status_sends_removed_from_queue_like_cpp_without_lfg_state() {
    let (mut host, send_rx) = InstancesTestHost::new();

    host.dungeon_finding_cx()
        .handle_lfg_list_get_status(WorldPacket::new_empty())
        .await;

    let bytes = send_rx.try_recv().expect("LFG update status packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgUpdateStatus as u16
    );

    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
    assert_eq!(pkt.read_uint32().unwrap(), 0); // Ticket.Id
    assert_eq!(pkt.read_uint32().unwrap(), 0); // Ticket.Type
    assert_eq!(pkt.read_int64().unwrap(), 0); // Ticket.Time
    assert!(!pkt.has_bit().unwrap()); // Ticket.Unknown925
    assert_eq!(
        pkt.read_uint8().unwrap(),
        wow_packet::packets::misc::LFG_QUEUE_DUNGEON_LIKE_CPP
    );
    assert_eq!(
        pkt.read_uint8().unwrap(),
        wow_packet::packets::misc::LFG_UPDATE_TYPE_REMOVED_FROM_QUEUE_LIKE_CPP
    );
    assert_eq!(pkt.read_uint32().unwrap(), 0); // Slots.Count
    assert_eq!(pkt.read_uint8().unwrap(), 0); // RequestedRoles
    assert_eq!(pkt.read_uint32().unwrap(), 0); // SuspendedPlayers.Count
    assert_eq!(pkt.read_uint32().unwrap(), 0); // QueueMapID
    assert!(!pkt.has_bit().unwrap()); // IsParty
    assert!(pkt.has_bit().unwrap()); // NotifyUI
    assert!(!pkt.has_bit().unwrap()); // Joined
    assert!(!pkt.has_bit().unwrap()); // LfgJoined
    assert!(!pkt.has_bit().unwrap()); // Queued
    assert!(!pkt.has_bit().unwrap()); // Unused
}

#[tokio::test]
async fn request_lfg_list_blacklist_sends_empty_list_like_cpp_without_locks() {
    let (mut host, send_rx) = InstancesTestHost::new();

    host.dungeon_finding_cx()
        .handle_request_lfg_list_blacklist(WorldPacket::new_empty())
        .await;

    let bytes = send_rx.try_recv().expect("LFG blacklist packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgListUpdateBlacklist as u16
    );

    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(pkt.read_uint32().unwrap(), 0);
}

#[tokio::test]
async fn df_get_join_status_without_active_lfg_is_silent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();

    host.dungeon_finding_cx()
        .handle_df_get_join_status(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn conquest_formula_constants_is_silent_like_cpp_handle_null() {
    let (mut host, send_rx) = InstancesTestHost::new();

    host.dungeon_finding_cx()
        .handle_request_conquest_formula_constants(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn reset_instances_lfg_group_is_silent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let leader = ObjectGuid::create_player(1, 42);
    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    group.group_flags |= GROUP_FLAG_LFG_LIKE_CPP;
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);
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
        leader,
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

    host.core.player_guid = Some(leader);
    host.social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    host.core.directory.group_registry = Some(group_registry);
    host.core.directory.pending_invites = Some(Arc::new(PendingInvites::default()));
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
    let mgr = Arc::new(std::sync::RwLock::new(mgr));
    host.core.instance_lock_mgr = Some(Arc::clone(&mgr));

    {
        let mut cx = host.instance_lock_ops_cx();
        handle_reset_instances_like_cpp(&mut cx, WorldPacket::from_bytes(&[])).await;
    }

    assert!(send_rx.try_recv().is_err());
    assert!(
        mgr.read()
            .unwrap()
            .find_active_instance_lock_at(leader, &entries, now)
            .is_some()
    );
}

#[tokio::test]
async fn p2_108_df_proposal_response_creates_lfg_group_matching_active_run() {
    use wow_data::quest::QuestStore;
    use wow_data::{
        LFG_TYPE_HEROIC_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonStoreLikeCpp,
        LfgDungeonsEntry, LfgDungeonsStore,
    };
    use wow_social::group::{
        GROUP_CATEGORY_INSTANCE_LIKE_CPP, GroupLfgDbStateLikeCpp, LFG_GROUP_MAX_KICKS_LIKE_CPP,
        LFG_STATE_DUNGEON_LIKE_CPP,
    };
    use wow_social::lfg_group::GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP;

    use crate::lfg_manager::{
        GLOBAL_LFG_MANAGER, LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP,
        LFG_ROLE_LEADER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP, LfgJoinOutcomeLikeCpp,
    };

    let (actual_id, random_id) = (10_801_u32, 10_802_u32);
    let mk = |id: u32, type_id: u8, group_id: u8, map_id: i16| LfgDungeonsEntry {
        id,
        name: format!("P2108_{id}"),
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
        difficulty_id: 2,
        min_gear: 0.0,
        group_id,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 80,
        target_level_max: 80,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id: 2026,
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
    };
    let db2 = LfgDungeonsStore::from_entries([
        mk(actual_id, LFG_TYPE_HEROIC_LIKE_CPP, 108, 574),
        mk(random_id, LFG_TYPE_RANDOM_LIKE_CPP, 108, -1),
    ]);
    let map_diff = MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 108,
        message: String::new(),
        map_id: 574,
        difficulty_id: 2,
        lock_id: 0,
        reset_interval: 1,
        max_players: 5,
        flags: 0,
    }]);
    let store = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &map_diff,
        [],
        [],
        &QuestStore::default(),
    )
    .store;

    let (dps1, healer_leader, dps2, tank, dps3) = (
        ObjectGuid::create_player(1, 108_001),
        ObjectGuid::create_player(1, 108_002),
        ObjectGuid::create_player(1, 108_003),
        ObjectGuid::create_player(1, 108_004),
        ObjectGuid::create_player(1, 108_005),
    );
    let proposal_id = {
        let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|e| e.into_inner());
        let _ = mgr.join_lfg(
            dps1,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![random_id],
            100,
        );
        let _ = mgr.join_lfg(
            healer_leader,
            None,
            &[],
            LFG_ROLE_HEALER_LIKE_CPP | LFG_ROLE_LEADER_LIKE_CPP,
            vec![random_id],
            101,
        );
        let _ = mgr.join_lfg(
            dps2,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![random_id],
            102,
        );
        let _ = mgr.join_lfg(
            tank,
            None,
            &[],
            LFG_ROLE_TANK_LIKE_CPP,
            vec![random_id],
            103,
        );
        let last = mgr.join_lfg(
            dps3,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![random_id],
            104,
        );
        match last {
            LfgJoinOutcomeLikeCpp::Queued {
                matched_proposal_id: Some(id),
                ..
            } => id,
            other => panic!("expected matched proposal, got {other:?}"),
        }
    };

    let group_registry = Arc::new(GroupRegistry::new());
    let mk_response = |requester: ObjectGuid| {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&requester);
        pkt.write_uint32(1);
        pkt.write_uint32(2);
        pkt.write_int64(100);
        pkt.write_bit(false);
        pkt.flush_bits();
        pkt.write_uint64(0);
        pkt.write_uint32(proposal_id);
        pkt.write_bit(true);
        pkt.flush_bits();
        pkt.reset_read();
        pkt
    };
    let (mut host, _inst_rx, realm_rx) = InstancesTestHost::new_with_realm_send();
    host.core.directory.group_registry = Some(Arc::clone(&group_registry));
    for &guid in &[dps1, healer_leader, dps2, tank, dps3] {
        host.core.player_guid = Some(guid);
        host.dungeon_finding_cx()
            .with_lfg_dungeons(Some(&store))
            .handle_df_proposal_response(mk_response(guid))
            .await;
    }

    let run_group_guid = {
        let mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|e| e.into_inner());
        mgr.active_run_group_guid_for_player_like_cpp(tank)
            .expect("accepted proposal should start an active LFG run")
    };
    let snaps = group_registry.snapshots();
    assert_eq!(snaps.len(), 1);
    let grp = &snaps[0];
    assert_eq!(ObjectGuid::create_group(grp.group_guid), run_group_guid);
    assert_eq!(
        grp.group_flags & (GROUP_FLAG_LFG_LIKE_CPP | GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP),
        GROUP_FLAG_LFG_LIKE_CPP | GROUP_FLAG_LFG_RESTRICTED_LIKE_CPP
    );
    assert_eq!(grp.group_category, GROUP_CATEGORY_INSTANCE_LIKE_CPP);
    assert_eq!(
        grp.loot_method,
        wow_social::group_loot::LOOT_METHOD_NEED_BEFORE_GREED_LIKE_CPP
    );
    assert_eq!(grp.lfg_kicks_left_like_cpp, LFG_GROUP_MAX_KICKS_LIKE_CPP);
    assert_eq!(grp.dungeon_difficulty_id, 2);
    assert_eq!(
        grp.lfg_db_state,
        Some(GroupLfgDbStateLikeCpp {
            dungeon_id: store.get(actual_id).unwrap().entry_like_cpp(),
            state: Some(LFG_STATE_DUNGEON_LIKE_CPP),
        })
    );
    // Leader (or tank if role strip clears leader) -> tank -> healer -> dps ordering.
    assert!(grp.members.contains(&tank) && grp.members.contains(&healer_leader));
    assert_eq!(grp.members.len(), 5);
    // 4 partial-accept `LfgProposalUpdate` packets + on 5th accept:
    // `LfgProposalUpdate(Success)` + `LfgUpdateStatus(GROUP_FOUND)` +
    // `LfgUpdateStatus(REMOVED_FROM_QUEUE, party=true/false)` (`LFGMgr.cpp:1082-1117`).
    let opcodes: Vec<u16> = realm_rx
        .try_iter()
        .map(|raw| u16::from_le_bytes([raw[0], raw[1]]))
        .collect();
    assert_eq!(
        opcodes,
        vec![
            ServerOpcodes::LfgProposalUpdate as u16,
            ServerOpcodes::LfgProposalUpdate as u16,
            ServerOpcodes::LfgProposalUpdate as u16,
            ServerOpcodes::LfgProposalUpdate as u16,
            ServerOpcodes::LfgProposalUpdate as u16,
            ServerOpcodes::LfgUpdateStatus as u16,
            ServerOpcodes::LfgUpdateStatus as u16,
            ServerOpcodes::LfgUpdateStatus as u16,
        ]
    );

    let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|e| e.into_inner());
    let _ = mgr.claim_dungeon_run_reward_like_cpp(run_group_guid);
    for guid in [dps1, healer_leader, dps2, tank, dps3] {
        let _ = mgr.leave_lfg(guid);
    }
}

#[tokio::test]
async fn p2_110_df_proposal_response_syncs_group_state_cooldown_and_party_updates() {
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;
    use wow_data::quest::QuestStore;
    use wow_data::{
        LFG_TYPE_HEROIC_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonStoreLikeCpp,
        LfgDungeonsEntry, LfgDungeonsStore,
    };
    use wow_entities::{MapObjectRecord, Player};
    use wow_map::MapManager;
    use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
    use wow_world_core::session::directory::{
        PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
        PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
    };
    use wow_world_core::session::mailbox::{DurableCreatureRuntimeCommandsLikeCpp, SessionCommand};

    use crate::lfg_manager::{
        GLOBAL_LFG_MANAGER, LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP,
        LFG_ROLE_LEADER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP, LfgJoinOutcomeLikeCpp,
    };
    use crate::lfg_rewards::LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP;

    let (actual_id, random_id) = (11_001_u32, 11_002_u32);
    let mk = |id: u32, type_id: u8, group_id: u8, map_id: i16| LfgDungeonsEntry {
        id,
        name: format!("P2110_{id}"),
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
        difficulty_id: 2,
        min_gear: 0.0,
        group_id,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 80,
        target_level_max: 80,
        random_id: 0,
        scenario_id: 0,
        final_encounter_id: 2026,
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
    };
    let db2 = LfgDungeonsStore::from_entries([
        mk(actual_id, LFG_TYPE_HEROIC_LIKE_CPP, 110, 574),
        mk(random_id, LFG_TYPE_RANDOM_LIKE_CPP, 110, -1),
    ]);
    let map_diff = MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 110,
        message: String::new(),
        map_id: 574,
        difficulty_id: 2,
        lock_id: 0,
        reset_interval: 1,
        max_players: 5,
        flags: 0,
    }]);
    let store = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &map_diff,
        [],
        [],
        &QuestStore::default(),
    )
    .store;

    let (dps1, healer, dps2, tank, dps3, outsider, keeper_a, keeper_b) = (
        ObjectGuid::create_player(1, 110_001),
        ObjectGuid::create_player(1, 110_002),
        ObjectGuid::create_player(1, 110_003),
        ObjectGuid::create_player(1, 110_004),
        ObjectGuid::create_player(1, 110_005),
        ObjectGuid::create_player(1, 110_006),
        ObjectGuid::create_player(1, 110_007),
        ObjectGuid::create_player(1, 110_008),
    );
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let player_registry = Arc::new(PlayerRegistry::new());
    player_registry.bind_canonical_map_manager(Arc::clone(&manager));
    let reg_player = |guid: ObjectGuid, name: &str| {
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(0, 0);
            let mut p = Player::new(Some(1), false);
            p.unit_mut().world_mut().object_mut().create(guid);
            p.unit_mut().world_mut().set_map(0, 0).unwrap();
            p.unit_mut().world_mut().set_active(true);
            map.map_mut()
                .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
                .unwrap();
            mgr.adopt_active_player_like_cpp(guid).unwrap()
        };
        let (send_tx, send_rx) = flume::unbounded();
        let (realm_tx, _realm_rx) = flume::unbounded();
        let (cmd_tx, cmd_rx) = flume::unbounded();
        player_registry.register_or_replace(
            guid,
            PlayerSessionRegistrationLikeCpp {
                identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                    name,
                    guid.counter() as u32,
                    0,
                    0,
                    1,
                    1,
                    0,
                    2,
                    "enUS",
                    Some(handle),
                ),
                placement: PlayerDirectoryPlacementLikeCpp {
                    map_id: 0,
                    instance_id: 0,
                    position: Position::ZERO,
                    is_in_world: true,
                    level: 80,
                    is_alive: true,
                },
                active_loot_rolls: Vec::new(),
                send_tx,
                realm_send_tx: realm_tx,
                command_tx: cmd_tx,
                session_phase_tx: detached_session_phase_rail_like_cpp(),
                durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                    DurableCreatureRuntimeCommandsLikeCpp::default(),
                )),
                client_visible_guids_like_cpp: Default::default(),
                client_visible_transports_like_cpp: Default::default(),
                advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
                visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
            },
            Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
        );
        (handle, cmd_rx, send_rx)
    };
    let (dps1_h, dps1_cmds, dps1_send_rx) = reg_player(dps1, "Dps1");
    let (_heal_h, _heal_cmds, _) = reg_player(healer, "Healer");
    let (_dps2_h, _dps2_cmds, _) = reg_player(dps2, "Dps2");
    // Leave `tank` unregistered in `PlayerRegistry` to verify `#743` reconciliation mark.
    let (dps3_h, dps3_cmds, _) = reg_player(dps3, "Dps3");
    let (_out_h, outsider_cmds, _) = reg_player(outsider, "Outsider");
    let (_ka_h, keeper_a_cmds, _) = reg_player(keeper_a, "KeeperA");
    let (_kb_h, keeper_b_cmds, _) = reg_player(keeper_b, "KeeperB");

    let group_registry = Arc::new(GroupRegistry::new());
    let mut old_duo = GroupInfo::new(dps1);
    old_duo.add_member(outsider);
    let old_duo_id = old_duo.group_guid;
    group_registry.register_group_like_cpp(old_duo_id, old_duo);

    let mut old_trio = GroupInfo::new(dps2);
    old_trio.add_member(keeper_a);
    old_trio.add_member(keeper_b);
    let old_trio_id = old_trio.group_guid;
    group_registry.register_group_like_cpp(old_trio_id, old_trio);

    let proposal_id = {
        let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|e| e.into_inner());
        let _ = mgr.join_lfg(
            dps1,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![random_id],
            100,
        );
        let _ = mgr.join_lfg(
            healer,
            None,
            &[],
            LFG_ROLE_HEALER_LIKE_CPP | LFG_ROLE_LEADER_LIKE_CPP,
            vec![random_id],
            101,
        );
        let _ = mgr.join_lfg(
            dps2,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![random_id],
            102,
        );
        let _ = mgr.join_lfg(
            tank,
            None,
            &[],
            LFG_ROLE_TANK_LIKE_CPP,
            vec![random_id],
            103,
        );
        let last = mgr.join_lfg(
            dps3,
            None,
            &[],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![random_id],
            104,
        );
        match last {
            LfgJoinOutcomeLikeCpp::Queued {
                matched_proposal_id: Some(id),
                ..
            } => id,
            other => panic!("expected matched proposal, got {other:?}"),
        }
    };

    let mk_response = |requester: ObjectGuid| {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&requester);
        pkt.write_uint32(1);
        pkt.write_uint32(2);
        pkt.write_int64(100);
        pkt.write_bit(false);
        pkt.flush_bits();
        pkt.write_uint64(0);
        pkt.write_uint32(proposal_id);
        pkt.write_bit(true);
        pkt.flush_bits();
        pkt.reset_read();
        pkt
    };
    struct RecordingGroupPersistencePort {
        requests: Arc<Mutex<Vec<wow_persistence::RepresentedGroupPersistenceRequestLikeCpp>>>,
    }
    impl wow_persistence::RepresentedGroupPersistencePortLikeCpp for RecordingGroupPersistencePort {
        fn persist_group_commands_like_cpp(
            &self,
            request: wow_persistence::RepresentedGroupPersistenceRequestLikeCpp,
        ) -> wow_persistence::PersistenceFutureLikeCpp<
            '_,
            wow_persistence::RepresentedGroupPersistenceOutcomeLikeCpp,
        > {
            let count = request.commands.len();
            self.requests.lock().unwrap().push(request);
            Box::pin(async move {
                wow_persistence::RepresentedGroupPersistenceOutcomeLikeCpp::Applied {
                    command_count: count,
                }
            })
        }
    }
    let recorded_persistence = Arc::new(Mutex::new(Vec::new()));
    let (mut host, inst_rx, _realm_rx) = InstancesTestHost::new_with_realm_send();
    host.lifecycle
        .set_represented_group_persistence_port_like_cpp(Arc::new(RecordingGroupPersistencePort {
            requests: Arc::clone(&recorded_persistence),
        }));
    host.core.canonical_map_manager = Some(Arc::clone(&manager));
    host.core.player_registry = Some(Arc::clone(&player_registry));
    host.core.directory.group_registry = Some(Arc::clone(&group_registry));
    for &(guid, handle) in &[
        (dps1, Some(dps1_h)),
        (healer, None),
        (dps2, None),
        (tank, None),
        (dps3, Some(dps3_h)),
    ] {
        host.core.player_guid = Some(guid);
        host.core.player_handle_like_cpp = handle;
        host.dungeon_finding_cx()
            .with_lfg_dungeons(Some(&store))
            .handle_df_proposal_response(mk_response(guid))
            .await;
    }

    let run_group_guid = {
        let mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|e| e.into_inner());
        mgr.active_run_group_guid_for_player_like_cpp(dps3).unwrap()
    };
    let lfg_group_id = run_group_guid.counter() as u64;
    // 1. Local responder's canonical `PlayerGroupState` & `LFG_SPELL_DUNGEON_COOLDOWN` (`71328`)
    //    plus remote online member's cooldown aura are immediately applied.
    {
        let mgr = manager.lock().unwrap();
        mgr.with_player_like_cpp(dps3_h, |p| {
            let g = p
                .gameplay_state()
                .group
                .as_ref()
                .expect("local PlayerGroupState synced");
            assert_eq!(g.group_guid, run_group_guid);
            let auras = &p.unit().subsystems().auras;
            assert!(auras.has_aura_spell_like_cpp(LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP));
            assert!(
                auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP as i32)
            );
        })
        .unwrap();
        mgr.with_player_like_cpp(dps1_h, |p| {
            let auras = &p.unit().subsystems().auras;
            assert!(auras.has_aura_spell_like_cpp(LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP));
            assert!(
                auras
                    .runtime_applications_like_cpp()
                    .values()
                    .any(|a| a.spell_id == LFG_SPELL_DUNGEON_COOLDOWN_LIKE_CPP as i32)
            );
        })
        .unwrap();
    }
    // Both local responder (`inst_rx`) and remote member (`dps1_send_rx`) receive visible `AuraUpdate`.
    let local_pkts: Vec<u16> = inst_rx
        .try_iter()
        .map(|raw| u16::from_le_bytes([raw[0], raw[1]]))
        .collect();
    assert!(local_pkts.contains(&(ServerOpcodes::AuraUpdate as u16)));
    let remote_pkts: Vec<u16> = dps1_send_rx
        .try_iter()
        .map(|raw| u16::from_le_bytes([raw[0], raw[1]]))
        .collect();
    assert!(remote_pkts.contains(&(ServerOpcodes::AuraUpdate as u16)));
    // Persistence: Sequential prior-group + new LFG group/members, followed by Atomic `_SaveToDB`.
    {
        use wow_persistence::{
            RepresentedGroupPersistenceCommandLikeCpp as Cmd,
            RepresentedGroupPersistenceModeLikeCpp as Mode,
        };
        let reqs = recorded_persistence.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert_eq!(reqs[0].mode, Mode::Sequential);
        assert!(
            reqs[0]
                .commands
                .iter()
                .any(|c| matches!(c, Cmd::DeleteGroup { .. }))
        );
        assert!(
            reqs[0]
                .commands
                .iter()
                .any(|c| matches!(c, Cmd::UpdateLeader { .. }))
        );
        assert!(
            reqs[0]
                .commands
                .iter()
                .any(|c| matches!(c, Cmd::InsertGroup { .. }))
        );
        assert_eq!(
            reqs[0]
                .commands
                .iter()
                .filter(|c| matches!(c, Cmd::InsertMember { .. }))
                .count(),
            5
        );
        assert_eq!(reqs[1].mode, Mode::Atomic);
        assert!(matches!(
            reqs[1].commands.as_slice(),
            [Cmd::DeleteLfgData { db_store_id: d1 }, Cmd::InsertLfgData { db_store_id: d2, dungeon, state: 5 }]
                if d1 == d2 && *dungeon == store.get(actual_id).unwrap().entry_like_cpp()
        ));
    }
    // 2. Disbanded duo's outsider receives `ApplyGroupRemovalLikeCpp` (`send_group_destroyed: true`).
    let out_cmds: Vec<_> = outsider_cmds.try_iter().collect();
    assert!(matches!(
        out_cmds.as_slice(),
        [SessionCommand::ApplyGroupRemovalLikeCpp(cmd)]
            if cmd.group_guid == old_duo_id && cmd.send_group_destroyed
    ));
    // 3. Surviving trio members receive `SendPartyUpdateLikeCpp` for `old_trio_id`.
    for rx in [&keeper_a_cmds, &keeper_b_cmds] {
        let cmds: Vec<_> = rx.try_iter().collect();
        assert!(matches!(
            cmds.as_slice(),
            [SessionCommand::SendPartyUpdateLikeCpp(cmd)] if cmd.party_update.party_guid == old_trio_id
        ));
    }
    // 4. Remote LFG member receives `ApplyGroupJoinLikeCpp` strictly before `SendPartyUpdateLikeCpp`.
    let dps1_vec: Vec<_> = dps1_cmds.try_iter().collect();
    assert!(matches!(
        dps1_vec.as_slice(),
        [
            SessionCommand::ApplyGroupJoinLikeCpp(join),
            SessionCommand::SendPartyUpdateLikeCpp(upd),
        ] if join.group_guid == lfg_group_id && upd.party_update.party_guid == lfg_group_id
    ));
    // 5. Local responder receives `SendPartyUpdateLikeCpp` without redundant `ApplyGroupJoinLikeCpp`.
    let dps3_vec: Vec<_> = dps3_cmds.try_iter().collect();
    assert!(matches!(
        dps3_vec.as_slice(),
        [SessionCommand::SendPartyUpdateLikeCpp(upd)] if upd.party_update.party_guid == lfg_group_id
    ));
    // 6. Unregistered member (`tank`) is marked for `#743` reconciliation.
    assert!(player_registry.group_state_reconciliation_pending_like_cpp(tank));

    let mut mgr = GLOBAL_LFG_MANAGER.lock().unwrap_or_else(|e| e.into_inner());
    let _ = mgr.claim_dungeon_run_reward_like_cpp(run_group_guid);
    for guid in [dps1, healer, dps2, tank, dps3] {
        let _ = mgr.leave_lfg(guid);
    }
}

#[tokio::test]
async fn p2_113_handle_df_teleport_enforces_cpp_teleport_error_gates() {
    use std::sync::{Arc, Mutex};
    use wow_constants::ServerOpcodes;
    use wow_constants::movement::MovementFlag;
    use wow_core::{ObjectGuid, Position};
    use wow_data::{
        LfgDungeonStoreLikeCpp, LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry,
        MapDifficultyStore,
    };
    use wow_entities::{AppliedAuraRef, Player};
    use wow_map::{MapKey, MapManager};
    use wow_packet::WorldPacket;
    use wow_social::group::GroupRegistry;

    let dungeon_map_id: u32 = 574;
    let db2 = LfgDungeonsStore::from_entries([LfgDungeonsEntry {
        id: 242,
        name: "Utgarde Keep".into(),
        description: String::new(),
        min_level: 70,
        max_level: 80,
        type_id: 1,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id: dungeon_map_id as i16,
        difficulty_id: 1,
        min_gear: 0.0,
        group_id: 1,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 70,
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
    }]);
    let map_diff = MapDifficultyStore::from_entries([MapDifficultyEntry {
        id: 1,
        message: String::new(),
        map_id: dungeon_map_id,
        difficulty_id: 1,
        lock_id: 0,
        reset_interval: 0,
        max_players: 5,
        flags: 0,
    }]);
    let store = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &map_diff,
        [],
        [],
        &wow_data::quest::QuestStore::default(),
    )
    .store;

    let pguid = ObjectGuid::create_player(1, 91_301);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut p = Box::new(Player::new(Some(1), false));
        p.unit_mut().world_mut().object_mut().create(pguid);
        p.unit_mut().set_max_health(100);
        p.unit_mut().set_health(100);
        let h = mgr.install_detached_player_like_cpp(p).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::ZERO)
            .unwrap();
        h
    };
    let group_registry = Arc::new(GroupRegistry::new());
    let (mut host, _inst_rx, realm_rx) = InstancesTestHost::new_with_realm_send();
    host.core.canonical_map_manager = Some(Arc::clone(&manager));
    host.core.player_guid = Some(pguid);
    host.core.player_handle_like_cpp = Some(handle);
    host.core.directory.group_registry = Some(Arc::clone(&group_registry));

    let mk_tp = |out: bool| {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_bit(out);
        pkt.flush_bits();
        pkt.reset_read();
        pkt
    };
    let recv_denied = |rx: &flume::Receiver<Vec<u8>>| -> Option<u32> {
        let raw = rx.try_recv().ok()?;
        assert_eq!(
            u16::from_le_bytes([raw[0], raw[1]]),
            ServerOpcodes::LfgTeleportDenied as u16
        );
        let mut p = WorldPacket::from_bytes(&raw[2..]);
        Some(p.read_bits(4).unwrap())
    };

    // 1. Not in LFG group -> NO_RETURN_LOCATION (6).
    host.dungeon_finding_cx()
        .with_lfg_dungeons(Some(&store))
        .handle_df_teleport(mk_tp(false))
        .await;
    assert_eq!(recv_denied(&realm_rx), Some(6));

    // Register player in an LFG group for dungeon 242 (map 574).
    let entry = store.get(242).unwrap().entry_like_cpp();
    let _ = group_registry.make_or_update_lfg_group_like_cpp(91_399, &[(pguid, 0x08)], 1, entry);

    // 2. Dead -> DEAD (1).
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut()
                .set_death_state(wow_constants::DeathState::Dead)
        });
    host.dungeon_finding_cx()
        .with_lfg_dungeons(Some(&store))
        .handle_df_teleport(mk_tp(false))
        .await;
    assert_eq!(recv_denied(&realm_rx), Some(1));
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut()
                .set_death_state(wow_constants::DeathState::Alive)
        });

    // 3. Falling -> FALLING (2).
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut()
                .set_movement_flags_like_cpp(MovementFlag::FALLING);
        });
    host.dungeon_finding_cx()
        .with_lfg_dungeons(Some(&store))
        .handle_df_teleport(mk_tp(false))
        .await;
    assert_eq!(recv_denied(&realm_rx), Some(2));
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut()
                .set_movement_flags_like_cpp(MovementFlag::empty());
        });

    // 4. Vehicle -> ON_TRANSPORT (3).
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut()
                .subsystems_mut()
                .vehicle
                .enter_vehicle(ObjectGuid::create_creature_like_cpp(1, 0, 1, 1), Some(0));
        });
    host.dungeon_finding_cx()
        .with_lfg_dungeons(Some(&store))
        .handle_df_teleport(mk_tp(false))
        .await;
    assert_eq!(recv_denied(&realm_rx), Some(3));
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().subsystems_mut().vehicle.exit_vehicle();
        });

    // 5. Charmed -> IMMUNE_TO_SUMMONS (8).
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().subsystems_mut().control.charmed_guid =
                Some(ObjectGuid::create_player(1, 999));
        });
    host.dungeon_finding_cx()
        .with_lfg_dungeons(Some(&store))
        .handle_df_teleport(mk_tp(false))
        .await;
    assert_eq!(recv_denied(&realm_rx), Some(8));
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().subsystems_mut().control.charmed_guid = None;
        });

    // 6. GM Freeze aura (9454) -> NO_RETURN_LOCATION (6).
    let freeze = AppliedAuraRef::new(9454, pguid, 0, 1);
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().subsystems_mut().auras.add_applied(freeze);
        });
    host.dungeon_finding_cx()
        .with_lfg_dungeons(Some(&store))
        .handle_df_teleport(mk_tp(false))
        .await;
    assert_eq!(recv_denied(&realm_rx), Some(6));
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.unit_mut().subsystems_mut().auras.remove_applied(freeze);
        });

    // 7. Teleporting out while NOT on dungeon map -> silent no-op per C++ `LFGMgr.cpp:1373-1381`.
    host.dungeon_finding_cx()
        .with_lfg_dungeons(Some(&store))
        .handle_df_teleport(mk_tp(true))
        .await;
    assert_eq!(recv_denied(&realm_rx), None);

    // 8. Clean state teleporting IN -> no denial emitted.
    host.dungeon_finding_cx()
        .with_lfg_dungeons(Some(&store))
        .handle_df_teleport(mk_tp(false))
        .await;
    assert_eq!(recv_denied(&realm_rx), None);
}
