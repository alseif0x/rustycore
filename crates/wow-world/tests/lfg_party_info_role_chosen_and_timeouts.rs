// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.129 integration tests (`L27` / `#48`):
//! 1. Live `SendLfgPartyLockInfo` (`CMSG_DF_GET_SYSTEM_INFO(player = false)` ->
//!    `SMSG_LFG_PARTY_INFO = 0x2A36`, `LFGHandler.cpp:202-231`): silent when solo, emits
//!    per-other-online-member `LfgBlackList` entries (even when empty) when in a group.
//! 2. `SMSG_ROLE_CHOSEN` (`0x2A39`) party fanout strictly BEFORE `SMSG_LFG_ROLE_CHECK_UPDATE`
//!    on `CMSG_DF_SET_ROLES` (`LFGMgr.cpp:741, 775-778`), absent on initial `CMSG_DF_JOIN`,
//!    and leader `SMSG_LFG_JOIN_RESULT(LFG_JOIN_ROLE_CHECK_FAILED = 0x2E)` on abort.
//! 3. LFG role-check (`45s`), proposal (`45s`), and boot-vote (`120s`) timeout ticking
//!    (`LFGMgr::Update`, `LFGMgr.cpp:286-340, 1160-1231`), including live map-tick wiring via
//!    `boss_encounter_post_lifecycle_hook_like_cpp`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::quest::QuestStore;
use wow_data::{
    LFG_TYPE_DUNGEON_LIKE_CPP, LfgDungeonStoreLikeCpp, LfgDungeonTemplateRowLikeCpp,
    LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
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
use wow_world_instances::lfg_compatibility::{
    LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP, LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP,
};
use wow_world_instances::lfg_manager::{
    LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP, LFG_PROPOSAL_FAILED_LIKE_CPP, LFG_ROLE_DAMAGE_LIKE_CPP,
    LFG_ROLE_HEALER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP, LFG_ROLECHECK_FINISHED_LIKE_CPP,
    LFG_ROLECHECK_INITIALITING_LIKE_CPP, LFG_ROLECHECK_MISSING_ROLE_LIKE_CPP,
    LFG_TIME_PROPOSAL_SECS_LIKE_CPP, LFG_TIME_ROLECHECK_SECS_LIKE_CPP,
    LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP, LFG_UPDATETYPE_PROPOSAL_FAILED_LIKE_CPP,
    LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP, LfgJoinOutcomeLikeCpp, LfgQueueManagerLikeCpp,
    LfgStateLikeCpp,
};
use wow_world_instances::tick_lfg_timeouts_on_manager_like_cpp;

async fn dispatch_client_packet(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("opcode {opcode:?} must be registered"));
    (entry.handler)(session, catalogs, pkt).await;
}

fn lfg_dungeon_entry(id: u32, map_id: i16, min_level: u8, max_level: u8) -> LfgDungeonsEntry {
    LfgDungeonsEntry {
        id,
        name: format!("Dungeon_{id}"),
        description: String::new(),
        min_level,
        max_level: u16::from(max_level),
        type_id: LFG_TYPE_DUNGEON_LIKE_CPP,
        subtype: 0,
        faction: 0,
        icon_texture_file_id: 0,
        rewards_bg_texture_file_id: 0,
        popup_bg_texture_file_id: 0,
        expansion_level: 2,
        map_id,
        difficulty_id: 1,
        min_gear: 0.0,
        group_id: 1,
        order_index: 0,
        required_player_condition_id: 0,
        target_level: max_level,
        target_level_min: min_level,
        target_level_max: u16::from(max_level),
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
    }
}

