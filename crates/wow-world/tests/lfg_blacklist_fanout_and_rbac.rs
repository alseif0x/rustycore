// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.126 integration tests (`L27` / `#48`):
//! 1. Live `CMSG_REQUEST_LFG_LIST_BLACKLIST` (`0x32A4`) -> `SMSG_LFG_LIST_UPDATE_BLACKLIST`
//!    (`0x2A2A`) backed by `LFGMgr::GetLockedDungeons` + `RBAC_PERM_JOIN_DUNGEON_FINDER` (`6`)
//!    deny gates in `RequestLfgListBlacklist`, `DfGetSystemInfo`, and `DfJoin` (solo ->
//!    `LFG_JOIN_NO_SLOTS = 0x22`, party member -> `LFG_JOIN_NO_LFG_OBJECT = 0x21`).
//! 2. Multi-player `CONNECTION_TYPE_REALM` fanout for `PROPOSAL_BEGIN` (`15`),
//!    `LfgProposalUpdate` partial accept / decline (`PROPOSAL_DECLINED = 10` /
//!    `ADDED_TO_QUEUE = 13`) / full accept (`GROUP_FOUND = 11` + `REMOVED_FROM_QUEUE = 8`
//!    party=true/false).
//! 3. C++ 3.4.3 `LfgUpdateType` & `LfgRoleCheckState` wire enum parity plus party role-check
//!    and party `DfLeave` fanout across all party members.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::quest::QuestStore;
use wow_data::{
    AccessRequirementRowLikeCpp, AccessRequirementStoreLikeCpp, DISABLE_TYPE_LFG_MAP,
    DisableDbRowLikeCpp, DisableMgrLikeCpp, DisableMgrRefsLikeCpp, LFG_TYPE_DUNGEON_LIKE_CPP,
    LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonStoreLikeCpp, LfgDungeonTemplateRowLikeCpp,
    LfgDungeonsEntry, LfgDungeonsStore, MapDifficultyEntry, MapDifficultyStore, MapEntry, MapStore,
};
use wow_entities::{MapObjectRecord, Player, PlayerGroupState};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_social::group::{GroupInfo, GroupRegistry, PendingInvites};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_instances::lfg_compatibility::{
    LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP, LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP,
    LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP, LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP,
};
use wow_world_instances::lfg_manager::{
    LFG_JOIN_NO_LFG_OBJECT_LIKE_CPP, LFG_JOIN_NO_SLOTS_LIKE_CPP, LFG_JOIN_OK_LIKE_CPP,
    LFG_PROPOSAL_FAILED_LIKE_CPP, LFG_PROPOSAL_INITIATING_LIKE_CPP, LFG_PROPOSAL_SUCCESS_LIKE_CPP,
    LFG_ROLE_DAMAGE_LIKE_CPP, LFG_ROLE_HEALER_LIKE_CPP, LFG_ROLE_TANK_LIKE_CPP,
    LFG_ROLECHECK_FINISHED_LIKE_CPP, LFG_ROLECHECK_INITIALITING_LIKE_CPP,
    LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP, LFG_UPDATETYPE_GROUP_FOUND_LIKE_CPP,
    LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP, LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP,
    LFG_UPDATETYPE_PROPOSAL_DECLINED_LIKE_CPP, LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP,
};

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

fn lfg_dungeon_entry(
    id: u32,
    map_id: i16,
    min_level: u8,
    max_level: u8,
    min_gear: f32,
) -> LfgDungeonsEntry {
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
        min_gear,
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

fn map_entry(id: u32) -> MapEntry {
    MapEntry {
        id,
        instance_type: 1,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }
}

fn map_diff_entry(id: u32, map_id: u32) -> MapDifficultyEntry {
    MapDifficultyEntry {
        id,
        message: String::new(),
        map_id,
        difficulty_id: 1,
        lock_id: 0,
        reset_interval: 0,
        max_players: 5,
        flags: 0,
    }
}

fn mk_df_join(queue_as_group: bool, roles: u8, slots: &[u32]) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(queue_as_group);
    pkt.write_bit(false); // has_party_index
    pkt.write_bit(false); // unknown
    pkt.flush_bits();
    pkt.write_uint8(roles);
    pkt.write_uint32(slots.len() as u32);
    for &slot in slots {
        pkt.write_uint32(slot);
    }
    pkt.reset_read();
    pkt
}

fn write_ticket(pkt: &mut WorldPacket, requester_guid: ObjectGuid) {
    pkt.write_packed_guid(&requester_guid);
    pkt.write_uint32(1);
    pkt.write_uint32(1);
    pkt.write_int64(100);
    pkt.write_bit(false);
    pkt.flush_bits();
}

