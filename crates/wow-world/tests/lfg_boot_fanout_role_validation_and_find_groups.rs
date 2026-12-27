// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.132 integration tests (`L27` / `#48`):
//! 1. `LFGMgr::CheckGroupRoles` (`LFGMgr.cpp:878-939`) backtracking + live `CMSG_DF_SET_ROLES`
//!    `WRONG_ROLES` (`4`) failure (`SMSG_ROLE_CHOSEN` -> `LfgRoleCheckUpdate(4)` -> leader
//!    `LfgJoinResult(0x2E, 4)` -> `LfgUpdateStatus(ROLECHECK_FAILED = 7)`).
//! 2. `SMSG_LFG_BOOT_PLAYER` (`0x2A35`) fanout on `CMSG_DF_BOOT_PLAYER_VOTE` resolution (with
//!    cheat/victim guards, no intermediate packets before decision, and victim excluded) plus
//!    boot-timeout (`120s`) fanout in `tick_lfg_timeouts_on_manager_like_cpp`.
//! 3. Periodic `FindGroups` re-matching (`LFGMgr.cpp:342-375`) re-forming a proposal for
//!    re-queued non-declining acceptors + waiting backfill via `boss_encounter_post_lifecycle_hook_like_cpp`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::quest::QuestStore;
use wow_data::{
    LFG_TYPE_DUNGEON_LIKE_CPP, LfgDungeonStoreLikeCpp, LfgDungeonTemplateRowLikeCpp,
    LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry, MapDifficultyStore,
};
use wow_entities::{MapObjectRecord, Player, PlayerGroupState};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    BossEncounterLfgContextLikeCpp, BossEncounterPostLifecycleConfigLikeCpp,
    CreatureTextCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession,
    boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_instances::lfg_manager::{
    LFG_GROUP_KICK_VOTES_NEEDED_LIKE_CPP, LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP,
    LFG_PROPOSAL_INITIATING_LIKE_CPP, LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP,
    LFG_ROLE_LEADER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP, LFG_ROLECHECK_FINISHED_LIKE_CPP,
    LFG_ROLECHECK_INITIALITING_LIKE_CPP, LFG_ROLECHECK_WRONG_ROLES_LIKE_CPP,
    LFG_TIME_BOOT_SECS_LIKE_CPP, LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP,
    LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP, LFG_UPDATETYPE_ROLECHECK_FAILED_LIKE_CPP,
    LfgJoinOutcomeLikeCpp, LfgQueueManagerLikeCpp, LfgStateLikeCpp, check_group_roles_like_cpp,
    init_global_lfg_boot_at_like_cpp, leave_global_lfg_player_like_cpp,
};
use wow_world_instances::tick_lfg_timeouts_on_manager_like_cpp;

async fn dispatch_client_packet(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("opcode must be registered");
    (entry.handler)(session, catalogs, pkt).await;
}

fn mk_df_join(queue_as_group: bool, roles: u8, slots: &[u32]) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(queue_as_group);
    pkt.write_bit(false);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.write_uint8(roles);
    pkt.write_uint32(slots.len() as u32);
    for &slot in slots {
        pkt.write_uint32(slot);
    }
    pkt.reset_read();
    pkt
}

fn mk_df_set_roles(roles_desired: u8) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.write_uint8(roles_desired);
    pkt.reset_read();
    pkt
}

fn mk_df_boot_vote(vote: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(vote);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn lfg_store_with_uk() -> Arc<LfgDungeonStoreLikeCpp> {
    let db2 = LfgDungeonsStore::from_entries([LfgDungeonsEntry {
        id: 202,
        name: "Utgarde Keep".into(),
        description: String::new(),
        min_level: 68,
        max_level: 80,
        type_id: LFG_TYPE_DUNGEON_LIKE_CPP,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id: 574,
        difficulty_id: 1,
        min_gear: 0.0,
        group_id: 20,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: 80,
        target_level_min: 68,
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
        map_id: 574,
        difficulty_id: 1,
        lock_id: 0,
        reset_interval: 0,
        max_players: 5,
        flags: 0,
    }]);
    let built = LfgDungeonStoreLikeCpp::from_sources_like_cpp(
        &db2,
        &map_diff,
        [LfgDungeonTemplateRowLikeCpp {
            dungeon_id: 202,
            position_x: 156.0,
            position_y: -86.0,
            position_z: 12.5,
            orientation: 0.0,
            required_item_level: 0,
        }],
        [],
        &QuestStore::default(),
    );
    Arc::new(built.store)
}

fn register_online_player(
    registry: &PlayerRegistry,
    manager: &Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    account_id: u32,
    name: &str,
) -> (wow_map::PlayerHandle, flume::Receiver<Vec<u8>>) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().relocate(Position::ZERO);
        player.unit_mut().set_level(80);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (send_tx, _send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        account_id,
        0,
        0,
        1,
        1,
        0,
        2,
        "enUS",
        Some(handle),
    );
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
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
    (handle, realm_rx)
}