fn mk_df_get_system_info(player: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(player);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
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

fn read_ticket(pkt: &mut WorldPacket) {
    let _ = pkt.read_packed_guid().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_int64().unwrap();
    let _ = pkt.has_bit().unwrap();
    pkt.reset_bits();
}

fn decode_role_chosen(raw: &[u8]) -> (ObjectGuid, u8, bool) {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::RoleChosen as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    let player = pkt.read_packed_guid().unwrap();
    let role_mask = pkt.read_uint8().unwrap();
    let accepted = pkt.read_bit().unwrap();
    (player, role_mask, accepted)
}

fn decode_role_check_status(raw: &[u8]) -> u8 {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgRoleCheckUpdate as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    let _party_index = pkt.read_uint8().unwrap();
    pkt.read_uint8().unwrap()
}

fn decode_join_result_and_detail(raw: &[u8]) -> (u8, u8) {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgJoinResult as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    read_ticket(&mut pkt);
    (pkt.read_uint8().unwrap(), pkt.read_uint8().unwrap())
}

fn decode_update_status_reason_and_party(raw: &[u8]) -> (u8, bool) {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgUpdateStatus as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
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

fn decode_proposal_state(raw: &[u8]) -> i8 {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgProposalUpdate as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    read_ticket(&mut pkt);
    let _instance_id = pkt.read_uint64().unwrap();
    let _proposal_id = pkt.read_uint32().unwrap();
    let _slot = pkt.read_uint32().unwrap();
    pkt.read_int8().unwrap()
}

fn register_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &Arc<PlayerRegistry>,
    guid: ObjectGuid,
    name: &str,
    level: u8,
) -> (
    wow_map::PlayerHandle,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<wow_world_core::session::mailbox::SessionCommand>,
) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(0, 0);
        let mut p = Player::new(Some(1), false);
        p.unit_mut().world_mut().object_mut().create(guid);
        p.unit_mut().world_mut().set_map(0, 0).unwrap();
        p.unit_mut().world_mut().relocate(Position::ZERO);
        p.unit_mut().set_level(level);
        p.unit_mut().set_max_health(5_000);
        p.unit_mut().set_health(5_000);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (send_tx, _send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (cmd_tx, cmd_rx) = flume::unbounded();
    let mut identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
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
    );
    identity.can_join_dungeon_finder = true;
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: Position::ZERO,
                is_in_world: true,
                level,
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
    (handle, realm_rx, cmd_rx)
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

fn build_lfg_store() -> Arc<LfgDungeonStoreLikeCpp> {
    let db2 = LfgDungeonsStore::from_entries([
        lfg_dungeon_entry(202, 574, 70, 80),
        lfg_dungeon_entry(242, 575, 80, 80),
    ]);
    let map_diff = MapDifficultyStore::from_entries([
        MapDifficultyEntry {
            id: 1,
            message: String::new(),
            map_id: 574,
            difficulty_id: 1,
            lock_id: 0,
            reset_interval: 0,
            max_players: 5,
            flags: 0,
        },
        MapDifficultyEntry {
            id: 2,
            message: String::new(),
            map_id: 575,
            difficulty_id: 1,
            lock_id: 0,
            reset_interval: 0,
            max_players: 5,
            flags: 0,
        },
    ]);
    let templates = [LfgDungeonTemplateRowLikeCpp {
        dungeon_id: 242,
        position_x: 0.0,
        position_y: 0.0,
        position_z: 0.0,
        orientation: 0.0,
        required_item_level: 200,
    }];
    Arc::new(
        LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &map_diff,
            templates,
            [],
            &QuestStore::default(),
        )
        .store,
    )
}