fn read_ticket(pkt: &mut WorldPacket) {
    let _ = pkt.read_packed_guid().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_uint32().unwrap();
    let _ = pkt.read_int64().unwrap();
    let _ = pkt.has_bit().unwrap();
    pkt.reset_bits();
}

fn mk_df_leave(requester_guid: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    write_ticket(&mut pkt, requester_guid);
    pkt.reset_read();
    pkt
}

fn mk_df_set_roles(roles_desired: u8) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(false); // has_party_index
    pkt.flush_bits();
    pkt.write_uint8(roles_desired);
    pkt.reset_read();
    pkt
}

fn mk_df_proposal_response(
    requester_guid: ObjectGuid,
    proposal_id: u32,
    accepted: bool,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    write_ticket(&mut pkt, requester_guid);
    pkt.write_uint64(0);
    pkt.write_uint32(proposal_id);
    pkt.write_bit(accepted);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn mk_df_get_system_info(player: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_bit(player);
    pkt.write_bit(false); // has_party_index
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn decode_blacklist(raw: &[u8]) -> Vec<(u32, u32, i32, i32, u32)> {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgListUpdateBlacklist as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    let count = pkt.read_uint32().unwrap();
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        out.push((
            pkt.read_uint32().unwrap(),
            pkt.read_uint32().unwrap(),
            pkt.read_int32().unwrap(),
            pkt.read_int32().unwrap(),
            pkt.read_uint32().unwrap(),
        ));
    }
    out
}

fn decode_join_result_with_blacklist(
    raw: &[u8],
) -> (
    u8,
    Vec<(Option<ObjectGuid>, Vec<(u32, u32, i32, i32, u32)>)>,
) {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgJoinResult as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    read_ticket(&mut pkt);
    let result = pkt.read_uint8().unwrap();
    let _result_detail = pkt.read_uint8().unwrap();
    let bl_count = pkt.read_uint32().unwrap();
    let _name_count = pkt.read_uint32().unwrap();
    let mut black_list = Vec::with_capacity(bl_count as usize);
    for _ in 0..bl_count {
        let has_guid = pkt.has_bit().unwrap();
        pkt.reset_bits();
        let slot_count = pkt.read_uint32().unwrap();
        let guid = has_guid.then(|| pkt.read_packed_guid().unwrap());
        let mut slots = Vec::with_capacity(slot_count as usize);
        for _ in 0..slot_count {
            slots.push((
                pkt.read_uint32().unwrap(),
                pkt.read_uint32().unwrap(),
                pkt.read_int32().unwrap(),
                pkt.read_int32().unwrap(),
                pkt.read_uint32().unwrap(),
            ));
        }
        black_list.push((guid, slots));
    }
    (result, black_list)
}

fn decode_join_result(raw: &[u8]) -> u8 {
    decode_join_result_with_blacklist(raw).0
}

fn decode_update_status(raw: &[u8]) -> (u8, Vec<u32>, bool, bool, bool, bool) {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgUpdateStatus as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    read_ticket(&mut pkt);
    let _sub_type = pkt.read_uint8().unwrap();
    let reason = pkt.read_uint8().unwrap();
    let slot_count = pkt.read_uint32().unwrap();
    let _roles = pkt.read_uint8().unwrap();
    let susp_count = pkt.read_uint32().unwrap();
    let _queue_map_id = pkt.read_uint32().unwrap();
    let mut slots = Vec::with_capacity(slot_count as usize);
    for _ in 0..slot_count {
        slots.push(pkt.read_uint32().unwrap());
    }
    for _ in 0..susp_count {
        let _ = pkt.read_packed_guid().unwrap();
    }
    let is_party = pkt.has_bit().unwrap();
    let _notify_ui = pkt.has_bit().unwrap();
    let joined = pkt.has_bit().unwrap();
    let lfg_joined = pkt.has_bit().unwrap();
    let queued = pkt.has_bit().unwrap();
    (reason, slots, is_party, joined, lfg_joined, queued)
}

fn decode_proposal_update(raw: &[u8]) -> (u32, i8, usize, usize) {
    assert_eq!(
        u16::from_le_bytes([raw[0], raw[1]]),
        ServerOpcodes::LfgProposalUpdate as u16
    );
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    read_ticket(&mut pkt);
    let _instance_id = pkt.read_uint64().unwrap();
    let proposal_id = pkt.read_uint32().unwrap();
    let _slot = pkt.read_uint32().unwrap();
    let state = pkt.read_int8().unwrap();
    let _completed_mask = pkt.read_uint32().unwrap();
    let _encounter_mask = pkt.read_uint32().unwrap();
    let player_count = pkt.read_uint32().unwrap() as usize;
    let _unused = pkt.read_uint8().unwrap();
    let _valid = pkt.has_bit().unwrap();
    let _silent = pkt.has_bit().unwrap();
    let _requeue = pkt.has_bit().unwrap();
    pkt.reset_bits();
    let mut responded = 0;
    for _ in 0..player_count {
        let _roles = pkt.read_uint8().unwrap();
        let _me = pkt.has_bit().unwrap();
        let _same = pkt.has_bit().unwrap();
        let _my = pkt.has_bit().unwrap();
        if pkt.has_bit().unwrap() {
            responded += 1;
        }
        let _acc = pkt.has_bit().unwrap();
        pkt.reset_bits();
    }
    (proposal_id, state, player_count, responded)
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

fn register_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &Arc<PlayerRegistry>,
    guid: ObjectGuid,
    name: &str,
    level: u8,
    can_join_dungeon_finder: bool,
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
    identity.can_join_dungeon_finder = can_join_dungeon_finder;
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

fn set_canonical_player_group(
    manager: &Arc<Mutex<MapManager>>,
    handle: wow_map::PlayerHandle,
    group_guid: u64,
    leader_guid: ObjectGuid,
) {
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.gameplay_state_mut().group = Some(PlayerGroupState {
                group_guid: ObjectGuid::create_group(group_guid),
                leader_guid,
                role_mask: 0,
                subgroup: 0,
            });
        })
        .unwrap();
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
        set_canonical_player_group(manager, handle, gg, leader);
    }
    session.set_state(SessionState::LoggedIn);
    (session, send_rx)
}

