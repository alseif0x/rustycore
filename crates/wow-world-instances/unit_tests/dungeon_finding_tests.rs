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
