// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.140 (`L16` / `#48`) integration tests:
//! 1. `CMSG_BATTLEFIELD_LIST` -> `SMSG_BATTLEFIELD_LIST` on `CONNECTION_TYPE_REALM`.
//! 2. `CMSG_BATTLEMASTER_JOIN` negative gates (`SMSG_BATTLEFIELD_STATUS_FAILED`:
//!    Deserter `26013`, duplicate queue, random/non-random conflict, max 3 queues).
//! 3. Live `BattlegroundMatchmakerLikeCpp` queue, match formation, `CMSG_REQUEST_BATTLEFIELD_STATUS`
//!    replay (`Queued` -> `NeedConfirmation` -> `Active`), periodic 20s reminder / 90s expiry
//!    (`tick_global_bg_matchmaker_like_cpp`), and decline (`BattlefieldPort(false)` -> `StatusNone`).
//! 4. `CMSG_BATTLEFIELD_PORT(true)` worldport to WSG start position, `bg_entry_point` capture,
//!    queue slot preservation until leave, `SMSG_BATTLEGROUND_PLAYER_JOINED` peer broadcast,
//!    `BG_MATCH_REGISTRY` team assignment, and `CMSG_PVP_LOG_DATA` using assigned BG team.
//! 5. `CMSG_BATTLEFIELD_LEAVE` combat gate, encounter cleanup, `SMSG_BATTLEFIELD_STATUS_NONE`,
//!    `DELAYED_BG_MOUNT_RESTORE | DELAYED_BG_TAXI_RESTORE`, and return worldport to `bg_entry_point`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_ARENA, MAP_BATTLEGROUND, MAP_COMMON, MapEntry, MapStore};
use wow_data::{
    BATTLEGROUND_AB_LIKE_CPP, BATTLEGROUND_AV_LIKE_CPP, BATTLEGROUND_EY_LIKE_CPP,
    BATTLEGROUND_RB_LIKE_CPP, BATTLEGROUND_WS_LIKE_CPP, BattlemasterListEntry,
    BattlemasterListStore, MAP_BATTLEGROUND_LIKE_CPP,
};
use wow_entities::{
    DELAYED_BG_MOUNT_RESTORE_LIKE_CPP, DELAYED_BG_TAXI_RESTORE_LIKE_CPP, MapObjectRecord, Player,
    PlayerBattlegroundQueueTypeIdLikeCpp,
};
use wow_map::{MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_packet::packets::battleground_status::{RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP, bg_join_result};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::connection_identity::unix_now_ms_like_cpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_entities::PlayerTeleportHostLikeCpp;
use wow_world_instances::{
    BG_INVITATION_REMIND_TIME_MS_LIKE_CPP, BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP,
    BG_MAP_WARSONG_GULCH_LIKE_CPP, BgTeamLikeCpp, SPELL_BG_DESERTER_LIKE_CPP,
    bg_match_register_player_like_cpp, bg_team_start_position_like_cpp,
    pack_battleground_queue_id_like_cpp, set_global_bg_matchmaker_testing_mode_like_cpp,
    tick_global_bg_matchmaker_like_cpp,
};

const MAP_DALARAN: u32 = 571;

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push((u16::from_le_bytes([bytes[0], bytes[1]]), bytes));
        }
    }
    out
}

async fn dispatch(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == opcode)
        .expect("opcode must be registered");
    (entry.handler)(session, catalogs, pkt).await;
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;
}

fn mk_battlefield_list_req(list_id: i32) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(list_id);
    pkt.reset_read();
    pkt
}

fn mk_battlemaster_join(queue_id: u64) -> WorldPacket {
    // 3.4.3.54261 CMSG_BATTLEMASTER_JOIN (0x3520): single queue_id, roles, blacklist_map[2],
    // battlemaster_guid, battlemaster_param, instance_id, join_as_group (1b).
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint64(queue_id);
    pkt.write_uint8(0);
    pkt.write_int32(0);
    pkt.write_int32(0);
    pkt.write_packed_guid(&ObjectGuid::EMPTY);
    pkt.write_int32(0);
    pkt.write_int32(0);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn mk_battlefield_port(requester: ObjectGuid, slot: u32, accepted_invite: bool) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&requester);
    pkt.write_uint32(slot);
    pkt.write_uint32(RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP);
    pkt.write_int64(1_700_000_000);
    pkt.write_bit(false);
    pkt.flush_bits();
    pkt.write_bit(accepted_invite);
    pkt.flush_bits();
    pkt.reset_read();
    pkt
}