fn make_session(
    guid: ObjectGuid,
    handle: wow_map::PlayerHandle,
    manager: &Arc<Mutex<MapManager>>,
    registry: &Arc<PlayerRegistry>,
    group_registry: &Arc<GroupRegistry>,
    group_info: Option<(u64, ObjectGuid)>,
) -> (WorldSession, flume::Receiver<Vec<u8>>) {
    let (_in_tx, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("Acc{}", guid.counter()),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(manager));
    session.set_player_registry(Arc::clone(registry));
    session.set_group_registry(
        Arc::clone(group_registry),
        Arc::new(PendingInvites::default()),
    );
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    if let Some((gg, leader)) = group_info {
        manager
            .lock()
            .unwrap()
            .with_player_mut_like_cpp(handle, |p| {
                p.gameplay_state_mut().group = Some(PlayerGroupState {
                    group_guid: ObjectGuid::create_group(gg),
                    leader_guid: leader,
                    role_mask: 0,
                    subgroup: 0,
                });
            })
            .unwrap();
    }
    session.set_state(SessionState::LoggedIn);
    (session, send_rx)
}

fn read_ticket(pkt: &mut WorldPacket) {
    let _ = pkt.read_packed_guid().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_int64().unwrap();
    let _ = pkt.has_bit().unwrap();
    pkt.reset_bits();
}

#[derive(Debug, PartialEq, Eq)]
struct DecodedBootPacket {
    vote_in_progress: bool,
    vote_passed: bool,
    my_vote_completed: bool,
    my_vote: bool,
    target: ObjectGuid,
    total_votes: u32,
    boot_votes: u32,
    time_left: i32,
    votes_needed: u32,
    reason: String,
}

fn decode_boot_packet(bytes: &[u8]) -> DecodedBootPacket {
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgBootPlayer as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let vote_in_progress = pkt.read_bit().unwrap();
    let vote_passed = pkt.read_bit().unwrap();
    let my_vote_completed = pkt.read_bit().unwrap();
    let my_vote = pkt.read_bit().unwrap();
    let reason_len = pkt.read_bits(8).unwrap() as usize;
    let target = pkt.read_packed_guid().unwrap();
    let total_votes = pkt.read_uint32().unwrap();
    let boot_votes = pkt.read_uint32().unwrap();
    let time_left = pkt.read_int32().unwrap();
    let votes_needed = pkt.read_uint32().unwrap();
    let reason = String::from_utf8(pkt.read_bytes(reason_len).unwrap()).unwrap();
    DecodedBootPacket {
        vote_in_progress,
        vote_passed,
        my_vote_completed,
        my_vote,
        target,
        total_votes,
        boot_votes,
        time_left,
        votes_needed,
        reason,
    }
}

fn decode_role_check_status(bytes: &[u8]) -> u8 {
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgRoleCheckUpdate as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    let _party_index = pkt.read_uint8().unwrap();
    pkt.read_uint8().unwrap()
}

fn decode_join_result_and_detail(bytes: &[u8]) -> (u8, u8) {
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgJoinResult as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    read_ticket(&mut pkt);
    (pkt.read_uint8().unwrap(), pkt.read_uint8().unwrap())
}