#[tokio::test]
async fn request_lfg_list_blacklist_and_rbac_deny_gate_match_cpp() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let group_registry = Arc::new(GroupRegistry::new());

    let p1 = ObjectGuid::create_player(1, 126_001);
    let p2 = ObjectGuid::create_player(1, 126_002);
    let (h1, _, _cmd1) = register_player(&manager, &registry, p1, "LfgReq", 75, true);
    let (_h2, _, _cmd2) = register_player(&manager, &registry, p2, "LfgDeniedPeer", 80, false);

    let db2 = LfgDungeonsStore::from_entries([
        lfg_dungeon_entry(1261, 574, 70, 80, 0.0),   // open
        lfg_dungeon_entry(1262, 575, 80, 80, 0.0),   // TOO_LOW_LEVEL (2)
        lfg_dungeon_entry(1263, 576, 70, 80, 180.0), // TOO_LOW_GEAR_SCORE (4)
        lfg_dungeon_entry(1264, 577, 70, 80, 0.0),   // MISSING_ACHIEVEMENT (1034)
        lfg_dungeon_entry(1265, 578, 70, 80, 0.0),   // DISABLE_TYPE_LFG_MAP -> RAID_LOCKED (6)
    ]);
    let map_store = Arc::new(MapStore::from_entries([
        map_entry(0),
        map_entry(574),
        map_entry(575),
        map_entry(576),
        map_entry(577),
        map_entry(578),
    ]));
    let map_diff = MapDifficultyStore::from_entries([
        map_diff_entry(1, 574),
        map_diff_entry(2, 575),
        map_diff_entry(3, 576),
        map_diff_entry(4, 577),
        map_diff_entry(5, 578),
    ]);
    let lfg_store = Arc::new(
        LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &map_diff,
            [LfgDungeonTemplateRowLikeCpp {
                dungeon_id: 1263,
                position_x: 0.0,
                position_y: 0.0,
                position_z: 0.0,
                orientation: 0.0,
                required_item_level: 180,
            }],
            [],
            &QuestStore::default(),
        )
        .store,
    );
    let ar_store = Arc::new(
        AccessRequirementStoreLikeCpp::from_rows_like_cpp(
            [AccessRequirementRowLikeCpp {
                map_id: 577,
                difficulty: 1,
                level_min: 0,
                level_max: 0,
                item: 0,
                item2: 0,
                quest_done_a: 0,
                quest_done_h: 0,
                completed_achievement: 9_999,
                quest_failed_text: String::new(),
            }],
            |_| true,
            |_, _| true,
            |_| true,
            |_| true,
            |_| true,
        )
        .store,
    );
    let (disable_mgr_raw, _) = DisableMgrLikeCpp::from_rows_like_cpp(
        [DisableDbRowLikeCpp {
            source_type: DISABLE_TYPE_LFG_MAP,
            entry: 578,
            flags: 0x01, // MAP_DISABLE_NORMAL (difficulty 1)
            params_0: String::new(),
            params_1: String::new(),
        }],
        DisableMgrRefsLikeCpp {
            map_store: Some(&map_store),
            ..Default::default()
        },
    );
    let disable_mgr = Arc::new(disable_mgr_raw);

    let (mut session, send_rx) = make_session(p1, h1, &manager, &registry, &group_registry, None);
    session.set_map_store(Arc::clone(&map_store));
    session.set_access_requirement_store(ar_store);
    session.set_disable_mgr(disable_mgr);
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    // 1. Live `CMSG_REQUEST_LFG_LIST_BLACKLIST` reports all 4 locked dungeons and omits open 1261.
    dispatch_client_packet(
        &mut session,
        &catalogs,
        ClientOpcodes::RequestLfgListBlacklist,
        WorldPacket::new_empty(),
    )
    .await;
    let raw = send_rx.try_recv().expect("blacklist response");
    let entries = decode_blacklist(&raw);
    let by_slot: std::collections::HashMap<u32, (u32, i32, i32)> = entries
        .into_iter()
        .map(|(slot, reason, sub1, sub2, _)| (slot, (reason, sub1, sub2)))
        .collect();
    let slot_of = |id: u32| lfg_store.get(id).unwrap().entry_like_cpp();
    assert!(!by_slot.contains_key(&slot_of(1261)));
    assert_eq!(
        by_slot[&slot_of(1262)].0,
        LFG_LOCKSTATUS_TOO_LOW_LEVEL_LIKE_CPP
    );
    assert_eq!(
        by_slot[&slot_of(1263)],
        (LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP, 180, 0)
    );
    assert_eq!(
        by_slot[&slot_of(1264)].0,
        LFG_LOCKSTATUS_MISSING_ACHIEVEMENT_LIKE_CPP
    );
    assert_eq!(
        by_slot[&slot_of(1265)].0,
        LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP
    );

    // 2. Denying `RBAC_PERM_JOIN_DUNGEON_FINDER` (`6`) locks EVERY dungeon with RAID_LOCKED (`6`),
    //    blocks `DfGetSystemInfo` with RAID_LOCKED (`6`), and rejects solo `DfJoin` with NO_SLOTS (`0x22`).
    SessionHubHostLikeCpp::core_mut(&mut session)
        .account_state
        .can_join_dungeon_finder_permission = Some(false);
    dispatch_client_packet(
        &mut session,
        &catalogs,
        ClientOpcodes::RequestLfgListBlacklist,
        WorldPacket::new_empty(),
    )
    .await;
    let denied_entries = decode_blacklist(&send_rx.try_recv().expect("denied blacklist"));
    assert_eq!(denied_entries.len(), 5);
    assert!(
        denied_entries
            .iter()
            .all(|&(_, reason, _, _, _)| reason == LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP)
    );

    dispatch_client_packet(
        &mut session,
        &catalogs,
        ClientOpcodes::DfGetSystemInfo,
        mk_df_get_system_info(true),
    )
    .await;
    let sys_raw = send_rx.try_recv().expect("LfgPlayerInfo");
    assert_eq!(
        u16::from_le_bytes([sys_raw[0], sys_raw[1]]),
        ServerOpcodes::LfgPlayerInfo as u16
    );
    let mut sys_pkt = WorldPacket::from_bytes(&sys_raw[2..]);
    let _dungeon_count = sys_pkt.read_uint32().unwrap();
    let has_guid = sys_pkt.has_bit().unwrap();
    assert!(!has_guid);
    sys_pkt.reset_bits();
    let lock_count = sys_pkt.read_uint32().unwrap();
    assert_eq!(lock_count, 5);
    for _ in 0..lock_count {
        let _slot = sys_pkt.read_uint32().unwrap();
        assert_eq!(
            sys_pkt.read_uint32().unwrap(),
            LFG_LOCKSTATUS_RAID_LOCKED_LIKE_CPP
        );
        let _ = sys_pkt.read_int32().unwrap();
        let _ = sys_pkt.read_int32().unwrap();
        let _ = sys_pkt.read_uint32().unwrap();
    }

    dispatch_client_packet(
        &mut session,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(false, LFG_ROLE_DAMAGE_LIKE_CPP, &[1261]),
    )
    .await;
    assert_eq!(
        decode_join_result(&send_rx.try_recv().expect("solo denied join")),
        LFG_JOIN_NO_SLOTS_LIKE_CPP
    );

    // 3. Restoring requester permission, a party member lacking RBAC_PERM_JOIN_DUNGEON_FINDER
    //    rejects party `DfJoin` with `LFG_JOIN_NO_LFG_OBJECT` (`0x21`, `LFGMgr.cpp:457-458`).
    SessionHubHostLikeCpp::core_mut(&mut session)
        .account_state
        .can_join_dungeon_finder_permission = Some(true);
    let mut grp = GroupInfo::new(p1);
    grp.add_member(p2);
    let gid = grp.group_guid;
    group_registry.register_group_like_cpp(gid, grp);
    set_canonical_player_group(&manager, h1, gid, p1);

    dispatch_client_packet(
        &mut session,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(true, LFG_ROLE_DAMAGE_LIKE_CPP, &[1261]),
    )
    .await;
    assert_eq!(
        decode_join_result(&send_rx.try_recv().expect("party denied join")),
        LFG_JOIN_NO_LFG_OBJECT_LIKE_CPP
    );
}

