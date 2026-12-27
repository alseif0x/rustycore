// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.235 end-to-end integration tests:
//! 1. Periodic `World::Update` operations (`WUPDATE_UPTIME`, `WUPDATE_CLEANDB`,
//!    `WUPDATE_AUTOBROADCAST` weighted selection + center modes 0/1/2, `WUPDATE_DELETECHARS`,
//!    and `ShutdownServ` countdown + cooperative stop trigger).
//! 2. Full RBAC GM Command Pack 3 (`.server {shutdown,restart,idleshutdown,idlerestart,motd,set motd,info}`,
//!    `.announce`, `.gmannounce`, `.notify`, `.gmnotify`, `.list {creature,item,object,auras}`,
//!    `.reset {level,spells,stats,talents,all}`, `.pinfo` [RBAC 48], `.mutehistory`,
//!    `.possess`/`.unpossess`, `.bindsight`/`.unbindsight`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{MapEntry, MapStore};
use wow_entities::{Creature, GameObject, Item, MapObjectRecord, Player};
use wow_instances::InstanceLockMgr;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_persistence::{
    AccountMuteHistoryRowLikeCpp, AccountPinfoRowLikeCpp, AutobroadcastRowLikeCpp,
    PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp, WorldOpsPersistencePortLikeCpp,
};
use wow_social::guild::GuildRegistry;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world::{WorldOpsMaintenanceScheduleLikeCpp, run_world_ops_maintenance_step_like_cpp};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{DurableCreatureRuntimeCommandsLikeCpp, SessionCommand};
use wow_world_core::world_ops_runtime::{
    RESTART_EXIT_CODE_LIKE_CPP, SHUTDOWN_MASK_RESTART_LIKE_CPP, WorldOpsScheduleConfigLikeCpp,
    global_world_ops_control_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_OPS_TEST_MUTEX: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
struct RecordingWorldOpsPort {
    uptime_calls: Mutex<Vec<(u32, u32, u32, u16)>>,
    clean_log_calls: Mutex<Vec<(u32, u32, u32)>>,
    delete_char_calls: Mutex<Vec<i64>>,
    autobroadcast_loads: Mutex<Vec<i32>>,
    autobroadcasts: Mutex<Vec<AutobroadcastRowLikeCpp>>,
    mute_history: Mutex<Vec<AccountMuteHistoryRowLikeCpp>>,
    pinfo_row: Mutex<Option<AccountPinfoRowLikeCpp>>,
}

impl WorldOpsPersistencePortLikeCpp for RecordingWorldOpsPort {
    fn update_uptime_players_like_cpp(
        &self,
        realm_id: u32,
        start_time_unix: u32,
        uptime_secs: u32,
        max_players: u16,
    ) -> PersistenceFutureLikeCpp<'_, PersistenceOutcomeLikeCpp> {
        self.uptime_calls.lock().unwrap().push((
            realm_id,
            start_time_unix,
            uptime_secs,
            max_players,
        ));
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn load_autobroadcasts_like_cpp(
        &self,
        realm_id: i32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<AutobroadcastRowLikeCpp>, String>> {
        self.autobroadcast_loads.lock().unwrap().push(realm_id);
        let rows = self.autobroadcasts.lock().unwrap().clone();
        Box::pin(async move { Ok(rows) })
    }

    fn delete_old_logs_like_cpp(
        &self,
        clear_time_secs: u32,
        now_unix_secs: u32,
        realm_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        self.clean_log_calls
            .lock()
            .unwrap()
            .push((clear_time_secs, now_unix_secs, realm_id));
        Box::pin(async { Ok(7) })
    }

    fn delete_old_characters_like_cpp(
        &self,
        delete_before_unix: i64,
    ) -> PersistenceFutureLikeCpp<'_, Result<u64, String>> {
        self.delete_char_calls
            .lock()
            .unwrap()
            .push(delete_before_unix);
        Box::pin(async { Ok(3) })
    }

    fn query_account_mute_history_like_cpp(
        &self,
        _account_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<AccountMuteHistoryRowLikeCpp>, String>> {
        let rows = self.mute_history.lock().unwrap().clone();
        Box::pin(async move { Ok(rows) })
    }

    fn query_account_pinfo_like_cpp(
        &self,
        _account_id: u32,
        _realm_id: i32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<AccountPinfoRowLikeCpp>, String>> {
        let row = self.pinfo_row.lock().unwrap().clone();
        Box::pin(async move { Ok(row) })
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    guilds: &Arc<GuildRegistry>,
    lock_mgr: &Arc<RwLock<InstanceLockMgr>>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    security: u8,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<SessionCommand>,
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(0, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        player
            .gameplay_state_mut()
            .world_local
            .set_zone_id_like_cpp(1519);
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(0, 0).is_none() {
            g.create_world_map(0, 0);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        security,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }])));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.directory.guild_registry = Some(Arc::clone(guilds));
        core.instance_lock_mgr = Some(Arc::clone(lock_mgr));
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let mut identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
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
    identity.security = security;
    identity.can_be_game_master = security > 0;
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: 0,
                instance_id: 0,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: tx_inst,
            realm_send_tx: tx_realm,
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
    (session, rx_inst, rx_realm, cmd_rx, guid)
}

fn chat_say_packet(text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    w.write_int32(7);
    w.write_bits(text.len() as u32, 11);
    w.write_bit(false);
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::ChatMessageSay as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, String)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            let op = u16::from_le_bytes([bytes[0], bytes[1]]);
            let text: String = bytes[2..]
                .iter()
                .map(|&b| {
                    if b.is_ascii_graphic() || b == b' ' {
                        b as char
                    } else {
                        '\n'
                    }
                })
                .collect();
            out.push((op, text));
        }
    }
    out
}