fn decode_update_status_reason_and_party(bytes: &[u8]) -> (u8, bool) {
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgUpdateStatus as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    read_ticket(&mut pkt);
    let _sub_type = pkt.read_uint8().unwrap();
    let reason = pkt.read_uint8().unwrap();
    let slot_count = pkt.read_uint32().unwrap() as usize;
    let _roles = pkt.read_uint8().unwrap();
    let susp_count = pkt.read_uint32().unwrap() as usize;
    let _map_id = pkt.read_uint32().unwrap();
    for _ in 0..slot_count {
        let _ = pkt.read_uint32().unwrap();
    }
    for _ in 0..susp_count {
        let _ = pkt.read_packed_guid().unwrap();
    }
    let is_party = pkt.has_bit().unwrap();
    let _notify_ui = pkt.has_bit().unwrap();
    (reason, is_party)
}

fn decode_proposal_state(bytes: &[u8]) -> i8 {
    assert_eq!(
        u16::from_le_bytes([bytes[0], bytes[1]]),
        ServerOpcodes::LfgProposalUpdate as u16
    );
    let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
    read_ticket(&mut pkt);
    let _instance_id = pkt.read_uint64().unwrap();
    let _proposal_id = pkt.read_uint32().unwrap();
    let _slot = pkt.read_uint32().unwrap();
    pkt.read_int8().unwrap()
}

#[tokio::test]
async fn check_group_roles_backtracks_and_df_set_roles_emits_wrong_roles_and_rolecheck_failed() {
    let t = LFG_ROLE_TANK_LIKE_CPP;
    let h = LFG_ROLE_HEALER_LIKE_CPP;
    let d = LFG_ROLE_DAMAGE_LIKE_CPP;
    let l = LFG_ROLE_LEADER_LIKE_CPP;
    assert!(check_group_roles_like_cpp(&mut [t | l, h, d, d, d]));
    assert!(!check_group_roles_like_cpp(&mut [t | l, t]));
    assert!(!check_group_roles_like_cpp(&mut [h, h]));
    assert!(!check_group_roles_like_cpp(&mut [d, d, d, d]));
    assert!(check_group_roles_like_cpp(&mut [t | d, t]));
    assert!(check_group_roles_like_cpp(&mut [
        t | h | d,
        t | h | d,
        t | h | d,
        t | h | d,
        t | h | d,
    ]));
    assert!(!check_group_roles_like_cpp(&mut []));
    assert!(!check_group_roles_like_cpp(&mut [l]));

    let lfg_store = lfg_store_with_uk();
    let registry = Arc::new(PlayerRegistry::new());
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let leader = ObjectGuid::create_player(1, 132_101);
    let mate = ObjectGuid::create_player(1, 132_102);
    let (h_leader, rx_leader) =
        register_online_player(&registry, &manager, leader, 132_101, "TankOne");
    let (h_mate, rx_mate) = register_online_player(&registry, &manager, mate, 132_102, "TankTwo");

    let groups = Arc::new(GroupRegistry::new());
    let mut group = GroupInfo::new(leader);
    group.add_member(mate);
    let gid = group.group_guid;
    groups.register_group_like_cpp(gid, group);

    let (mut s_leader, srx_leader) = make_session(
        leader,
        h_leader,
        &manager,
        &registry,
        &groups,
        Some((gid, leader)),
    );
    let (mut s_mate, srx_mate) = make_session(
        mate,
        h_mate,
        &manager,
        &registry,
        &groups,
        Some((gid, leader)),
    );
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    // Leader starts role check as Tank.
    dispatch_client_packet(
        &mut s_leader,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(true, t, &[202]),
    )
    .await;
    assert_eq!(
        decode_role_check_status(&srx_leader.try_recv().unwrap()),
        LFG_ROLECHECK_INITIALITING_LIKE_CPP
    );
    assert_eq!(
        decode_role_check_status(&rx_mate.try_recv().unwrap()),
        LFG_ROLECHECK_INITIALITING_LIKE_CPP
    );

    // Mate ALSO selects Tank -> CheckGroupRoles rejects -> WRONG_ROLES (4) + ROLECHECK_FAILED (7).
    dispatch_client_packet(
        &mut s_mate,
        &catalogs,
        ClientOpcodes::DfSetRoles,
        mk_df_set_roles(t),
    )
    .await;
    let p_rc_chosen = rx_leader.try_recv().unwrap();
    assert_eq!(
        u16::from_le_bytes([p_rc_chosen[0], p_rc_chosen[1]]),
        ServerOpcodes::RoleChosen as u16
    );
    assert_eq!(
        decode_role_check_status(&rx_leader.try_recv().unwrap()),
        LFG_ROLECHECK_WRONG_ROLES_LIKE_CPP
    );
    assert_eq!(
        decode_join_result_and_detail(&rx_leader.try_recv().unwrap()),
        (
            LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP,
            LFG_ROLECHECK_WRONG_ROLES_LIKE_CPP
        )
    );
    assert_eq!(
        decode_update_status_reason_and_party(&rx_leader.try_recv().unwrap()),
        (LFG_UPDATETYPE_ROLECHECK_FAILED_LIKE_CPP, true)
    );

    let _mate_chosen = srx_mate.try_recv().unwrap();
    assert_eq!(
        decode_role_check_status(&srx_mate.try_recv().unwrap()),
        LFG_ROLECHECK_WRONG_ROLES_LIKE_CPP
    );
    assert_eq!(
        decode_update_status_reason_and_party(&srx_mate.try_recv().unwrap()),
        (LFG_UPDATETYPE_ROLECHECK_FAILED_LIKE_CPP, true)
    );
    assert!(srx_mate.try_recv().is_err());

    // Re-queue with Leader = Tank|Damage, Mate = Tank -> CheckGroupRoles backtracks & SUCCEEDS!
    dispatch_client_packet(
        &mut s_leader,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(true, t | d, &[202]),
    )
    .await;
    let _ = srx_leader.try_recv().unwrap();
    let _ = rx_mate.try_recv().unwrap();
    dispatch_client_packet(
        &mut s_mate,
        &catalogs,
        ClientOpcodes::DfSetRoles,
        mk_df_set_roles(t),
    )
    .await;
    let _ = rx_leader.try_recv().unwrap();
    assert_eq!(
        decode_role_check_status(&rx_leader.try_recv().unwrap()),
        LFG_ROLECHECK_FINISHED_LIKE_CPP
    );
    assert_eq!(
        decode_update_status_reason_and_party(&rx_leader.try_recv().unwrap()),
        (LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP, true)
    );
    let _ = leave_global_lfg_player_like_cpp(leader);
    let _ = leave_global_lfg_player_like_cpp(mate);
}