#[tokio::test]
async fn df_get_system_info_party_flag_sends_live_lfg_party_info_and_is_silent_when_solo() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let group_registry = Arc::new(GroupRegistry::new());
    let lfg_store = build_lfg_store();
    let map_store = Arc::new(MapStore::from_entries([
        MapEntry {
            id: 574,
            instance_type: 1,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 575,
            instance_type: 1,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]));

    let solo_guid = ObjectGuid::create_player(1, 129_101);
    let (h_solo, _r_solo, _c_solo) = register_player(&manager, &registry, solo_guid, "Solo", 80);
    let (mut s_solo, srx_solo) = make_session(
        solo_guid,
        h_solo,
        &manager,
        &registry,
        &group_registry,
        None,
    );
    s_solo.set_map_store(Arc::clone(&map_store));

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);
    // 1. Solo player requesting party info (`player == false`) -> silent (`LFGHandler.cpp:205-207`).
    dispatch_client_packet(
        &mut s_solo,
        &catalogs,
        ClientOpcodes::DfGetSystemInfo,
        mk_df_get_system_info(false),
    )
    .await;
    assert!(
        srx_solo.try_recv().is_err(),
        "solo player must not receive SMSG_LFG_PARTY_INFO"
    );

    // 2. Party of 3: requester (80), member_low (60 -> locked on 202 + 242), member_ok (80 -> locked on 242 gear only).
    let req_guid = ObjectGuid::create_player(1, 129_102);
    let low_guid = ObjectGuid::create_player(1, 129_103);
    let ok_guid = ObjectGuid::create_player(1, 129_104);
    let (h_req, _r_req, _c_req) = register_player(&manager, &registry, req_guid, "Req", 80);
    let (_h_low, _r_low, _c_low) = register_player(&manager, &registry, low_guid, "Lowbie", 60);
    let (_h_ok, _r_ok, _c_ok) = register_player(&manager, &registry, ok_guid, "OkMate", 80);

    let mut group = GroupInfo::new(req_guid);
    group.add_member(low_guid);
    group.add_member(ok_guid);
    let gid = group.group_guid;
    group_registry.register_group_like_cpp(gid, group);

    let (mut s_req, srx_req) = make_session(
        req_guid,
        h_req,
        &manager,
        &registry,
        &group_registry,
        Some((gid, req_guid)),
    );
    s_req.set_map_store(Arc::clone(&map_store));

    dispatch_client_packet(
        &mut s_req,
        &catalogs,
        ClientOpcodes::DfGetSystemInfo,
        mk_df_get_system_info(false),
    )
    .await;

    let raw = srx_req
        .try_recv()
        .expect("SMSG_LFG_PARTY_INFO emitted for grouped player");
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgPartyInfo as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    let player_count = pkt.read_uint32().unwrap();
    assert_eq!(
        player_count, 2,
        "must list both other members and skip requester"
    );

    let mut seen = Vec::new();
    for _ in 0..player_count {
        let has_guid = pkt.has_bit().unwrap();
        let slot_count = pkt.read_uint32().unwrap();
        let pguid = if has_guid {
            Some(pkt.read_packed_guid().unwrap())
        } else {
            None
        };
        let mut slots = Vec::new();
        for _ in 0..slot_count {
            let slot = pkt.read_uint32().unwrap();
            let reason = pkt.read_uint32().unwrap();
            let sub1 = pkt.read_int32().unwrap();
            let sub2 = pkt.read_int32().unwrap();
            let _soft = pkt.read_uint32().unwrap();
            slots.push((slot & 0x00FF_FFFF, reason, sub1, sub2));
        }
        seen.push((pguid.unwrap(), slots));
    }
    assert!(seen.iter().all(|(g, _)| *g != req_guid));
    let low_locks = &seen.iter().find(|(g, _)| *g == low_guid).unwrap().1;
    assert!(
        low_locks
            .iter()
            .any(|&(id, reason, _, _)| id == 202 && reason == LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP),
        "level-60 member must report TOO_LOW_LEVEL for dungeon 202: {low_locks:?}"
    );
    let ok_locks = &seen.iter().find(|(g, _)| *g == ok_guid).unwrap().1;
    assert!(
        ok_locks.iter().any(|&(id, reason, sub1, _)| {
            id == 242 && reason == LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP && sub1 == 200
        }),
        "level-80 ungeared member must report TOO_LOW_GEAR_SCORE (req=200) for dungeon 242: {ok_locks:?}"
    );
}

