// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Battleground and PvP handler regression tests migrated from `wow-world`
//! under `#1441` T3b onto [`InstancesTestHost`].

use std::sync::Arc;

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;
use wow_data::{
    BATTLEGROUND_AA_LIKE_CPP, BATTLEMASTER_LIST_FLAG_INTERNAL_ONLY_LIKE_CPP, BattlemasterListEntry,
    BattlemasterListStore, DISABLE_TYPE_BATTLEGROUND, DisableDbRowLikeCpp, DisableMgrLikeCpp,
    DisableMgrRefsLikeCpp, MAP_ARENA_LIKE_CPP, MAP_BATTLEGROUND_LIKE_CPP,
};
use wow_packet::WorldPacket;
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world_core::session::{
    RepresentedBattlefieldListLikeCpp, RepresentedBattlegroundQueueTypeIdLikeCpp,
    RepresentedBattlemasterJoinArenaLikeCpp, RepresentedBattlemasterJoinLikeCpp,
};

use crate::test_host_support::InstancesTestHost;

fn battleground_queue_id_like_cpp(
    battlemaster_list_id: u16,
    queue_type: u8,
    rated: bool,
    team_size: u8,
) -> u64 {
    u64::from(battlemaster_list_id)
        | (u64::from(queue_type & 0x0F) << 16)
        | (u64::from(u8::from(rated)) << 20)
        | (u64::from(team_size & 0x3F) << 24)
        | 0x1F10_0000_0000_0000
}

fn battlemaster_entry_like_cpp(id: u32, instance_type: i8, flags: i8) -> BattlemasterListEntry {
    BattlemasterListEntry {
        id,
        instance_type,
        holiday_world_state: 0,
        flags,
    }
}

fn battlefield_list_packet(list_id: i32) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(list_id);
    pkt.reset_read();
    pkt
}

fn battlemaster_join_packet(queue_id: u64, roles: u8, blacklist_map: [i32; 2]) -> WorldPacket {
    // 3.4.3.54261 CMSG_BATTLEMASTER_JOIN (0x3520).
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint64(queue_id);
    pkt.write_uint8(roles);
    pkt.write_int32(blacklist_map[0]);
    pkt.write_int32(blacklist_map[1]);
    pkt.write_packed_guid(&ObjectGuid::EMPTY);
    pkt.write_int32(0);
    pkt.write_int32(0);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn battlemaster_join_arena_packet(team_size_index: u8, roles: u8) -> WorldPacket {
    // 3.4.3.54261 CMSG_BATTLEMASTER_JOIN_ARENA (0x3521).
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&ObjectGuid::EMPTY);
    pkt.write_uint8(team_size_index);
    pkt.write_uint8(roles);
    pkt.reset_read();
    pkt
}

fn battlefield_port_packet(
    requester_guid: ObjectGuid,
    slot: u32,
    ride_type: u32,
    time: i64,
    unknown925: bool,
    accepted_invite: bool,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&requester_guid);
    pkt.write_uint32(slot);
    pkt.write_uint32(ride_type);
    pkt.write_int64(time);
    pkt.write_bit(unknown925);
    pkt.flush_bits();
    pkt.write_bit(accepted_invite);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

#[tokio::test]
async fn request_rated_pvp_info_sends_empty_cpp_default_packet_to_realm() {
    let (mut host, instance_rx, realm_rx) = InstancesTestHost::new_with_realm_send();

    host.battleground_cx()
        .handle_request_rated_pvp_info(WorldPacket::new_empty())
        .await;

    assert!(instance_rx.try_recv().is_err());
    let bytes = realm_rx.try_recv().expect("rated pvp info packet");
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::RatedPvpInfo as u16
    );
    assert_eq!(
        bytes.len(),
        2 + wow_packet::packets::misc::RATED_PVP_BRACKET_COUNT_LIKE_CPP * (19 * 4 + 1)
    );
}