#[tokio::test]
async fn df_boot_player_vote_fans_out_lfg_boot_player_on_resolution_and_timeout() {
    let lfg_store = lfg_store_with_uk();
    let registry = Arc::new(PlayerRegistry::new());
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let p1 = ObjectGuid::create_player(1, 132_201);
    let p2 = ObjectGuid::create_player(1, 132_202);
    let p3 = ObjectGuid::create_player(1, 132_203);
    let p4 = ObjectGuid::create_player(1, 132_204);
    let victim = ObjectGuid::create_player(1, 132_205);
    let members = vec![p1, p2, p3, p4, victim];

    let (_h1, rx1) = register_online_player(&registry, &manager, p1, 132_201, "Kicker");
    let (h2, rx2) = register_online_player(&registry, &manager, p2, 132_202, "VoterTwo");
    let (h3, _rx3) = register_online_player(&registry, &manager, p3, 132_203, "VoterThree");
    let (_h4, rx4) = register_online_player(&registry, &manager, p4, 132_204, "Abstainer");
    let (h_victim, rx_victim) =
        register_online_player(&registry, &manager, victim, 132_205, "Victim");

    let groups = Arc::new(GroupRegistry::new());
    let mut group = GroupInfo::new(p1);
    for g in [p2, p3, p4, victim] {
        group.add_member(g);
    }
    let gid = group.group_guid;
    let group_guid = ObjectGuid::create_group(gid);
    groups.register_group_like_cpp(gid, group);

    let (mut s_p2, srx_p2) = make_session(p2, h2, &manager, &registry, &groups, Some((gid, p1)));
    let (mut s_p3, srx_p3) = make_session(p3, h3, &manager, &registry, &groups, Some((gid, p1)));
    let (mut s_victim, srx_victim) = make_session(
        victim,
        h_victim,
        &manager,
        &registry,
        &groups,
        Some((gid, p1)),
    );
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    let init = init_global_lfg_boot_at_like_cpp(
        group_guid,
        p1,
        victim,
        members.clone(),
        "AFK".to_string(),
        5_000,
    );
    assert!(
        init.in_progress
            && !init.passed
            && init.votes_needed == LFG_GROUP_KICK_VOTES_NEEDED_LIKE_CPP
    );

    // Vote 1 (`p2` agrees -> 2/3): undecided, NO packet sent yet (`LFGMgr.cpp:1328`).
    dispatch_client_packet(
        &mut s_p2,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(true),
    )
    .await;
    assert!(rx1.try_recv().is_err() && srx_p2.try_recv().is_err() && rx4.try_recv().is_err());

    // Repeat vote from `p2` and vote from `victim` are ignored (`LFGMgr.cpp:1303`).
    dispatch_client_packet(
        &mut s_p2,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(true),
    )
    .await;
    dispatch_client_packet(
        &mut s_victim,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(true),
    )
    .await;
    assert!(rx1.try_recv().is_err() && srx_victim.try_recv().is_err());

    // Vote 2 (`p3` agrees -> 3/3 PASSED!): `p1, p2, p3, p4` receive `SMSG_LFG_BOOT_PLAYER`; victim receives NOTHING!
    dispatch_client_packet(
        &mut s_p3,
        &catalogs,
        ClientOpcodes::DfBootPlayerVote,
        mk_df_boot_vote(true),
    )
    .await;
    let b1 = decode_boot_packet(&rx1.try_recv().unwrap());
    let b2 = decode_boot_packet(&rx2.try_recv().unwrap());
    let b3 = decode_boot_packet(&srx_p3.try_recv().unwrap());
    let b4 = decode_boot_packet(&rx4.try_recv().unwrap());
    assert!(
        rx_victim.try_recv().is_err(),
        "victim must NOT receive UpdateBoot fanout"
    );
    assert_eq!(
        b1,
        DecodedBootPacket {
            vote_in_progress: false,
            vote_passed: true,
            my_vote_completed: true,
            my_vote: true,
            target: victim,
            total_votes: 4,
            boot_votes: 3,
            time_left: 0,
            votes_needed: 3,
            reason: "AFK".to_string(),
        }
    );
    assert!(b2.my_vote_completed && b2.my_vote);
    assert!(b3.my_vote_completed && b3.my_vote);
    assert!(!b4.my_vote_completed && !b4.my_vote && b4.vote_passed);

    // Timeout case (`LFGMgr::Update`, `LFGMgr.cpp:324-340`): expired boot emits to non-victims only.
    let mut local_mgr = LfgQueueManagerLikeCpp::default();
    let _ = local_mgr.init_boot_at_like_cpp(
        group_guid,
        p1,
        victim,
        members,
        "Idle".to_string(),
        10_000,
    );
    let deliveries = tick_lfg_timeouts_on_manager_like_cpp(
        &mut local_mgr,
        10_000 + LFG_TIME_BOOT_SECS_LIKE_CPP + 1,
        Some(&lfg_store),
    );
    assert_eq!(
        deliveries.len(),
        4,
        "4 non-victim members must receive boot timeout packet"
    );
    assert!(deliveries.iter().all(|d| d.recipient_guid != victim));
    let decoded_p1 = decode_boot_packet(
        &deliveries
            .iter()
            .find(|d| d.recipient_guid == p1)
            .unwrap()
            .packet_bytes,
    );
    assert!(!decoded_p1.vote_in_progress && !decoded_p1.vote_passed);
    assert_eq!(decoded_p1.time_left, 0);
    assert_eq!(decoded_p1.reason, "Idle");
    assert!(decoded_p1.my_vote_completed && decoded_p1.my_vote);
}