#[tokio::test]
async fn df_set_roles_fans_out_role_chosen_before_role_check_update_and_join_result_on_abort() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let group_registry = Arc::new(GroupRegistry::new());
    let lfg_store = build_lfg_store();

    let leader = ObjectGuid::create_player(1, 129_201);
    let mate = ObjectGuid::create_player(1, 129_202);
    let (h_leader, rx_leader, _c1) = register_player(&manager, &registry, leader, "Leader", 80);
    let (h_mate, rx_mate, _c2) = register_player(&manager, &registry, mate, "Mate", 80);

    let mut group = GroupInfo::new(leader);
    group.add_member(mate);
    let gid = group.group_guid;
    group_registry.register_group_like_cpp(gid, group);

    let (mut s_leader, srx_leader) = make_session(
        leader,
        h_leader,
        &manager,
        &registry,
        &group_registry,
        Some((gid, leader)),
    );
    let (mut s_mate, srx_mate) = make_session(
        mate,
        h_mate,
        &manager,
        &registry,
        &group_registry,
        Some((gid, leader)),
    );

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);
    // 1. Leader starts role check -> NO `SMSG_ROLE_CHOSEN`, only `LfgRoleCheckUpdate(INITIALITING = 2)`.
    dispatch_client_packet(
        &mut s_leader,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(true, LFG_ROLE_TANK_LIKE_CPP, &[202]),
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

    // 2. Mate declines role check (`roles_desired = 0`):
    //    - BOTH receive `SMSG_ROLE_CHOSEN(mate, 0, accepted = false)` FIRST
    //    - THEN `SMSG_LFG_ROLE_CHECK_UPDATE(NO_ROLE = 6)` (`LFGMgr.cpp:749-755`)
    //    - Leader receives `SMSG_LFG_JOIN_RESULT(0x2E, 6)`
    //    - BOTH receive `SMSG_LFG_UPDATE_STATUS(ROLECHECK_FAILED = 7, is_party = true)`.
    dispatch_client_packet(
        &mut s_mate,
        &catalogs,
        ClientOpcodes::DfSetRoles,
        mk_df_set_roles(0),
    )
    .await;

    assert_eq!(
        decode_role_chosen(&rx_leader.try_recv().unwrap()),
        (mate, 0, false)
    );
    assert_eq!(
        decode_role_check_status(&rx_leader.try_recv().unwrap()),
        wow_world_instances::lfg_manager::LFG_ROLECHECK_NO_ROLE_LIKE_CPP
    );
    assert_eq!(
        decode_join_result_and_detail(&rx_leader.try_recv().unwrap()),
        (
            LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP,
            wow_world_instances::lfg_manager::LFG_ROLECHECK_NO_ROLE_LIKE_CPP,
        )
    );
    assert_eq!(
        decode_update_status_reason_and_party(&rx_leader.try_recv().unwrap()),
        (
            wow_world_instances::lfg_manager::LFG_UPDATETYPE_ROLECHECK_FAILED_LIKE_CPP,
            true,
        )
    );

    assert_eq!(
        decode_role_chosen(&srx_mate.try_recv().unwrap()),
        (mate, 0, false)
    );
    assert_eq!(
        decode_role_check_status(&srx_mate.try_recv().unwrap()),
        wow_world_instances::lfg_manager::LFG_ROLECHECK_NO_ROLE_LIKE_CPP
    );
    assert_eq!(
        decode_update_status_reason_and_party(&srx_mate.try_recv().unwrap()),
        (
            wow_world_instances::lfg_manager::LFG_UPDATETYPE_ROLECHECK_FAILED_LIKE_CPP,
            true,
        )
    );
    assert!(
        srx_mate.try_recv().is_err(),
        "non-leader must NOT receive LfgJoinResult"
    );

    // 3. Re-start role check and accept -> `SMSG_ROLE_CHOSEN(mate, HEALER, true)` precedes `FINISHED`.
    dispatch_client_packet(
        &mut s_leader,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(true, LFG_ROLE_TANK_LIKE_CPP, &[202]),
    )
    .await;
    let _ = srx_leader.try_recv().unwrap();
    let _ = rx_mate.try_recv().unwrap();

    dispatch_client_packet(
        &mut s_mate,
        &catalogs,
        ClientOpcodes::DfSetRoles,
        mk_df_set_roles(LFG_ROLE_HEALER_LIKE_CPP),
    )
    .await;
    assert_eq!(
        decode_role_chosen(&rx_leader.try_recv().unwrap()),
        (mate, LFG_ROLE_HEALER_LIKE_CPP, true)
    );
    assert_eq!(
        decode_role_check_status(&rx_leader.try_recv().unwrap()),
        LFG_ROLECHECK_FINISHED_LIKE_CPP
    );
    assert_eq!(
        decode_update_status_reason_and_party(&rx_leader.try_recv().unwrap()),
        (LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP, true)
    );
    assert_eq!(
        decode_role_chosen(&srx_mate.try_recv().unwrap()),
        (mate, LFG_ROLE_HEALER_LIKE_CPP, true)
    );
    assert_eq!(
        decode_role_check_status(&srx_mate.try_recv().unwrap()),
        LFG_ROLECHECK_FINISHED_LIKE_CPP
    );
}