#[tokio::test]
async fn lfg_proposal_begin_accept_decline_and_group_found_fanout_to_all_participants() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let group_registry = Arc::new(GroupRegistry::new());

    let slot_id = 12_650u32;
    let db2 = LfgDungeonsStore::from_entries([lfg_dungeon_entry(slot_id, 574, 70, 80, 0.0)]);
    let map_diff = MapDifficultyStore::from_entries([map_diff_entry(1, 574)]);
    let lfg_store = Arc::new(
        LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &map_diff,
            [LfgDungeonTemplateRowLikeCpp {
                dungeon_id: 1263,
                position_x: 0.0,
                position_y: 0.0,
                position_z: 0.0,
                orientation: 0.0,
                required_item_level: 180,
            }],
            [],
            &QuestStore::default(),
        )
        .store,
    );
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    let (tank, healer, dps1, dps2, dps3) = (
        ObjectGuid::create_player(1, 126_101),
        ObjectGuid::create_player(1, 126_102),
        ObjectGuid::create_player(1, 126_103),
        ObjectGuid::create_player(1, 126_104),
        ObjectGuid::create_player(1, 126_105),
    );
    let (h_tank, rx_tank, _cmd_tank) = register_player(&manager, &registry, tank, "Tank", 80, true);
    let (h_heal, rx_heal, _cmd_heal) =
        register_player(&manager, &registry, healer, "Heal", 80, true);
    let (h_dps1, rx_dps1, _cmd_dps1) = register_player(&manager, &registry, dps1, "Dps1", 80, true);
    let (h_dps2, rx_dps2, _cmd_dps2) = register_player(&manager, &registry, dps2, "Dps2", 80, true);
    let (h_dps3, rx_dps3, _cmd_dps3) = register_player(&manager, &registry, dps3, "Dps3", 80, true);

    let (mut s_tank, srx_tank) =
        make_session(tank, h_tank, &manager, &registry, &group_registry, None);
    let (mut s_heal, srx_heal) =
        make_session(healer, h_heal, &manager, &registry, &group_registry, None);
    let (mut s_dps1, srx_dps1) =
        make_session(dps1, h_dps1, &manager, &registry, &group_registry, None);
    let (mut s_dps2, srx_dps2) =
        make_session(dps2, h_dps2, &manager, &registry, &group_registry, None);
    let (mut s_dps3, srx_dps3) =
        make_session(dps3, h_dps3, &manager, &registry, &group_registry, None);

    // Queue first 4 players.
    for (sess, rx, role) in [
        (&mut s_tank, &srx_tank, LFG_ROLE_TANK_LIKE_CPP),
        (&mut s_heal, &srx_heal, LFG_ROLE_HEALER_LIKE_CPP),
        (&mut s_dps1, &srx_dps1, LFG_ROLE_DAMAGE_LIKE_CPP),
        (&mut s_dps2, &srx_dps2, LFG_ROLE_DAMAGE_LIKE_CPP),
    ] {
        dispatch_client_packet(
            sess,
            &catalogs,
            ClientOpcodes::DfJoin,
            mk_df_join(false, role, &[slot_id]),
        )
        .await;
        assert_eq!(
            decode_join_result(&rx.try_recv().unwrap()),
            LFG_JOIN_OK_LIKE_CPP
        );
        let (reason, _, _, joined, lfg_joined, queued) =
            decode_update_status(&rx.try_recv().unwrap());
        assert_eq!(reason, LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP);
        assert!(joined && lfg_joined && !queued);
        let qs = rx.try_recv().unwrap();
        assert_eq!(
            u16::from_le_bytes([qs[0], qs[1]]),
            ServerOpcodes::LfgQueueStatus as u16
        );
    }

    // 5th player (`dps3`) joins -> matches proposal! ALL 5 players receive
    // `LfgUpdateStatus(PROPOSAL_BEGIN = 15)` + `LfgProposalUpdate(State = 0)`.
    dispatch_client_packet(
        &mut s_dps3,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(false, LFG_ROLE_DAMAGE_LIKE_CPP, &[slot_id]),
    )
    .await;
    assert_eq!(
        decode_join_result(&srx_dps3.try_recv().unwrap()),
        LFG_JOIN_OK_LIKE_CPP
    );
    assert_eq!(
        decode_update_status(&srx_dps3.try_recv().unwrap()).0,
        LFG_UPDATETYPE_JOIN_QUEUE_INITIAL_LIKE_CPP
    );
    let _ = srx_dps3.try_recv().unwrap(); // LfgQueueStatus

    let mut proposal_id = 0;
    for rx in [&rx_tank, &rx_heal, &rx_dps1, &rx_dps2, &srx_dps3] {
        let (reason, slots, _, joined, _, _) = decode_update_status(&rx.try_recv().unwrap());
        assert_eq!(reason, LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP);
        assert!(joined);
        assert_eq!(
            slots,
            vec![lfg_store.get(slot_id).unwrap().entry_like_cpp()]
        );
        let (pid, state, count, responded) = decode_proposal_update(&rx.try_recv().unwrap());
        assert_eq!(state, LFG_PROPOSAL_INITIATING_LIKE_CPP);
        assert_eq!(count, 5);
        assert_eq!(responded, 0);
        proposal_id = pid;
    }
    assert_ne!(proposal_id, 0);

    // Partial accept by `dps1` -> ALL 5 receive `LfgProposalUpdate(responded = 1)`.
    dispatch_client_packet(
        &mut s_dps1,
        &catalogs,
        ClientOpcodes::DfProposalResponse,
        mk_df_proposal_response(dps1, proposal_id, true),
    )
    .await;
    for rx in [&rx_tank, &rx_heal, &srx_dps1, &rx_dps2, &rx_dps3] {
        let (pid, state, count, responded) = decode_proposal_update(&rx.try_recv().unwrap());
        assert_eq!((pid, state, count, responded), (proposal_id, 0, 5, 1));
    }

    // Decline by `dps2` -> ALL 5 receive `LfgProposalUpdate(FAILED = 1)`, decliner receives
    // `PROPOSAL_DECLINED (10)`, and the other 4 receive `ADDED_TO_QUEUE (13)`.
    dispatch_client_packet(
        &mut s_dps2,
        &catalogs,
        ClientOpcodes::DfProposalResponse,
        mk_df_proposal_response(dps2, proposal_id, false),
    )
    .await;
    let (_, decl_state, _, _) = decode_proposal_update(&srx_dps2.try_recv().unwrap());
    assert_eq!(decl_state, LFG_PROPOSAL_FAILED_LIKE_CPP);
    assert_eq!(
        decode_update_status(&srx_dps2.try_recv().unwrap()).0,
        LFG_UPDATETYPE_PROPOSAL_DECLINED_LIKE_CPP
    );
    for rx in [&rx_tank, &rx_heal, &rx_dps1, &rx_dps3] {
        assert_eq!(
            decode_proposal_update(&rx.try_recv().unwrap()).1,
            LFG_PROPOSAL_FAILED_LIKE_CPP
        );
        let (reason, _, _, joined, _, queued) = decode_update_status(&rx.try_recv().unwrap());
        assert_eq!(reason, LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP);
        assert!(joined && queued);
    }

    // Re-queue `dps2` -> new proposal forms; all 5 accept -> ALL 5 receive
    // `LfgProposalUpdate(SUCCESS = 2)`, `GROUP_FOUND (11)`, `REMOVED_FROM_QUEUE (8, party=true)`,
    // `REMOVED_FROM_QUEUE (8, party=false)`.
    dispatch_client_packet(
        &mut s_dps2,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(false, LFG_ROLE_DAMAGE_LIKE_CPP, &[slot_id]),
    )
    .await;
    let _ = srx_dps2.try_recv().unwrap(); // JoinResult
    let _ = srx_dps2.try_recv().unwrap(); // JOIN_QUEUE_INITIAL
    let _ = srx_dps2.try_recv().unwrap(); // QueueStatus
    let mut proposal2 = 0;
    for rx in [&rx_tank, &rx_heal, &rx_dps1, &srx_dps2, &rx_dps3] {
        assert_eq!(
            decode_update_status(&rx.try_recv().unwrap()).0,
            LFG_UPDATETYPE_PROPOSAL_BEGIN_LIKE_CPP
        );
        proposal2 = decode_proposal_update(&rx.try_recv().unwrap()).0;
    }
    assert_ne!(proposal2, proposal_id);

    for (sess, guid) in [
        (&mut s_tank, tank),
        (&mut s_heal, healer),
        (&mut s_dps1, dps1),
        (&mut s_dps2, dps2),
    ] {
        dispatch_client_packet(
            sess,
            &catalogs,
            ClientOpcodes::DfProposalResponse,
            mk_df_proposal_response(guid, proposal2, true),
        )
        .await;
        for rx in [
            &rx_tank, &rx_heal, &rx_dps1, &rx_dps2, &rx_dps3, &srx_tank, &srx_heal, &srx_dps1,
            &srx_dps2, &srx_dps3,
        ] {
            while rx.try_recv().is_ok() {}
        }
    }

    dispatch_client_packet(
        &mut s_dps3,
        &catalogs,
        ClientOpcodes::DfProposalResponse,
        mk_df_proposal_response(dps3, proposal2, true),
    )
    .await;
    for rx in [&rx_tank, &rx_heal, &rx_dps1, &rx_dps2, &srx_dps3] {
        let (_, state, _, _) = decode_proposal_update(&rx.try_recv().unwrap());
        assert_eq!(state, LFG_PROPOSAL_SUCCESS_LIKE_CPP);
        let (r1, _, p1, _, _, _) = decode_update_status(&rx.try_recv().unwrap());
        let (r2, _, p2, _, lg2, _) = decode_update_status(&rx.try_recv().unwrap());
        let (r3, _, p3, _, lg3, _) = decode_update_status(&rx.try_recv().unwrap());
        assert_eq!((r1, p1), (LFG_UPDATETYPE_GROUP_FOUND_LIKE_CPP, false));
        assert_eq!(
            (r2, p2, lg2),
            (LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP, true, false)
        );
        assert_eq!(
            (r3, p3, lg3),
            (LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP, false, false)
        );
    }

    for (sess, guid) in [
        (&mut s_tank, tank),
        (&mut s_heal, healer),
        (&mut s_dps1, dps1),
        (&mut s_dps2, dps2),
        (&mut s_dps3, dps3),
    ] {
        dispatch_client_packet(sess, &catalogs, ClientOpcodes::DfLeave, mk_df_leave(guid)).await;
    }
}