async fn run_gm_cmd(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    rx_inst: &flume::Receiver<Vec<u8>>,
    cmd_text: &str,
) -> String {
    while rx_inst.try_recv().is_ok() {}
    let entry = registered_handler_entries_like_cpp()
        .into_iter()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageSay)
        .unwrap();
    (entry.handler)(session, catalogs, chat_say_packet(cmd_text)).await;
    drain_opcodes(rx_inst)
        .into_iter()
        .filter(|(op, _)| *op == ServerOpcodes::Chat as u16)
        .map(|(_, text)| text)
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn world_ops_maintenance_timers_autobroadcast_and_shutdown_countdown_p2_235() {
    let _guard = GLOBAL_OPS_TEST_MUTEX.lock().await;
    let ops = global_world_ops_control_like_cpp();
    ops.reset_for_tests_like_cpp();
    ops.set_start_time_unix_secs_like_cpp(1_700_000_000);

    let port = Arc::new(RecordingWorldOpsPort::default());
    port.autobroadcasts
        .lock()
        .unwrap()
        .push(AutobroadcastRowLikeCpp {
            id: 1,
            weight: 10,
            text: "Welcome to RustyCore 3.4.3!".into(),
        });
    ops.install_persistence_port_like_cpp(Some(
        Arc::clone(&port) as Arc<dyn WorldOpsPersistencePortLikeCpp>
    ));

    let p1 = ObjectGuid::create_player(0, 235_001);
    let p2 = ObjectGuid::create_player(0, 235_002);
    let mut sched = WorldOpsMaintenanceScheduleLikeCpp::new_at_like_cpp(1_700_000_000);
    let cfg = WorldOpsScheduleConfigLikeCpp {
        realm_id: 1,
        uptime_update_interval_secs: 600,
        autobroadcast_enabled: true,
        autobroadcast_interval_secs: 600,
        autobroadcast_center: 2,
        log_db_clear_time_secs: 86_400,
        clean_db_interval_secs: 600,
        delete_chars_keep_days: 30,
        delete_chars_interval_secs: 600,
    };

    let out =
        run_world_ops_maintenance_step_like_cpp(ops, &mut sched, cfg, &[p1, p2], 0, 1_700_000_600)
            .await;
    assert!(out.uptime_updated);
    assert!(out.autobroadcast_sent);
    assert_eq!(
        out.autobroadcast_text.as_deref(),
        Some("Welcome to RustyCore 3.4.3!")
    );
    assert_eq!(out.old_logs_deleted, Some(7));
    assert_eq!(out.old_chars_deleted, Some(3));
    assert_eq!(
        port.uptime_calls.lock().unwrap().as_slice(),
        &[(1, 1_700_000_000, 600, 2)]
    );
    assert_eq!(
        port.clean_log_calls.lock().unwrap().as_slice(),
        &[(86_400, 1_700_000_600, 1)]
    );
    assert_eq!(port.delete_char_calls.lock().unwrap().len(), 1);
    // Center=2 delivers both ChatPkt and PrintNotification to both players = 4 packets.
    assert_eq!(out.packets_to_deliver.len(), 4);
    assert!(
        out.packets_to_deliver
            .iter()
            .any(|(_, b)| { u16::from_le_bytes([b[0], b[1]]) == ServerOpcodes::Chat as u16 })
    );
    assert!(out.packets_to_deliver.iter().any(|(_, b)| {
        u16::from_le_bytes([b[0], b[1]]) == ServerOpcodes::PrintNotification as u16
    }));

    // Schedule 30s restart, tick 15s -> 15s announcement, tick 15s -> stop_triggered with exit_code=2.
    let ann = ops
        .shutdown_serv_like_cpp(
            30,
            SHUTDOWN_MASK_RESTART_LIKE_CPP,
            RESTART_EXIT_CODE_LIKE_CPP,
            "Patch".into(),
        )
        .expect("immediate restart announcement");
    assert_eq!(ann.message_id, 2);
    let mid =
        run_world_ops_maintenance_step_like_cpp(ops, &mut sched, cfg, &[p1, p2], 0, 1_700_000_615)
            .await;
    assert!(mid.shutdown_announcement_sent);
    assert!(!mid.shutdown_stop_triggered);
    assert!(mid.packets_to_deliver.iter().any(|(_, b)| {
        u16::from_le_bytes([b[0], b[1]]) == ServerOpcodes::ChatServerMessage as u16
    }));
    let end =
        run_world_ops_maintenance_step_like_cpp(ops, &mut sched, cfg, &[p1, p2], 0, 1_700_000_630)
            .await;
    assert!(end.shutdown_stop_triggered);
    assert_eq!(end.shutdown_exit_code, RESTART_EXIT_CODE_LIKE_CPP);

    ops.install_persistence_port_like_cpp(None);
    ops.reset_for_tests_like_cpp();
}