#[test]
fn lfg_timeout_ticker_expires_role_checks_proposals_and_wires_into_map_tick_hook() {
    let lfg_store = build_lfg_store();
    let mut mgr = LfgQueueManagerLikeCpp::default();
    let p1 = ObjectGuid::create_player(1, 129_301);
    let p2 = ObjectGuid::create_player(1, 129_302);
    let p3 = ObjectGuid::create_player(1, 129_303);
    let p4 = ObjectGuid::create_player(1, 129_304);
    let p5 = ObjectGuid::create_player(1, 129_305);
    let g_rc = ObjectGuid::create_group(129_910);

    // 1. Role-check timeout (`LFG_TIME_ROLECHECK = 45s`, `LFGMgr.cpp:298-312`).
    let _ = mgr.join_lfg(
        p1,
        Some(g_rc),
        &[p1, p2],
        LFG_ROLE_TANK_LIKE_CPP,
        vec![202],
        1_000,
    );
    assert!(
        tick_lfg_timeouts_on_manager_like_cpp(
            &mut mgr,
            1_000 + LFG_TIME_ROLECHECK_SECS_LIKE_CPP - 1,
            Some(&lfg_store)
        )
        .is_empty(),
        "role check must NOT expire before cancel_time_secs"
    );
    let rc_expired = tick_lfg_timeouts_on_manager_like_cpp(
        &mut mgr,
        1_000 + LFG_TIME_ROLECHECK_SECS_LIKE_CPP,
        Some(&lfg_store),
    );
    // Leader gets RoleCheckUpdate(MISSING_ROLE = 3) + JoinResult(0x2E, 3); mate gets RoleCheckUpdate(3).
    let p1_pkts: Vec<&[u8]> = rc_expired
        .iter()
        .filter(|d| d.recipient_guid == p1)
        .map(|d| d.packet_bytes.as_slice())
        .collect();
    let p2_pkts: Vec<&[u8]> = rc_expired
        .iter()
        .filter(|d| d.recipient_guid == p2)
        .map(|d| d.packet_bytes.as_slice())
        .collect();
    assert_eq!(p1_pkts.len(), 2);
    assert_eq!(
        decode_role_check_status(p1_pkts[0]),
        LFG_ROLECHECK_MISSING_ROLE_LIKE_CPP
    );
    assert_eq!(
        decode_join_result_and_detail(p1_pkts[1]),
        (
            LFG_JOIN_ROLE_CHECK_FAILED_LIKE_CPP,
            LFG_ROLECHECK_MISSING_ROLE_LIKE_CPP
        )
    );
    assert_eq!(p2_pkts.len(), 1);
    assert_eq!(
        decode_role_check_status(p2_pkts[0]),
        LFG_ROLECHECK_MISSING_ROLE_LIKE_CPP
    );
    assert!(mgr.get_player_state(p1).is_none() && mgr.get_player_state(p2).is_none());

    // 2. Proposal timeout (`LFG_TIME_PROPOSAL = 45s`, `LFGMgr.cpp:319, 1160-1231`):
    //    Premade pair (p1, p2) + solo p3, p4, p5 -> p1, p3, p4 accept; p2 and p5 time out.
    let g_pair = ObjectGuid::create_group(129_911);
    let _ = mgr.join_lfg(
        p1,
        Some(g_pair),
        &[p1, p2],
        LFG_ROLE_TANK_LIKE_CPP,
        vec![202],
        2_000,
    );
    let _ = mgr.update_role_check_at_like_cpp(g_pair, p2, LFG_ROLE_HEALER_LIKE_CPP, 2_000);
    let _ = mgr.join_lfg(p3, None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![202], 2_000);
    let _ = mgr.join_lfg(p4, None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![202], 2_000);
    let matched = mgr.join_lfg(p5, None, &[], LFG_ROLE_DAMAGE_LIKE_CPP, vec![202], 2_000);
    let pid = match matched {
        LfgJoinOutcomeLikeCpp::Queued {
            matched_proposal_id: Some(id),
            ..
        } => id,
        other => panic!("expected matched proposal, got {other:?}"),
    };
    let _ = mgr.update_proposal(pid, p1, true);
    let _ = mgr.update_proposal(pid, p3, true);
    let _ = mgr.update_proposal(pid, p4, true);

    // At cancel_time (`2_045`), proposal has NOT yet expired (`cancelTime < currTime`).
    assert!(
        tick_lfg_timeouts_on_manager_like_cpp(
            &mut mgr,
            2_000 + LFG_TIME_PROPOSAL_SECS_LIKE_CPP,
            Some(&lfg_store)
        )
        .is_empty()
    );
    // At `2_046`, proposal expires:
    // - p2, p5 (timed out): PROPOSAL_UPDATE(FAILED) + UPDATE_STATUS(PROPOSAL_FAILED = 9), removed.
    // - p1 (party peer of timed-out p2): PROPOSAL_UPDATE(FAILED) + UPDATE_STATUS(REMOVED_FROM_QUEUE = 8, party=true), removed.
    // - p3, p4 (solo acceptors): PROPOSAL_UPDATE(FAILED) + UPDATE_STATUS(ADDED_TO_QUEUE = 13, party=false), re-queued.
    let prop_expired = tick_lfg_timeouts_on_manager_like_cpp(
        &mut mgr,
        2_000 + LFG_TIME_PROPOSAL_SECS_LIKE_CPP + 1,
        Some(&lfg_store),
    );
    for (guid, expected_reason, expected_party, expected_state) in [
        (p1, LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP, true, None),
        (p2, LFG_UPDATETYPE_PROPOSAL_FAILED_LIKE_CPP, true, None),
        (
            p3,
            LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP,
            false,
            Some(LfgStateLikeCpp::Queued),
        ),
        (
            p4,
            LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP,
            false,
            Some(LfgStateLikeCpp::Queued),
        ),
        (p5, LFG_UPDATETYPE_PROPOSAL_FAILED_LIKE_CPP, false, None),
    ] {
        let pkts: Vec<&[u8]> = prop_expired
            .iter()
            .filter(|d| d.recipient_guid == guid)
            .map(|d| d.packet_bytes.as_slice())
            .collect();
        assert_eq!(
            pkts.len(),
            2,
            "expected ProposalUpdate + UpdateStatus for {guid:?}"
        );
        assert_eq!(decode_proposal_state(pkts[0]), LFG_PROPOSAL_FAILED_LIKE_CPP);
        assert_eq!(
            decode_update_status_reason_and_party(pkts[1]),
            (expected_reason, expected_party)
        );
        assert_eq!(mgr.get_player_state(guid).map(|s| s.state), expected_state);
    }

    // 3. Live map-tick hook wiring (`boss_encounter_post_lifecycle_hook_like_cpp`) delivers
    //    expired timeout packets with `realm: true`!
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let (_h1, _rx1, _c1) = register_player(&manager, &registry, p1, "TickP1", 80);
    let (_h2, _rx2, _c2) = register_player(&manager, &registry, p2, "TickP2", 80);

    let override_mgr = Arc::new(Mutex::new(LfgQueueManagerLikeCpp::default()));
    {
        let mut guard = override_mgr.lock().unwrap();
        // Join at timestamp 10 (already far in the past -> expires on first tick!).
        let _ = guard.join_lfg(
            p1,
            Some(g_rc),
            &[p1, p2],
            LFG_ROLE_TANK_LIKE_CPP,
            vec![202],
            10,
        );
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
                lfg_manager_override: Some(Arc::clone(&override_mgr)),
            }),
            guild_registry: None,
            arena_persistence: None,
        });
    let mut dirty = Vec::new();
    let deliveries = hook(
        &CreatureTextCatalogsLikeCpp::default(),
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        50,
        None,
        &mut dirty,
    );
    assert_eq!(
        deliveries.len(),
        3,
        "expected 2 packets for leader + 1 for mate"
    );
    assert!(
        deliveries.iter().all(|d| d.realm),
        "LFG timeouts must use CONNECTION_TYPE_REALM"
    );
}