#[tokio::test]
async fn request_pvp_rewards_is_silent_like_cpp_commented_send() {
    let (mut host, send_rx) = InstancesTestHost::new();

    host.battleground_cx()
        .handle_request_pvp_rewards(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn request_battlefield_status_without_queues_is_silent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();

    host.battleground_cx()
        .handle_request_battlefield_status(WorldPacket::new_empty())
        .await;

    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlefield_list_invalid_or_missing_store_is_silent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let empty_store = BattlemasterListStore::default();

    host.battleground_cx()
        .handle_battlefield_list(&empty_store, battlefield_list_packet(3))
        .await;

    assert!(
        host.fixtures
            .battleground
            .represented_battlefield_lists_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    let store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        3,
        MAP_BATTLEGROUND_LIKE_CPP,
        0,
    )]);
    host.battleground_cx()
        .handle_battlefield_list(&store, battlefield_list_packet(-1))
        .await;

    assert!(
        host.fixtures
            .battleground
            .represented_battlefield_lists_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlefield_list_records_represented_list_intent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        3,
        MAP_BATTLEGROUND_LIKE_CPP,
        0,
    )]);

    host.battleground_cx()
        .handle_battlefield_list(&store, battlefield_list_packet(3))
        .await;

    assert_eq!(
        host.fixtures
            .battleground
            .represented_battlefield_lists_like_cpp(),
        &[RepresentedBattlefieldListLikeCpp { list_id: 3 }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_empty_missing_or_invalid_queue_is_silent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let valid_queue_id = battleground_queue_id_like_cpp(3, 0, false, 0);
    let empty_store = BattlemasterListStore::default();

    host.battleground_cx()
        .handle_battlemaster_join(&empty_store, WorldPacket::new_empty())
        .await;
    host.battleground_cx()
        .handle_battlemaster_join(&empty_store, battlemaster_join_packet(0, 0x07, [10, -1]))
        .await;
    assert!(
        host.fixtures
            .battleground
            .represented_battlemaster_joins_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    host.battleground_cx()
        .handle_battlemaster_join(
            &empty_store,
            battlemaster_join_packet(valid_queue_id, 0x07, [10, -1]),
        )
        .await;
    assert!(
        host.fixtures
            .battleground
            .represented_battlemaster_joins_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    let store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        3,
        MAP_BATTLEGROUND_LIKE_CPP,
        0,
    )]);
    let invalid_battleground_team_size = battleground_queue_id_like_cpp(3, 0, false, 2);
    host.battleground_cx()
        .handle_battlemaster_join(
            &store,
            battlemaster_join_packet(invalid_battleground_team_size, 0x07, [10, -1]),
        )
        .await;

    assert!(
        host.fixtures
            .battleground
            .represented_battlemaster_joins_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_internal_disabled_or_already_in_bg_is_silent_like_cpp() {
    let (mut internal_host, internal_rx) = InstancesTestHost::new();
    let valid_queue_id = battleground_queue_id_like_cpp(3, 0, false, 0);
    let internal_store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        3,
        MAP_BATTLEGROUND_LIKE_CPP,
        BATTLEMASTER_LIST_FLAG_INTERNAL_ONLY_LIKE_CPP,
    )]);
    internal_host
        .battleground_cx()
        .handle_battlemaster_join(
            &internal_store,
            battlemaster_join_packet(valid_queue_id, 0x07, [10, -1]),
        )
        .await;
    assert!(
        internal_host
            .fixtures
            .battleground
            .represented_battlemaster_joins_like_cpp()
            .is_empty()
    );
    assert!(internal_rx.try_recv().is_err());

    let (disable_mgr, report) = DisableMgrLikeCpp::from_rows_like_cpp(
        [DisableDbRowLikeCpp {
            source_type: DISABLE_TYPE_BATTLEGROUND,
            entry: 3,
            flags: 0,
            params_0: String::new(),
            params_1: String::new(),
        }],
        DisableMgrRefsLikeCpp::default(),
    );
    assert_eq!(report.loaded_count, 1);
    let store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        3,
        MAP_BATTLEGROUND_LIKE_CPP,
        0,
    )]);
    let (mut disabled_host, disabled_rx) = InstancesTestHost::new();
    disabled_host.catalogs.disable_mgr = Some(Arc::new(disable_mgr));
    disabled_host
        .battleground_cx()
        .handle_battlemaster_join(
            &store,
            battlemaster_join_packet(valid_queue_id, 0x07, [10, -1]),
        )
        .await;
    assert!(
        disabled_host
            .fixtures
            .battleground
            .represented_battlemaster_joins_like_cpp()
            .is_empty()
    );
    assert!(disabled_rx.try_recv().is_err());

    let (mut in_bg_host, in_bg_rx) = InstancesTestHost::new();
    in_bg_host
        .hub_mut()
        .set_player_battleground_type_id_like_cpp(3);
    in_bg_host
        .battleground_cx()
        .handle_battlemaster_join(
            &store,
            battlemaster_join_packet(valid_queue_id, 0x07, [10, -1]),
        )
        .await;
    assert!(
        in_bg_host
            .fixtures
            .battleground
            .represented_battlemaster_joins_like_cpp()
            .is_empty()
    );
    assert!(in_bg_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_records_represented_queue_intent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let packed_queue_id = battleground_queue_id_like_cpp(3, 0, false, 0);
    let store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        3,
        MAP_BATTLEGROUND_LIKE_CPP,
        0,
    )]);

    host.battleground_cx()
        .handle_battlemaster_join(
            &store,
            battlemaster_join_packet(packed_queue_id, 0x07, [10, -1]),
        )
        .await;

    assert_eq!(
        host.fixtures
            .battleground
            .represented_battlemaster_joins_like_cpp(),
        &[RepresentedBattlemasterJoinLikeCpp {
            packed_queue_id,
            queue_type_id: RepresentedBattlegroundQueueTypeIdLikeCpp {
                battlemaster_list_id: 3,
                queue_type: 0,
                rated: false,
                team_size: 0,
            },
            roles: 0x07,
            blacklist_map: [10, -1],
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_arena_missing_disabled_or_invalid_gates_are_silent_like_cpp() {
    let empty_store = BattlemasterListStore::default();
    let (mut missing_template_host, missing_rx) = InstancesTestHost::new();
    missing_template_host
        .battleground_cx()
        .handle_battlemaster_join_arena(&empty_store, battlemaster_join_arena_packet(1, 0x07))
        .await;
    assert!(
        missing_template_host
            .fixtures
            .battleground
            .represented_battlemaster_join_arenas_like_cpp()
            .is_empty()
    );
    assert!(missing_rx.try_recv().is_err());

    let arena_store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        BATTLEGROUND_AA_LIKE_CPP,
        MAP_ARENA_LIKE_CPP,
        0,
    )]);
    let (mut invalid_slot_host, invalid_slot_rx) = InstancesTestHost::new();
    invalid_slot_host
        .battleground_cx()
        .handle_battlemaster_join_arena(&arena_store, battlemaster_join_arena_packet(3, 0x07))
        .await;
    assert!(
        invalid_slot_host
            .fixtures
            .battleground
            .represented_battlemaster_join_arenas_like_cpp()
            .is_empty()
    );
    assert!(invalid_slot_rx.try_recv().is_err());

    let (disable_mgr, report) = DisableMgrLikeCpp::from_rows_like_cpp(
        [DisableDbRowLikeCpp {
            source_type: DISABLE_TYPE_BATTLEGROUND,
            entry: BATTLEGROUND_AA_LIKE_CPP,
            flags: 0,
            params_0: String::new(),
            params_1: String::new(),
        }],
        DisableMgrRefsLikeCpp::default(),
    );
    assert_eq!(report.loaded_count, 1);
    let (mut disabled_host, disabled_rx) = InstancesTestHost::new();
    disabled_host.catalogs.disable_mgr = Some(Arc::new(disable_mgr));
    disabled_host
        .battleground_cx()
        .handle_battlemaster_join_arena(&arena_store, battlemaster_join_arena_packet(1, 0x07))
        .await;
    assert!(
        disabled_host
            .fixtures
            .battleground
            .represented_battlemaster_join_arenas_like_cpp()
            .is_empty()
    );
    assert!(disabled_rx.try_recv().is_err());

    let (mut in_bg_host, in_bg_rx) = InstancesTestHost::new();
    in_bg_host
        .hub_mut()
        .set_player_battleground_type_id_like_cpp(BATTLEGROUND_AA_LIKE_CPP);
    in_bg_host
        .battleground_cx()
        .handle_battlemaster_join_arena(&arena_store, battlemaster_join_arena_packet(1, 0x07))
        .await;
    assert!(
        in_bg_host
            .fixtures
            .battleground
            .represented_battlemaster_join_arenas_like_cpp()
            .is_empty()
    );
    assert!(in_bg_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_arena_requires_group_leader_like_cpp() {
    let player = ObjectGuid::create_player(1, 42);
    let leader = ObjectGuid::create_player(1, 99);
    let group_registry = Arc::new(GroupRegistry::default());
    let mut group = GroupInfo::new(leader);
    let group_guid = group.group_guid;
    group.members.push(player);
    group_registry.register_group_like_cpp(group_guid, group);

    let (mut host, send_rx) = InstancesTestHost::new();
    host.core.player_guid = Some(player);
    host.social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    host.core.directory.group_registry = Some(group_registry);
    host.core.directory.pending_invites = Some(Arc::new(PendingInvites::default()));
    let arena_store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        BATTLEGROUND_AA_LIKE_CPP,
        MAP_ARENA_LIKE_CPP,
        0,
    )]);

    host.battleground_cx()
        .handle_battlemaster_join_arena(&arena_store, battlemaster_join_arena_packet(1, 0x07))
        .await;

    assert!(
        host.fixtures
            .battleground
            .represented_battlemaster_join_arenas_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlemaster_join_arena_records_represented_rated_queue_intent_like_cpp() {
    let player = ObjectGuid::create_player(1, 42);
    let group_registry = Arc::new(GroupRegistry::default());
    let group = GroupInfo::new(player);
    let group_guid = group.group_guid;
    group_registry.register_group_like_cpp(group_guid, group);

    let (mut host, send_rx) = InstancesTestHost::new();
    host.core.player_guid = Some(player);
    host.social
        .set_group_guid_for_test_like_cpp(Some(group_guid));
    host.core.directory.group_registry = Some(group_registry);
    host.core.directory.pending_invites = Some(Arc::new(PendingInvites::default()));
    let arena_store = BattlemasterListStore::from_entries([battlemaster_entry_like_cpp(
        BATTLEGROUND_AA_LIKE_CPP,
        MAP_ARENA_LIKE_CPP,
        0,
    )]);

    host.battleground_cx()
        .handle_battlemaster_join_arena(&arena_store, battlemaster_join_arena_packet(1, 0x07))
        .await;

    assert_eq!(
        host.fixtures
            .battleground
            .represented_battlemaster_join_arenas_like_cpp(),
        &[RepresentedBattlemasterJoinArenaLikeCpp {
            team_size_index: 1,
            roles: 0x07,
            arena_type: 3,
            group_guid,
            queue_type_id: RepresentedBattlegroundQueueTypeIdLikeCpp {
                battlemaster_list_id: BATTLEGROUND_AA_LIKE_CPP as u16,
                queue_type: 1,
                rated: true,
                team_size: 3,
            },
        }]
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlefield_port_not_queued_invalid_slot_or_missing_invite_is_silent_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let requester = ObjectGuid::create_player(1, 42);
    let queue_type_id = RepresentedBattlegroundQueueTypeIdLikeCpp {
        battlemaster_list_id: 3,
        queue_type: 0,
        rated: false,
        team_size: 0,
    };

    host.battleground_cx()
        .handle_battlefield_port(battlefield_port_packet(requester, 1, 2, 1_234, false, true))
        .await;
    assert!(
        host.fixtures
            .battleground
            .represented_battlefield_ports_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    host.hub_mut()
        .add_represented_battleground_queue_slot_like_cpp(1, queue_type_id, 0);
    host.battleground_cx()
        .handle_battlefield_port(battlefield_port_packet(requester, 2, 2, 1_234, false, true))
        .await;
    assert!(
        host.fixtures
            .battleground
            .represented_battlefield_ports_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());

    host.battleground_cx()
        .handle_battlefield_port(battlefield_port_packet(requester, 1, 2, 1_234, false, true))
        .await;
    assert!(
        host.fixtures
            .battleground
            .represented_battlefield_ports_like_cpp()
            .is_empty()
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlefield_port_records_accept_and_leave_intents_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    let requester = ObjectGuid::create_player(1, 42);
    let queue_type_id = RepresentedBattlegroundQueueTypeIdLikeCpp {
        battlemaster_list_id: 3,
        queue_type: 0,
        rated: false,
        team_size: 0,
    };
    host.hub_mut()
        .add_represented_battleground_queue_slot_like_cpp(1, queue_type_id, 77);

    host.battleground_cx()
        .handle_battlefield_port(battlefield_port_packet(requester, 1, 2, 1_234, true, true))
        .await;
    host.battleground_cx()
        .handle_battlefield_port(battlefield_port_packet(
            requester, 1, 2, 1_235, false, false,
        ))
        .await;

    let ports = host
        .fixtures
        .battleground
        .represented_battlefield_ports_like_cpp();
    assert_eq!(ports.len(), 2);
    assert_eq!(ports[0].ticket.requester_guid, requester);
    assert_eq!(ports[0].ticket.id, 1);
    assert_eq!(ports[0].ticket.ride_type, 2);
    assert_eq!(ports[0].ticket.time, 1_234);
    assert!(ports[0].ticket.unknown925);
    assert!(ports[0].accepted_invite);
    assert_eq!(ports[0].queue_type_id, queue_type_id);
    assert_eq!(ports[0].invited_instance_guid, 77);
    assert!(!ports[1].accepted_invite);
    assert_eq!(ports[1].ticket.time, 1_235);
    assert_eq!(ports[1].queue_type_id, queue_type_id);
    assert_eq!(ports[1].invited_instance_guid, 77);
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlefield_leave_records_request_when_not_in_combat_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    host.hub_mut().set_player_battleground_type_id_like_cpp(3);
    host.hub_mut()
        .set_represented_battleground_status_like_cpp(Some(2));

    host.battleground_cx()
        .handle_battlefield_leave(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.fixtures
            .battleground
            .represented_battleground_leave_requests_like_cpp,
        1
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlefield_leave_rejects_in_combat_active_battleground_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    host.hub_mut().set_player_battleground_type_id_like_cpp(3);
    host.hub_mut()
        .set_represented_battleground_status_like_cpp(Some(2));
    host.fixtures.combat.in_combat = true;

    host.battleground_cx()
        .handle_battlefield_leave(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.fixtures
            .battleground
            .represented_battleground_leave_requests_like_cpp,
        0
    );
    assert!(send_rx.try_recv().is_err());
}

#[tokio::test]
async fn battlefield_leave_allows_wait_leave_even_in_combat_like_cpp() {
    let (mut host, send_rx) = InstancesTestHost::new();
    host.hub_mut().set_player_battleground_type_id_like_cpp(3);
    host.hub_mut()
        .set_represented_battleground_status_like_cpp(Some(4));
    host.fixtures.combat.in_combat = true;

    host.battleground_cx()
        .handle_battlefield_leave(WorldPacket::new_empty())
        .await;

    assert_eq!(
        host.fixtures
            .battleground
            .represented_battleground_leave_requests_like_cpp,
        1
    );
    assert!(send_rx.try_recv().is_err());
}