#[tokio::test]
async fn gm_pack3_server_announce_rbac_list_reset_pinfo_mutehistory_possess_bindsight_p2_235() {
    let _guard = GLOBAL_OPS_TEST_MUTEX.lock().await;
    let ops = global_world_ops_control_like_cpp();
    ops.reset_for_tests_like_cpp();
    ops.set_start_time_unix_secs_like_cpp(1_700_000_000);

    let port = Arc::new(RecordingWorldOpsPort::default());
    port.mute_history
        .lock()
        .unwrap()
        .push(AccountMuteHistoryRowLikeCpp {
            mute_date_unix: 1_700_000_100,
            mute_time_minutes: 15,
            reason: "Spamming trade".into(),
            muted_by: "AdminGm".into(),
        });
    *port.pinfo_row.lock().unwrap() = Some(AccountPinfoRowLikeCpp {
        username: "PLAYERONE".into(),
        security_level: 0,
        email: "secret@example.com".into(),
        last_ip: "10.20.30.40".into(),
        last_login: "2026-12-26 00:00:00".into(),
        mute_time: 0,
        mute_reason: String::new(),
        mute_by: String::new(),
        failed_logins: 1,
        locked: false,
        os: "Win64".into(),
        active_ban_summary: None,
    });
    ops.install_persistence_port_like_cpp(Some(
        Arc::clone(&port) as Arc<dyn WorldOpsPersistencePortLikeCpp>
    ));

    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let (mut admin, _admin_inst, admin_realm, _ac, _admin_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &lock_mgr,
        935_001,
        235_101,
        "AdminGm",
        3,
        Position::new(10.0, 20.0, 5.0, 0.0),
    );
    let (mut mod_sess, _mod_inst, mod_realm, _mc, _mod_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &lock_mgr,
        935_002,
        235_102,
        "ModStaff",
        1,
        Position::new(12.0, 20.0, 5.0, 0.0),
    );
    let (mut player_sess, _player_inst, player_realm, _pc, player_guid) = spawn_player(
        &canonical,
        &registry,
        &guilds,
        &lock_mgr,
        935_003,
        235_103,
        "PlayerOne",
        0,
        Position::new(14.0, 20.0, 5.0, 0.0),
    );

    // Spawn a creature (entry 55001) and a GameObject (entry 66001) on map 0, plus give PlayerOne item 2589.
    let creature_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 55001, 235_501);
    let go_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 66001, 235_601);
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut cr = Creature::new(false);
        cr.unit_mut().world_mut().object_mut().create(creature_guid);
        cr.unit_mut().world_mut().object_mut().set_entry(55001);
        cr.unit_mut().world_mut().set_map(0, 0).unwrap();
        cr.unit_mut()
            .world_mut()
            .relocate(Position::new(11.0, 20.0, 5.0, 0.0));
        cr.unit_mut().set_max_health(1000);
        cr.unit_mut().set_health(1000);
        cr.unit_mut().set_death_state(DeathState::Alive);
        cr.unit_mut().world_mut().object_mut().add_to_world();
        map.insert_map_object_record(MapObjectRecord::new_creature(cr).unwrap())
            .unwrap();

        let mut go = GameObject::new();
        go.world_mut().object_mut().create(go_guid);
        go.world_mut().object_mut().set_entry(66001);
        go.world_mut().set_map(0, 0).unwrap();
        go.world_mut().relocate(Position::new(13.0, 20.0, 5.0, 0.0));
        go.world_mut().object_mut().add_to_world();
        map.insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();

        let target_p = map.get_typed_player_mut(player_guid).unwrap();
        let item_guid = ObjectGuid::create_item(0, 235_701);
        let mut item = Item::new(2589);
        item.object_mut().create(item_guid);
        item.object_mut().set_entry(2589);
        item.set_count(5);
        item.set_slot(23);
        target_p
            .inventory_runtime_mut_like_cpp()
            .store_item_object_like_cpp(item);
        let mut rt = target_p.spell_runtime_like_cpp().clone();
        rt.add_known_spell_like_cpp(12345);
        target_p.replace_spell_runtime_like_cpp(rt);
    }

    // 1. RBAC isolation: Player cannot run .announce or .server shutdown; Moderator can .announce/.gmannounce/.notify/.gmnotify, not .server shutdown.
    let _ = run_gm_cmd(
        &mut player_sess,
        &catalogs,
        &player_realm,
        ".server shutdown 60",
    )
    .await;
    assert_eq!(ops.status_snapshot_like_cpp().shutdown_timer_secs, 0);
    let _ = run_gm_cmd(&mut mod_sess, &catalogs, &mod_realm, ".server shutdown 60").await;
    assert_eq!(ops.status_snapshot_like_cpp().shutdown_timer_secs, 0);

    // 2. .announce / .gmannounce / .notify / .gmnotify REALM fanout & staff filtering.
    let _ = drain_opcodes(&admin_realm);
    let _ = drain_opcodes(&mod_realm);
    let _ = drain_opcodes(&player_realm);
    let _ = run_gm_cmd(
        &mut mod_sess,
        &catalogs,
        &mod_realm,
        ".announce Hello Realm",
    )
    .await;
    assert!(
        drain_opcodes(&player_realm)
            .iter()
            .any(|(op, t)| *op == ServerOpcodes::Chat as u16 && t.contains("Hello Realm"))
    );
    let _ = drain_opcodes(&admin_realm);
    let _ = drain_opcodes(&mod_realm);

    let _ = run_gm_cmd(
        &mut mod_sess,
        &catalogs,
        &mod_realm,
        ".gmannounce Staff Only",
    )
    .await;
    assert!(
        drain_opcodes(&admin_realm)
            .iter()
            .any(|(op, t)| *op == ServerOpcodes::Chat as u16 && t.contains("Staff Only"))
    );
    assert!(
        drain_opcodes(&player_realm).is_empty(),
        "player (sec=0) must not receive .gmannounce"
    );

    let _ = run_gm_cmd(
        &mut mod_sess,
        &catalogs,
        &mod_realm,
        ".notify Global Banner",
    )
    .await;
    assert!(drain_opcodes(&player_realm).iter().any(|(op, t)| *op
        == ServerOpcodes::PrintNotification as u16
        && t.contains("Global Banner")));
    let _ = drain_opcodes(&admin_realm);

    let _ = run_gm_cmd(
        &mut mod_sess,
        &catalogs,
        &mod_realm,
        ".gmnotify Staff Banner",
    )
    .await;
    assert!(drain_opcodes(&admin_realm).iter().any(|(op, t)| *op
        == ServerOpcodes::PrintNotification as u16
        && t.contains("Staff Banner")));
    assert!(
        drain_opcodes(&player_realm).is_empty(),
        "player (sec=0) must not receive .gmnotify"
    );

    // 3. .server set motd / .server motd / .server shutdown / .server info / .server shutdown cancel.
    let _ = run_gm_cmd(
        &mut admin,
        &catalogs,
        &admin_realm,
        ".server set motd LineOne@LineTwo",
    )
    .await;
    assert_eq!(ops.motd_like_cpp(), "LineOne@LineTwo");
    let motd_out = run_gm_cmd(&mut mod_sess, &catalogs, &mod_realm, ".server motd").await;
    assert!(motd_out.contains("LineOne"));
    let _ = drain_opcodes(&player_realm);

    let _ = run_gm_cmd(
        &mut admin,
        &catalogs,
        &admin_realm,
        ".server shutdown 300 Maintenance",
    )
    .await;
    assert_eq!(ops.status_snapshot_like_cpp().shutdown_timer_secs, 300);
    assert!(
        drain_opcodes(&player_realm)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ChatServerMessage as u16)
    );
    let info_out = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".server info").await;
    assert!(info_out.contains("Maintenance") || info_out.contains("00:05:00"));

    let _ = run_gm_cmd(
        &mut admin,
        &catalogs,
        &admin_realm,
        ".server shutdown cancel",
    )
    .await;
    assert_eq!(ops.status_snapshot_like_cpp().shutdown_timer_secs, 0);
    assert!(
        drain_opcodes(&player_realm)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::ChatServerMessage as u16)
    );

    // 4. .list {creature,object,item,auras}, .pinfo (RBAC 48 gating), .mutehistory.
    let list_c = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".list creature 55001").await;
    assert!(list_c.contains("55001"));
    let list_o = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".list object 66001").await;
    assert!(list_o.contains("66001"));
    let list_i = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".list item 2589").await;
    assert!(list_i.contains("PlayerOne") && list_i.contains("5"));

    let pinfo_admin = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".pinfo PlayerOne").await;
    assert!(pinfo_admin.contains("PLAYERONE") && pinfo_admin.contains("10.20.30.40"));
    let pinfo_mod = run_gm_cmd(&mut mod_sess, &catalogs, &mod_realm, ".pinfo PlayerOne").await;
    assert!(pinfo_mod.contains("PlayerOne") && !pinfo_mod.contains("secret@example.com"));

    let mh = run_gm_cmd(
        &mut mod_sess,
        &catalogs,
        &mod_realm,
        ".mutehistory PlayerOne",
    )
    .await;
    assert!(mh.contains("Spamming trade") && mh.contains("AdminGm"));

    // 5. .bindsight / .unbindsight & .possess / .unpossess against selected creature.
    SessionHubHostLikeCpp::core(&admin)
        .with_owned_player_mut_like_cpp(|p| p.unit_mut().set_target(creature_guid));
    let _ = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".bindsight").await;
    let farsight_after = SessionHubHostLikeCpp::core(&admin)
        .with_owned_player_like_cpp(|p| p.active_data().farsight_object)
        .unwrap();
    assert_eq!(farsight_after, creature_guid);
    let _ = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".unbindsight").await;
    let farsight_cleared = SessionHubHostLikeCpp::core(&admin)
        .with_owned_player_like_cpp(|p| p.active_data().farsight_object)
        .unwrap();
    assert!(farsight_cleared.is_empty());

    let pos_out = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".possess").await;
    assert!(!pos_out.is_empty());
    let unpos_out = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".unpossess").await;
    assert!(!unpos_out.is_empty());

    // 6. .reset {level, stats, spells, talents, all talents} targeting PlayerOne.
    SessionHubHostLikeCpp::core(&admin)
        .with_owned_player_mut_like_cpp(|p| p.unit_mut().set_target(player_guid));
    let _ = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".reset level").await;
    let _ = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".reset stats").await;
    let _ = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".reset spells").await;
    let _ = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".reset talents").await;
    let _ = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".reset all talents").await;
    {
        let mgr = canonical.lock().unwrap();
        let target_p = mgr
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        assert_eq!(target_p.level_like_cpp(), 1);
    }

    ops.install_persistence_port_like_cpp(None);
    ops.reset_for_tests_like_cpp();
}