#[tokio::test]
async fn lfg_party_role_check_and_party_leave_fanout_with_cpp_enum_values() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let group_registry = Arc::new(GroupRegistry::new());

    let leader = ObjectGuid::create_player(1, 126_201);
    let mate = ObjectGuid::create_player(1, 126_202);
    let (h_leader, rx_leader, _cmd_leader) =
        register_player(&manager, &registry, leader, "Leader", 80, true);
    let (h_mate, rx_mate, _cmd_mate) = register_player(&manager, &registry, mate, "Mate", 80, true);

    let mut grp = GroupInfo::new(leader);
    grp.add_member(mate);
    let gid = grp.group_guid;
    group_registry.register_group_like_cpp(gid, grp);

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

    let slot_id = 12_660u32;
    let db2 = LfgDungeonsStore::from_entries([lfg_dungeon_entry(slot_id, 574, 70, 80, 0.0)]);
    let map_diff = MapDifficultyStore::from_entries([map_diff_entry(1, 574)]);
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::new(
        LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &map_diff,
            [],
            [],
            &QuestStore::default(),
        )
        .store,
    );

    // 1. Leader queues as group -> BOTH leader & mate receive `LfgRoleCheckUpdate(INITIALITING = 2)`.
    dispatch_client_packet(
        &mut s_leader,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(true, LFG_ROLE_TANK_LIKE_CPP, &[slot_id]),
    )
    .await;
    assert_eq!(
        decode_role_check_status(&srx_leader.try_recv().unwrap()),
        LFG_ROLECHECK_INITIALITING_LIKE_CPP
    );
    assert_eq!(LFG_ROLECHECK_INITIALITING_LIKE_CPP, 2);
    assert_eq!(
        decode_role_check_status(&rx_mate.try_recv().unwrap()),
        LFG_ROLECHECK_INITIALITING_LIKE_CPP
    );

    // 2. Mate accepts role -> BOTH receive `SMSG_ROLE_CHOSEN` BEFORE
    //    `LfgRoleCheckUpdate(FINISHED = 1)` + `LfgUpdateStatus(ADDED_TO_QUEUE = 13, is_party = true)`.
    dispatch_client_packet(
        &mut s_mate,
        &catalogs,
        ClientOpcodes::DfSetRoles,
        mk_df_set_roles(LFG_ROLE_HEALER_LIKE_CPP),
    )
    .await;
    assert_eq!(LFG_ROLECHECK_FINISHED_LIKE_CPP, 1);
    for rx in [&rx_leader, &srx_mate] {
        let chosen_raw = rx.try_recv().unwrap();
        assert_eq!(
            u16::from_le_bytes([chosen_raw[0], chosen_raw[1]]),
            ServerOpcodes::RoleChosen as u16
        );
        assert_eq!(
            decode_role_check_status(&rx.try_recv().unwrap()),
            LFG_ROLECHECK_FINISHED_LIKE_CPP
        );
        let (reason, _, is_party, joined, _, queued) =
            decode_update_status(&rx.try_recv().unwrap());
        assert_eq!(reason, LFG_UPDATETYPE_ADDED_TO_QUEUE_LIKE_CPP);
        assert!(is_party && joined && queued);
    }

    // 3. Leader leaves queue -> BOTH receive `LfgUpdateStatus(REMOVED_FROM_QUEUE = 8, is_party = true)`.
    dispatch_client_packet(
        &mut s_leader,
        &catalogs,
        ClientOpcodes::DfLeave,
        mk_df_leave(leader),
    )
    .await;
    for rx in [&srx_leader, &rx_mate] {
        let (reason, _, is_party, joined, lfg_joined, queued) =
            decode_update_status(&rx.try_recv().unwrap());
        assert_eq!(reason, LFG_UPDATETYPE_REMOVED_FROM_QUEUE_LIKE_CPP);
        assert!(is_party && !joined && !lfg_joined && !queued);
    }
}