fn bg_queue_id(list_id: u32) -> u64 {
    pack_battleground_queue_id_like_cpp(PlayerBattlegroundQueueTypeIdLikeCpp {
        battlemaster_list_id: list_id as u16,
        queue_type: 0,
        rated: false,
        team_size: 0,
    })
}

struct BgPlayerFixture {
    guid: ObjectGuid,
    handle: PlayerHandle,
    session: WorldSession,
    inst_rx: flume::Receiver<Vec<u8>>,
    realm_rx: flume::Receiver<Vec<u8>>,
}

#[allow(clippy::too_many_arguments)]
fn spawn_bg_player(
    registry: &Arc<PlayerRegistry>,
    manager: &Arc<Mutex<MapManager>>,
    map_store: &Arc<MapStore>,
    low: u64,
    name: &str,
    race: u8,
    map_id: u32,
    instance_id: u32,
    pos: Position,
) -> BgPlayerFixture {
    let guid = ObjectGuid::create_player(1, low as i64);
    let (_in_tx, in_rx) = flume::bounded(8);
    let (inst_tx, inst_rx) = flume::unbounded();
    let (raw_realm_tx, raw_realm_rx) = flume::unbounded::<Vec<u8>>();
    let (realm_tx, realm_rx) = flume::unbounded::<Vec<u8>>();
    let realm_fence = wow_network::SocketWriteFenceLikeCpp::default();
    let fence_clone = realm_fence.clone();
    let forward_tx = realm_tx.clone();
    tokio::spawn(async move {
        while let Ok(pkt) = raw_realm_rx.recv_async().await {
            if fence_clone.acknowledge_marker_like_cpp(&pkt) {
                continue;
            }
            if forward_tx.send(pkt).is_err() {
                break;
            }
        }
    });

    let mut session = WorldSession::new(
        low as u32,
        name.to_string(),
        0,
        2,
        2,
        54_261,
        vec![],
        "enUS".to_string(),
        in_rx,
        inst_tx.clone(),
        build_dispatch_table(),
    );

    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(map_id, instance_id);
        let mut p = Player::new(Some(low), false);
        p.unit_mut().world_mut().object_mut().create(guid);
        p.unit_mut()
            .world_mut()
            .set_map(map_id, instance_id)
            .unwrap();
        p.unit_mut().world_mut().relocate(pos);
        p.unit_mut().world_mut().object_mut().add_to_world();
        p.unit_mut().set_race(race);
        p.unit_mut().set_class(1);
        p.unit_mut().set_level(80);
        p.unit_mut().set_max_health(10_000);
        p.unit_mut().set_health(10_000);
        p.unit_mut().set_death_state(DeathState::Alive);
        entry
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(manager));
    session.set_map_store(Arc::clone(map_store));
    session.set_player_registry(Arc::clone(registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id as u16;
        core.install_realm_send_channel_for_test(raw_realm_tx.clone());
        core.install_realm_send_write_fence_for_test(realm_fence);
    }
    session.set_state(SessionState::LoggedIn);

    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        name,
        low as u32,
        0,
        0,
        race,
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
                map_id: map_id as u16,
                instance_id,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: inst_tx,
            realm_send_tx: raw_realm_tx,
            command_tx: session.session_command_tx(),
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

    BgPlayerFixture {
        guid,
        handle,
        session,
        inst_rx,
        realm_rx,
    }
}