#[test]
fn periodic_find_groups_rematches_requeued_acceptors_and_emits_proposal_begin_over_hook() {
    let lfg_store = lfg_store_with_uk();
    let registry = Arc::new(PlayerRegistry::new());
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let p_t = ObjectGuid::create_player(1, 132_301);
    let p_h = ObjectGuid::create_player(1, 132_302);
    let p_d1 = ObjectGuid::create_player(1, 132_303);
    let p_d2 = ObjectGuid::create_player(1, 132_304);
    let p_d3 = ObjectGuid::create_player(1, 132_305);
    let p_d4 = ObjectGuid::create_player(1, 132_306);
    for (idx, g) in [p_t, p_h, p_d1, p_d2, p_d3, p_d4].into_iter().enumerate() {
        let _ = register_online_player(&registry, &manager, g, 132_301 + idx as u32, "Q");
    }

    let lfg_mgr = Arc::new(Mutex::new(LfgQueueManagerLikeCpp::default()));
    {
        let mut mgr = lfg_mgr.lock().unwrap();
        let _ = mgr.join_lfg(p_t, None, &[p_t], LFG_ROLE_TANK_LIKE_CPP, vec![202], 100);
        let _ = mgr.join_lfg(p_h, None, &[p_h], LFG_ROLE_HEALER_LIKE_CPP, vec![202], 100);
        let _ = mgr.join_lfg(
            p_d1,
            None,
            &[p_d1],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![202],
            100,
        );
        let _ = mgr.join_lfg(
            p_d2,
            None,
            &[p_d2],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![202],
            100,
        );
        let p5 = mgr.join_lfg(
            p_d3,
            None,
            &[p_d3],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![202],
            100,
        );
        let pid1 = match p5 {
            LfgJoinOutcomeLikeCpp::Queued {
                matched_proposal_id: Some(pid),
                ..
            } => pid,
            other => panic!("expected proposal 1, got {other:?}"),
        };
        let _ = mgr.join_lfg(
            p_d4,
            None,
            &[p_d4],
            LFG_ROLE_DAMAGE_LIKE_CPP,
            vec![202],
            101,
        );
        let _ = mgr.update_proposal(pid1, p_d3, false);
        assert!(mgr.get_player_state(p_d3).is_none());
        for g in [p_t, p_h, p_d1, p_d2, p_d4] {
            assert_eq!(
                mgr.get_player_state(g).unwrap().state,
                LfgStateLikeCpp::Queued
            );
        }
    }

    let hook =
        boss_encounter_post_lifecycle_hook_like_cpp(BossEncounterPostLifecycleConfigLikeCpp {
            encounter_lock: None,
            lfg: Some(BossEncounterLfgContextLikeCpp {
                lfg_dungeon_store: Arc::clone(&lfg_store),
                quest_store: Arc::new(QuestStore::default()),
                quest_money_reward_store: None,
                quest_xp_store: None,
                max_player_level: 80,
                lfg_manager_override: Some(Arc::clone(&lfg_mgr)),
            }),
            guild_registry: None,
            arena_persistence: None,
        });
    let recipients = registry.creature_text_recipients(&|_| None);
    let mut dirty_maps = Vec::new();
    let deliveries = hook(
        &CreatureTextCatalogsLikeCpp::default(),
        &manager,
        &|| recipients.clone(),
        &|_| None,
        None,
        50,
        None,
        &mut dirty_maps,
    );

    assert_eq!(
        deliveries.len(),
        10,
        "5 players x (UpdateStatus + ProposalUpdate)"
    );
    assert!(
        deliveries
            .iter()
            .all(|d| d.realm && d.recipient_guid != p_d3)
    );
    for g in [p_t, p_h, p_d1, p_d2, p_d4] {
        let mine: Vec<&[u8]> = deliveries
            .iter()
            .filter(|d| d.recipient_guid == g)
            .map(|d| d.packet_bytes.as_slice())
            .collect();
        assert_eq!(mine.len(), 2);
        assert_eq!(
            decode_update_status_reason_and_party(mine[0]),
            (LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP, false)
        );
        assert_eq!(
            decode_proposal_state(mine[1]),
            LFG_PROPOSAL_INITIATING_LIKE_CPP
        );
    }
    let mgr = lfg_mgr.lock().unwrap();
    for g in [p_t, p_h, p_d1, p_d2, p_d4] {
        assert_eq!(
            mgr.get_player_state(g).unwrap().state,
            LfgStateLikeCpp::Proposal
        );
    }
}