#[tokio::test]
async fn df_join_rejects_gear_locked_random_dungeon_and_zero_group_random_like_cpp() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let group_registry = Arc::new(GroupRegistry::new());

    let p1 = ObjectGuid::create_player(1, 126_301);
    let (h1, _, _cmd1) = register_player(&manager, &registry, p1, "NakedLfg", 80, true);
    let (mut session, send_rx) = make_session(p1, h1, &manager, &registry, &group_registry, None);

    let mut beta_random = lfg_dungeon_entry(2470, -1, 80, 83, 200.0);
    beta_random.type_id = LFG_TYPE_RANDOM_LIKE_CPP;
    beta_random.difficulty_id = 0;
    beta_random.group_id = 175;

    // Even when a child dungeon in group 175 has required_item_level = 0, parent random 2470's
    // own gear gate (200) must not be bypassed by child expansion.
    let mut beta_child = lfg_dungeon_entry(2471, 574, 80, 83, 0.0);
    beta_child.group_id = 175;

    let mut zero_group_random = lfg_dungeon_entry(9260, -1, 80, 83, 0.0);
    zero_group_random.type_id = LFG_TYPE_RANDOM_LIKE_CPP;
    zero_group_random.difficulty_id = 0;
    zero_group_random.group_id = 0;

    let db2 = LfgDungeonsStore::from_entries([beta_random, beta_child, zero_group_random]);
    let map_diff = MapDifficultyStore::from_entries([map_diff_entry(1, 574)]);
    let lfg_store = Arc::new(
        LfgDungeonStoreLikeCpp::from_sources_like_cpp(
            &db2,
            &map_diff,
            [LfgDungeonTemplateRowLikeCpp {
                dungeon_id: 2470,
                position_x: 0.0,
                position_y: 0.0,
                position_z: 0.0,
                orientation: 0.0,
                required_item_level: 200,
            }],
            [],
            &QuestStore::default(),
        )
        .store,
    );
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.lfg_dungeons = Arc::clone(&lfg_store);

    // 1. Gear-locked random dungeon 2470 (Beta, ilvl 200 at player ilvl 0) -> NO_SLOTS with parent lock.
    let beta_slot = lfg_store.get(2470).unwrap().entry_like_cpp();
    dispatch_client_packet(
        &mut session,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(false, LFG_ROLE_DAMAGE_LIKE_CPP, &[beta_slot]),
    )
    .await;
    let (result, black_list) = decode_join_result_with_blacklist(
        &send_rx.try_recv().expect("gear-locked random join result"),
    );
    assert_eq!(result, LFG_JOIN_NO_SLOTS_LIKE_CPP);
    assert_eq!(
        black_list,
        vec![(
            Some(p1),
            vec![(
                beta_slot,
                LFG_LOCKSTATUS_TOO_LOW_GEAR_SCORE_LIKE_CPP,
                200,
                0,
                0,
            )],
        )]
    );

    // 2. Random dungeon with group == 0 must not expand cached_by_random[0] (all dungeons).
    let zero_group_slot = lfg_store.get(9260).unwrap().entry_like_cpp();
    dispatch_client_packet(
        &mut session,
        &catalogs,
        ClientOpcodes::DfJoin,
        mk_df_join(false, LFG_ROLE_DAMAGE_LIKE_CPP, &[zero_group_slot]),
    )
    .await;
    let (result, black_list) = decode_join_result_with_blacklist(
        &send_rx.try_recv().expect("zero-group random join result"),
    );
    assert_eq!(result, LFG_JOIN_NO_SLOTS_LIKE_CPP);
    assert!(black_list.is_empty());
}