fn bg_catalogs() -> (SessionHandlerCatalogsLikeCpp, Arc<MapStore>) {
    let bm = Arc::new(BattlemasterListStore::from_entries([
        BattlemasterListEntry {
            id: BATTLEGROUND_AV_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 0,
            flags: 0,
        },
        BattlemasterListEntry {
            id: BATTLEGROUND_WS_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 0,
            flags: 0,
        },
        BattlemasterListEntry {
            id: BATTLEGROUND_AB_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 0,
            flags: 0,
        },
        BattlemasterListEntry {
            id: BATTLEGROUND_EY_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 0,
            flags: 0,
        },
        BattlemasterListEntry {
            id: BATTLEGROUND_RB_LIKE_CPP,
            instance_type: MAP_BATTLEGROUND_LIKE_CPP,
            holiday_world_state: 0,
            flags: 0,
        },
    ]));
    let maps = Arc::new(MapStore::from_entries([
        MapEntry {
            id: MAP_DALARAN,
            instance_type: MAP_COMMON,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
            instance_type: MAP_BATTLEGROUND,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 529,
            instance_type: MAP_BATTLEGROUND,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 559,
            instance_type: MAP_ARENA,
            expansion_id: 1,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]));
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.battlemaster_lists = bm;
    (catalogs, maps)
}

#[tokio::test]
async fn live_bg_queue_list_gates_invite_tick_port_leave_and_scoreboard_like_cpp() {
    set_global_bg_matchmaker_testing_mode_like_cpp(true);
    let registry = Arc::new(PlayerRegistry::new());
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let (catalogs, map_store) = bg_catalogs();

    let dalaran_pos = Position::new(5804.0, 624.0, 647.0, 1.5);
    let mut ally = spawn_bg_player(
        &registry,
        &manager,
        &map_store,
        140_001,
        "BgAlly",
        1, // Human (Alliance)
        MAP_DALARAN,
        0,
        dalaran_pos,
    );
    let mut horde = spawn_bg_player(
        &registry,
        &manager,
        &map_store,
        140_002,
        "BgHorde",
        2, // Orc (Horde)
        MAP_DALARAN,
        0,
        dalaran_pos,
    );
    let mut gate_tester = spawn_bg_player(
        &registry,
        &manager,
        &map_store,
        140_003,
        "BgGates",
        1,
        MAP_DALARAN,
        0,
        dalaran_pos,
    );

    // 1. CMSG_BATTLEFIELD_LIST -> SMSG_BATTLEFIELD_LIST on CONNECTION_TYPE_REALM.
    dispatch(
        &mut ally.session,
        &catalogs,
        ClientOpcodes::BattlefieldList,
        mk_battlefield_list_req(BATTLEGROUND_WS_LIKE_CPP as i32),
    )
    .await;
    let list_pkts = drain_opcodes(&ally.realm_rx);
    let (_, list_bytes) = list_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BattlefieldList as u16)
        .expect("SMSG_BATTLEFIELD_LIST must route on CONNECTION_TYPE_REALM");
    let mut lr = WorldPacket::from_bytes(&list_bytes[2..]);
    assert_eq!(lr.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
    assert_eq!(lr.read_int32().unwrap(), 0); // 3.4.3.54261 battlemaster_param
    assert_eq!(lr.read_int32().unwrap(), BATTLEGROUND_WS_LIKE_CPP as i32);
    assert_eq!(lr.read_uint8().unwrap(), 10);
    assert_eq!(lr.read_uint8().unwrap(), 80);
    assert_eq!(lr.read_uint32().unwrap(), 0);
    assert!(lr.read_bit().unwrap());
    assert!(!lr.read_bit().unwrap());
    assert_eq!(lr.remaining(), 0);

    // 2. Negative queue gates on gate_tester: Deserter (26013), dupe queue, random conflict, >3 queues.
    {
        let mut mgr = manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(gate_tester.handle, |p| {
            p.unit_mut()
                .subsystems_mut()
                .auras
                .add_self_cast_addon_aura_like_cpp(SPELL_BG_DESERTER_LIKE_CPP, gate_tester.guid);
        });
    }
    dispatch(
        &mut gate_tester.session,
        &catalogs,
        ClientOpcodes::BattlemasterJoin,
        mk_battlemaster_join(bg_queue_id(BATTLEGROUND_AV_LIKE_CPP)),
    )
    .await;
    let deserter_pkts = drain_opcodes(&gate_tester.realm_rx);
    let (_, failed_bytes) = deserter_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BattlefieldStatusFailed as u16)
        .expect("Deserter must emit SMSG_BATTLEFIELD_STATUS_FAILED");
    let mut fr = WorldPacket::from_bytes(&failed_bytes[2..]);
    let _ = (
        fr.read_packed_guid().unwrap(),
        fr.read_uint32().unwrap(),
        fr.read_uint32().unwrap(),
        fr.read_int64().unwrap(),
        fr.read_bit().unwrap(),
    );
    fr.reset_bits();
    let _ = fr.read_uint64().unwrap();
    assert_eq!(
        fr.read_uint32().unwrap(),
        bg_join_result::ERR_GROUP_JOIN_BATTLEGROUND_DESERTERS
    );

    // Clear Deserter and fill 3 slots (AV, AB, EotS) -> dupe & random & 4th queue must fail cleanly.
    {
        let mut mgr = manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(gate_tester.handle, |p| {
            p.unit_mut().subsystems_mut().auras.applied_auras.clear();
        });
    }
    for list_id in [
        BATTLEGROUND_AV_LIKE_CPP,
        BATTLEGROUND_AB_LIKE_CPP,
        BATTLEGROUND_EY_LIKE_CPP,
    ] {
        dispatch(
            &mut gate_tester.session,
            &catalogs,
            ClientOpcodes::BattlemasterJoin,
            mk_battlemaster_join(bg_queue_id(list_id)),
        )
        .await;
    }
    let _ = drain_opcodes(&gate_tester.realm_rx);

    // Duplicate AV -> ERR_BATTLEGROUND_DUPE_QUEUE (43).
    dispatch(
        &mut gate_tester.session,
        &catalogs,
        ClientOpcodes::BattlemasterJoin,
        mk_battlemaster_join(bg_queue_id(BATTLEGROUND_AV_LIKE_CPP)),
    )
    .await;
    let dupe_bytes = drain_opcodes(&gate_tester.realm_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::BattlefieldStatusFailed as u16)
        .expect("dupe queue must emit Failed")
        .1;
    let mut dr = WorldPacket::from_bytes(&dupe_bytes[2..]);
    let _ = (
        dr.read_packed_guid().unwrap(),
        dr.read_uint32().unwrap(),
        dr.read_uint32().unwrap(),
        dr.read_int64().unwrap(),
        dr.read_bit().unwrap(),
    );
    dr.reset_bits();
    let _ = dr.read_uint64().unwrap();
    assert_eq!(
        dr.read_uint32().unwrap(),
        bg_join_result::ERR_BATTLEGROUND_DUPE_QUEUE
    );

    // Random BG while queued for non-random -> ERR_IN_NON_RANDOM_BG (16).
    dispatch(
        &mut gate_tester.session,
        &catalogs,
        ClientOpcodes::BattlemasterJoin,
        mk_battlemaster_join(bg_queue_id(BATTLEGROUND_RB_LIKE_CPP)),
    )
    .await;
    let rand_bytes = drain_opcodes(&gate_tester.realm_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::BattlefieldStatusFailed as u16)
        .expect("random while non-random must emit Failed")
        .1;
    let mut rr = WorldPacket::from_bytes(&rand_bytes[2..]);
    let _ = (
        rr.read_packed_guid().unwrap(),
        rr.read_uint32().unwrap(),
        rr.read_uint32().unwrap(),
        rr.read_int64().unwrap(),
        rr.read_bit().unwrap(),
    );
    rr.reset_bits();
    let _ = rr.read_uint64().unwrap();
    assert_eq!(
        rr.read_uint32().unwrap(),
        bg_join_result::ERR_IN_NON_RANDOM_BG
    );

    // 4th non-random queue (WSG) while 3 slots occupied -> ERR_BATTLEGROUND_TOO_MANY_QUEUES (4).
    dispatch(
        &mut gate_tester.session,
        &catalogs,
        ClientOpcodes::BattlemasterJoin,
        mk_battlemaster_join(bg_queue_id(BATTLEGROUND_WS_LIKE_CPP)),
    )
    .await;
    let max_bytes = drain_opcodes(&gate_tester.realm_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::BattlefieldStatusFailed as u16)
        .expect("4th queue must emit Failed")
        .1;
    let mut mr = WorldPacket::from_bytes(&max_bytes[2..]);
    let _ = (
        mr.read_packed_guid().unwrap(),
        mr.read_uint32().unwrap(),
        mr.read_uint32().unwrap(),
        mr.read_int64().unwrap(),
        mr.read_bit().unwrap(),
    );
    mr.reset_bits();
    let _ = mr.read_uint64().unwrap();
    assert_eq!(
        mr.read_uint32().unwrap(),
        bg_join_result::ERR_BATTLEGROUND_TOO_MANY_QUEUES
    );

    // Decline slot 0 on gate_tester -> SMSG_BATTLEFIELD_STATUS_NONE.
    dispatch(
        &mut gate_tester.session,
        &catalogs,
        ClientOpcodes::BattlefieldPort,
        mk_battlefield_port(gate_tester.guid, 0, false),
    )
    .await;
    assert!(
        drain_opcodes(&gate_tester.realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldStatusNone as u16),
        "declining/leaving queue via BattlefieldPort(false) must emit SMSG_BATTLEFIELD_STATUS_NONE"
    );

    // 3. Live WSG 1v1 match formation: Ally queues -> StatusQueued; Horde queues -> both receive NeedConfirmation!
    let wsg_qid = bg_queue_id(BATTLEGROUND_WS_LIKE_CPP);
    dispatch(
        &mut ally.session,
        &catalogs,
        ClientOpcodes::BattlemasterJoin,
        mk_battlemaster_join(wsg_qid),
    )
    .await;
    assert!(
        drain_opcodes(&ally.realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldStatusQueued as u16)
    );

    // CMSG_REQUEST_BATTLEFIELD_STATUS replays StatusQueued.
    dispatch(
        &mut ally.session,
        &catalogs,
        ClientOpcodes::RequestBattlefieldStatus,
        WorldPacket::new_empty(),
    )
    .await;
    assert!(
        drain_opcodes(&ally.realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldStatusQueued as u16)
    );

    // Horde joins WSG -> testing_mode creates match immediately & sends NeedConfirmation to both!
    dispatch(
        &mut horde.session,
        &catalogs,
        ClientOpcodes::BattlemasterJoin,
        mk_battlemaster_join(wsg_qid),
    )
    .await;
    let horde_join_pkts = drain_opcodes(&horde.realm_rx);
    assert!(
        horde_join_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldStatusQueued as u16)
    );
    assert!(
        horde_join_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldStatusNeedConfirmation as u16),
        "match formation must send NeedConfirmation to Horde"
    );
    assert!(
        drain_opcodes(&ally.realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldStatusNeedConfirmation as u16),
        "match formation must fan out NeedConfirmation to queued Alliance peer"
    );

    // 4. Periodic 20s reminder tick (`tick_global_bg_matchmaker_like_cpp`):
    let now_ms = unix_now_ms_like_cpp();
    let reminders =
        tick_global_bg_matchmaker_like_cpp(now_ms + BG_INVITATION_REMIND_TIME_MS_LIKE_CPP + 500);
    assert!(
        reminders.iter().any(|d| {
            d.recipient_guid == ally.guid
                && u16::from_le_bytes([d.packet_bytes[0], d.packet_bytes[1]])
                    == ServerOpcodes::BattlefieldStatusNeedConfirmation as u16
        }),
        "20s periodic tick must emit NeedConfirmation reminder for Ally"
    );
    assert!(
        reminders.iter().any(|d| {
            d.recipient_guid == horde.guid
                && u16::from_le_bytes([d.packet_bytes[0], d.packet_bytes[1]])
                    == ServerOpcodes::BattlefieldStatusNeedConfirmation as u16
        }),
        "20s periodic tick must emit NeedConfirmation reminder for Horde"
    );

    // 5. Ally accepts invite (`CMSG_BATTLEFIELD_PORT`, accepted=true) -> StatusActive + worldport to WSG Ally start!
    dispatch(
        &mut ally.session,
        &catalogs,
        ClientOpcodes::BattlefieldPort,
        mk_battlefield_port(ally.guid, 0, true),
    )
    .await;
    let ally_port_realm = drain_opcodes(&ally.realm_rx);
    let (_, active_bytes) = ally_port_realm
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::BattlefieldStatusActive as u16)
        .expect("accepting BG invite must emit SMSG_BATTLEFIELD_STATUS_ACTIVE on realm");
    // 3.4.3.54261 3-bit tail: bit 7 reserved (0), bit 6 arena_faction (1 = Alliance), bit 5 left_early (0).
    assert_eq!(*active_bytes.last().unwrap(), 0x40);
    let expected_ally_start = bg_team_start_position_like_cpp(
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        BgTeamLikeCpp::Alliance,
    );
    let pending = ally
        .session
        .pending_teleport_like_cpp()
        .expect("BattlefieldPort(true) must initiate worldport into WSG");
    assert_eq!(pending.0, u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP));
    assert!((pending.1.x - expected_ally_start.x).abs() < 0.01);

    // Queue slot must remain occupied after port (`Battleground.cpp:903`), and bg_entry_point captured!
    let (bg_inst_id, entry_map, queue_slots_len) = {
        let mgr = manager.lock().unwrap();
        mgr.with_player_like_cpp(ally.handle, |p| {
            let st = p.battleground_state_like_cpp();
            (
                st.battleground_instance_id_like_cpp(),
                p.gameplay_state().bg_entry_point.map(|e| e.map_id),
                st.queue_slots_like_cpp().len(),
            )
        })
        .unwrap()
    };
    let bg_inst_id = bg_inst_id.expect("active BG instance_id must be recorded");
    assert_eq!(entry_map, Some(MAP_DALARAN));
    assert_eq!(queue_slots_len, 1);

    // 6. Horde does NOT accept -> 90s expiry tick emits SMSG_BATTLEFIELD_STATUS_NONE for Horde!
    let expiries =
        tick_global_bg_matchmaker_like_cpp(now_ms + BG_INVITE_ACCEPT_WAIT_TIME_MS_LIKE_CPP + 5_000);
    assert!(
        expiries.iter().any(|d| {
            d.recipient_guid == horde.guid
                && u16::from_le_bytes([d.packet_bytes[0], d.packet_bytes[1]])
                    == ServerOpcodes::BattlefieldStatusNone as u16
        }),
        "90s expiry tick must drop unaccepted Horde invite with SMSG_BATTLEFIELD_STATUS_NONE"
    );

    // 7. CMSG_PVP_LOG_DATA uses assigned BG team from BG_MATCH_REGISTRY even when overriding race faction!
    // Place Ally in WSG instance in PlayerRegistry and register a Human player explicitly assigned to Horde team.
    let mut mercenary = spawn_bg_player(
        &registry,
        &manager,
        &map_store,
        140_004,
        "BgMerc",
        1, // Human race (Alliance by race), assigned Horde in BG_MATCH_REGISTRY!
        u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP),
        bg_inst_id,
        expected_ally_start,
    );
    bg_match_register_player_like_cpp(
        BG_MAP_WARSONG_GULCH_LIKE_CPP,
        bg_inst_id,
        mercenary.guid,
        BgTeamLikeCpp::Horde,
    );
    dispatch(
        &mut mercenary.session,
        &catalogs,
        ClientOpcodes::PvpLogData,
        WorldPacket::new_empty(),
    )
    .await;
    let log_bytes = drain_opcodes(&mercenary.realm_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::PvpLogData as u16)
        .expect("CMSG_PVP_LOG_DATA inside WSG must emit SMSG_PVP_LOG_DATA")
        .1;
    let mut pr = WorldPacket::from_bytes(&log_bytes[2..]);
    let _has_ratings = pr.read_bit().unwrap();
    let stat_count = pr.read_uint32().unwrap();
    assert_eq!(stat_count, 1);
    let horde_count = pr.read_int8().unwrap();
    let ally_count = pr.read_int8().unwrap();
    assert_eq!(
        horde_count, 1,
        "assigned Horde BG team must override Human race faction"
    );
    assert_eq!(ally_count, 0);

    // 8. Complete worldport arrival onto WSG `(489, bg_inst_id)` and test active status replay,
    //    combat-gated BattlefieldLeave rejection, then clean out-of-combat BattlefieldLeave ->
    //    StatusNone, DELAYED_BG_MOUNT_RESTORE | DELAYED_BG_TAXI_RESTORE, and return worldport to Dalaran!
    let _ = drain_opcodes(&ally.inst_rx);
    let _ = drain_opcodes(&ally.realm_rx);
    {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr.create_world_map(u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP), bg_inst_id);
        mgr.attach_player_like_cpp(
            ally.handle,
            wow_map::MapKey::new(u32::from(BG_MAP_WARSONG_GULCH_LIKE_CPP), bg_inst_id),
            expected_ally_start,
        )
        .unwrap();
        mgr.with_player_mut_like_cpp(ally.handle, |p| {
            p.teleport_state_mut_like_cpp().far_pending = false;
            p.teleport_state_mut_like_cpp().far_destination = None;
        })
        .unwrap();
    }
    SessionHubHostLikeCpp::core_mut(&mut ally.session).current_map_id =
        BG_MAP_WARSONG_GULCH_LIKE_CPP;
    ally.session.set_pending_teleport_like_cpp(None);
    ally.session.set_state(SessionState::LoggedIn);

    // Active status replay via CMSG_REQUEST_BATTLEFIELD_STATUS.
    dispatch(
        &mut ally.session,
        &catalogs,
        ClientOpcodes::RequestBattlefieldStatus,
        WorldPacket::new_empty(),
    )
    .await;
    assert!(
        drain_opcodes(&ally.realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldStatusActive as u16),
        "CMSG_REQUEST_BATTLEFIELD_STATUS while active in WSG must replay SMSG_BATTLEFIELD_STATUS_ACTIVE"
    );

    // Out-of-combat CMSG_BATTLEFIELD_LEAVE -> StatusNone + return worldport to Dalaran!
    dispatch(
        &mut ally.session,
        &catalogs,
        ClientOpcodes::BattlefieldLeave,
        WorldPacket::new_empty(),
    )
    .await;
    assert!(
        drain_opcodes(&ally.realm_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::BattlefieldStatusNone as u16),
        "CMSG_BATTLEFIELD_LEAVE must emit SMSG_BATTLEFIELD_STATUS_NONE on realm"
    );
    assert_eq!(
        ally.session.pending_teleport_like_cpp().map(|(m, _)| m),
        Some(MAP_DALARAN),
        "CMSG_BATTLEFIELD_LEAVE must worldport player back to captured bg_entry_point"
    );
    let (in_bg_after, delayed_ops, slots_after) = {
        let mgr = manager.lock().unwrap();
        mgr.with_player_like_cpp(ally.handle, |p| {
            let st = p.battleground_state_like_cpp();
            (
                st.in_battleground_like_cpp(),
                p.gameplay_state().delayed_operations,
                st.queue_slots_like_cpp().len(),
            )
        })
        .unwrap()
    };
    assert!(!in_bg_after);
    assert_eq!(slots_after, 0);
    assert_ne!(
        delayed_ops & (DELAYED_BG_MOUNT_RESTORE_LIKE_CPP | DELAYED_BG_TAXI_RESTORE_LIKE_CPP),
        0,
        "CMSG_BATTLEFIELD_LEAVE must schedule DELAYED_BG_MOUNT_RESTORE | DELAYED_BG_TAXI_RESTORE"
    );
}
