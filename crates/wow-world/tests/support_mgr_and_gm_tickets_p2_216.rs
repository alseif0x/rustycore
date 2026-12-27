// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.216 integration tests: Live `SupportMgr` Ticket Runtime, Startup
//! Hydration, Live `CMSG_SUBMIT_USER_FEEDBACK` / `CMSG_SUPPORT_TICKET_SUBMIT_COMPLAINT`
//! / `SMSG_GM_TICKET_SYSTEM_STATUS`, and all 29 RBAC GM `.ticket` commands
//! (`SupportMgr.cpp`, `cs_ticket.cpp`, `CharacterDatabase.cpp:402-421`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, PowerType, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::{
    MapEntry, MapStore, RBAC_PERM_COMMAND_TICKET_BUG_LIST, RBAC_PERM_COMMAND_TICKET_RESET_ALL,
    RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM, RBAC_PERM_COMMANDS_BE_ASSIGNED_TICKET,
    RbacAccountPermissionsLikeCpp, RbacCatalogLikeCpp,
};
use wow_entities::Player;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_packet::packets::misc::GmTicketSystemStatus;
use wow_persistence::{
    LoadedSupportTicketsSnapshotLikeCpp, PersistenceFutureLikeCpp, PersistenceOutcomeLikeCpp,
    SupportBugOrSuggestionRowLikeCpp, SupportBugReportPersistencePortLikeCpp,
    SupportBugReportWriteRequestLikeCpp, SupportComplaintRowLikeCpp,
    SupportTicketChatLineRowLikeCpp, SupportTicketKindLikeCpp,
};
use wow_world::hydrate_startup_support_tickets_like_cpp;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager,
    SupportFeaturePolicyLikeCpp, WorldSession,
};
use wow_world_character::CharacterLoginHostLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::support_mgr::global_support_mgr_like_cpp;
use wow_world_test_support::map_objects::shared_map_manager;

static SUPPORT_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[derive(Default)]
struct MockSupportDb {
    initial_snapshot: Mutex<LoadedSupportTicketsSnapshotLikeCpp>,
    fail_writes: AtomicBool,
    saved_bugs: Mutex<Vec<SupportBugOrSuggestionRowLikeCpp>>,
    deleted_bugs: Mutex<Vec<u32>>,
    reset_bugs: Mutex<usize>,
    saved_complaints: Mutex<Vec<SupportComplaintRowLikeCpp>>,
    deleted_complaints: Mutex<Vec<u32>>,
    reset_complaints: Mutex<usize>,
    saved_suggestions: Mutex<Vec<SupportBugOrSuggestionRowLikeCpp>>,
    deleted_suggestions: Mutex<Vec<u32>>,
    reset_suggestions: Mutex<usize>,
}

impl SupportBugReportPersistencePortLikeCpp for MockSupportDb {
    fn persist_bug_report_like_cpp<'a>(
        &'a self,
        _request: SupportBugReportWriteRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn load_all_support_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, Result<LoadedSupportTicketsSnapshotLikeCpp, String>> {
        let snap = self.initial_snapshot.lock().unwrap().clone();
        Box::pin(async move { Ok(snap) })
    }

    fn save_bug_ticket_like_cpp<'a>(
        &'a self,
        row: SupportBugOrSuggestionRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let fail = self.fail_writes.load(Ordering::Relaxed);
        if !fail {
            self.saved_bugs.lock().unwrap().push(row);
        }
        Box::pin(async move {
            if fail {
                PersistenceOutcomeLikeCpp::Failed {
                    reason: "simulated db write failure".into(),
                }
            } else {
                PersistenceOutcomeLikeCpp::Applied { rows: 1 }
            }
        })
    }

    fn delete_bug_ticket_like_cpp<'a>(
        &'a self,
        id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.deleted_bugs.lock().unwrap().push(id);
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_all_bug_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        *self.reset_bugs.lock().unwrap() += 1;
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn save_complaint_ticket_like_cpp<'a>(
        &'a self,
        row: SupportComplaintRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let fail = self.fail_writes.load(Ordering::Relaxed);
        if !fail {
            self.saved_complaints.lock().unwrap().push(row);
        }
        Box::pin(async move {
            if fail {
                PersistenceOutcomeLikeCpp::Failed {
                    reason: "simulated complaint db failure".into(),
                }
            } else {
                PersistenceOutcomeLikeCpp::Applied { rows: 1 }
            }
        })
    }

    fn delete_complaint_ticket_like_cpp<'a>(
        &'a self,
        id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.deleted_complaints.lock().unwrap().push(id);
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_all_complaint_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        *self.reset_complaints.lock().unwrap() += 1;
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn save_suggestion_ticket_like_cpp<'a>(
        &'a self,
        row: SupportBugOrSuggestionRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        let fail = self.fail_writes.load(Ordering::Relaxed);
        if !fail {
            self.saved_suggestions.lock().unwrap().push(row);
        }
        Box::pin(async move {
            if fail {
                PersistenceOutcomeLikeCpp::Failed {
                    reason: "simulated suggestion db failure".into(),
                }
            } else {
                PersistenceOutcomeLikeCpp::Applied { rows: 1 }
            }
        })
    }

    fn delete_suggestion_ticket_like_cpp<'a>(
        &'a self,
        id: u32,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        self.deleted_suggestions.lock().unwrap().push(id);
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }

    fn delete_all_suggestion_tickets_like_cpp<'a>(
        &'a self,
    ) -> PersistenceFutureLikeCpp<'a, PersistenceOutcomeLikeCpp> {
        *self.reset_suggestions.lock().unwrap() += 1;
        Box::pin(async { PersistenceOutcomeLikeCpp::Applied { rows: 1 } })
    }
}

fn build_chat_say_packet(text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_uint16(ClientOpcodes::ChatMessageSay as u16);
    w.write_int32(7);
    w.write_bits(text.len() as u32, 11);
    w.write_bit(false);
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut pkt = WorldPacket::from_bytes(w.data());
    pkt.skip_opcode();
    pkt
}

fn build_submit_feedback_packet(is_suggestion: bool, note: &str) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(571);
    pkt.write_float(10.0);
    pkt.write_float(20.0);
    pkt.write_float(30.0);
    pkt.write_float(1.5);
    pkt.write_int32(0);
    pkt.write_bits((note.len() + 1) as u32, 24);
    pkt.write_bit(is_suggestion);
    pkt.write_string(note);
    pkt.write_uint8(0);
    pkt.reset_read();
    pkt
}

fn build_submit_complaint_packet(
    target: ObjectGuid,
    note: &str,
    chat_lines: &[(i64, &str)],
    report_idx: Option<u32>,
) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_int32(0);
    pkt.write_float(1.0);
    pkt.write_float(2.0);
    pkt.write_float(3.0);
    pkt.write_float(0.5);
    pkt.write_int32(0);
    pkt.write_packed_guid(&target);
    pkt.write_int32(0); // report_type
    pkt.write_int32(1); // major_category
    pkt.write_int32(2); // minor_category_flags
    pkt.write_uint32(chat_lines.len() as u32);
    pkt.write_bit(report_idx.is_some());
    pkt.flush_bits();
    for &(ts, line) in chat_lines {
        pkt.write_int64(ts);
        pkt.write_bits(line.len() as u32, 12);
        pkt.write_string(line);
    }
    if let Some(idx) = report_idx {
        pkt.write_uint32(idx);
    }
    pkt.write_bits(note.len() as u32, 10);
    for _ in 0..9 {
        pkt.write_bit(false);
    }
    pkt.flush_bits();
    pkt.write_uint32(0); // HorusChatLog count
    pkt.write_string(note);
    pkt.reset_read();
    pkt
}

async fn dispatch_opcode(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    opcode: ClientOpcodes,
    pkt: WorldPacket,
) {
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == opcode)
        .unwrap_or_else(|| panic!("opcode {opcode:?} not registered"));
    (entry.handler)(session, catalogs, pkt).await;
}

async fn send_cmd(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    text: &str,
) {
    dispatch_opcode(
        session,
        catalogs,
        ClientOpcodes::ChatMessageSay,
        build_chat_say_packet(text),
    )
    .await;
}

fn drain_system_texts(rxs: &(flume::Receiver<Vec<u8>>, flume::Receiver<Vec<u8>>)) -> Vec<String> {
    let mut texts = Vec::new();
    for rx in [&rxs.0, &rxs.1] {
        while let Ok(raw) = rx.try_recv() {
            let pkt = WorldPacket::from_bytes(&raw);
            if pkt.server_opcode() == Some(ServerOpcodes::Chat) {
                let s = String::from_utf8_lossy(&raw).into_owned();
                texts.push(s);
            }
        }
    }
    texts
}

fn drain_packets(
    rxs: &(flume::Receiver<Vec<u8>>, flume::Receiver<Vec<u8>>),
) -> Vec<(Option<ServerOpcodes>, Vec<u8>)> {
    let mut out = Vec::new();
    for rx in [&rxs.0, &rxs.1] {
        while let Ok(raw) = rx.try_recv() {
            let op = WorldPacket::from_bytes(&raw).server_opcode();
            out.push((op, raw));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn spawn_session(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    db: &Arc<MockSupportDb>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    security: u8,
) -> (
    WorldSession,
    (flume::Receiver<Vec<u8>>, flume::Receiver<Vec<u8>>),
    ObjectGuid,
) {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let pos = Position::new(10.0, 20.0, 30.0, 0.0);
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
        u.set_power(PowerType::Rage, 0);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(0, 0), pos).unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.to_string(),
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
    CharacterLoginHostLikeCpp::lifecycle_mut(&mut session)
        .set_support_bug_report_persistence_port_like_cpp(
            Arc::clone(db) as Arc<dyn SupportBugReportPersistencePortLikeCpp>
        );
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let perms = RbacAccountPermissionsLikeCpp::compute_global_effective_like_cpp(security, &[]);
    RbacAccountPermissionsLikeCpp::install_account_live_permissions_like_cpp(account_id, perms);

    let phase_tx = detached_session_phase_rail_like_cpp();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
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
            ),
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
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );
    (session, (rx_inst, rx_realm), guid)
}

fn support_catalogs(policy: SupportFeaturePolicyLikeCpp) -> SessionHandlerCatalogsLikeCpp {
    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.support_feature_policy = Arc::new(policy);
    catalogs
}

#[tokio::test]
async fn support_mgr_startup_hydration_feedback_complaints_and_toggle_like_cpp() {
    let _guard = SUPPORT_TEST_LOCK.lock().await;
    global_support_mgr_like_cpp().clear_all_for_test_like_cpp();

    let db = Arc::new(MockSupportDb::default());
    *db.initial_snapshot.lock().unwrap() = LoadedSupportTicketsSnapshotLikeCpp {
        bugs: vec![SupportBugOrSuggestionRowLikeCpp {
            id: 5,
            player_guid_low: 1001,
            note: "seeded open bug".into(),
            create_time: 1_750_000_000,
            map_id: 0,
            pos_x: 1.0,
            pos_y: 2.0,
            pos_z: 3.0,
            facing: 0.0,
            closed_by: 0,
            assigned_to: 0,
            comment: String::new(),
        }],
        complaints: vec![SupportComplaintRowLikeCpp {
            id: 3,
            player_guid_low: 1001,
            note: "seeded closed complaint".into(),
            create_time: 1_750_000_000,
            map_id: 0,
            pos_x: 1.0,
            pos_y: 2.0,
            pos_z: 3.0,
            facing: 0.0,
            target_character_guid_low: 1002,
            report_type: 0,
            major_category: 1,
            minor_category_flags: 2,
            report_line_index: Some(0),
            assigned_to: 0,
            closed_by: 2001,
            comment: "handled".into(),
            chat_lines: vec![SupportTicketChatLineRowLikeCpp {
                timestamp: 1_750_000_000,
                text: "bad word".into(),
            }],
        }],
        suggestions: vec![],
    };

    // 1. Startup hydration loads bugs/complaints/suggestions and advances monotonic IDs.
    let loaded = hydrate_startup_support_tickets_like_cpp(db.as_ref(), 1).await;
    assert_eq!(loaded, (1, 1, 0));
    assert_eq!(
        global_support_mgr_like_cpp().open_ticket_count_like_cpp(SupportTicketKindLikeCpp::Bug),
        1
    );
    assert_eq!(
        global_support_mgr_like_cpp()
            .open_ticket_count_like_cpp(SupportTicketKindLikeCpp::Complaint),
        0
    );

    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());
    let (mut player_sess, _player_rx, _player_guid) =
        spawn_session(&canonical, &registry, &db, 216_001, 216_001, "Reporter", 0);
    let (mut admin_sess, admin_rx, _admin_guid) =
        spawn_session(&canonical, &registry, &db, 216_002, 216_002, "AdminGM", 3);

    let cats = support_catalogs(SupportFeaturePolicyLikeCpp {
        support_enabled: true,
        tickets_enabled: true,
        bugs_enabled: true,
        complaints_enabled: true,
        suggestions_enabled: true,
        ..Default::default()
    });

    // 2. Submit bug via CMSG_SUBMIT_USER_FEEDBACK -> gets ID #6, persists, notifies online GM.
    dispatch_opcode(
        &mut player_sess,
        &cats,
        ClientOpcodes::SubmitUserFeedback,
        build_submit_feedback_packet(false, "bridge collision hole"),
    )
    .await;
    assert_eq!(db.saved_bugs.lock().unwrap().len(), 1);
    assert_eq!(db.saved_bugs.lock().unwrap()[0].id, 6);
    assert!(
        drain_system_texts(&admin_rx)
            .iter()
            .any(|s| s.contains("bug ticket #6"))
    );

    // 3. Submit suggestion via CMSG_SUBMIT_USER_FEEDBACK -> gets ID #1.
    dispatch_opcode(
        &mut player_sess,
        &cats,
        ClientOpcodes::SubmitUserFeedback,
        build_submit_feedback_packet(true, "add barber mirror"),
    )
    .await;
    assert_eq!(db.saved_suggestions.lock().unwrap().len(), 1);
    assert_eq!(db.saved_suggestions.lock().unwrap()[0].id, 1);
    let _ = drain_packets(&admin_rx);

    // 4. Submit complaint with 2 chat log lines -> gets ID #4, persists chat lines atomically.
    let offender = ObjectGuid::create_player(1, 216_999);
    dispatch_opcode(
        &mut player_sess,
        &cats,
        ClientOpcodes::SupportTicketSubmitComplaint,
        build_submit_complaint_packet(
            offender,
            "gold spam",
            &[(100, "cheap gold"), (101, "visit site")],
            Some(1),
        ),
    )
    .await;
    {
        let saved = db.saved_complaints.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].id, 4);
        assert_eq!(saved[0].chat_lines.len(), 2);
        assert_eq!(saved[0].report_line_index, Some(1));
    }

    // 5. DB write failure must NOT insert ticket into live SupportMgr (COMMIT-fenced).
    db.fail_writes.store(true, Ordering::Relaxed);
    dispatch_opcode(
        &mut player_sess,
        &cats,
        ClientOpcodes::SubmitUserFeedback,
        build_submit_feedback_packet(false, "must rollback"),
    )
    .await;
    assert_eq!(
        global_support_mgr_like_cpp().open_ticket_count_like_cpp(SupportTicketKindLikeCpp::Bug),
        2
    );
    db.fail_writes.store(false, Ordering::Relaxed);

    // 6. CMSG_GM_TICKET_GET_SYSTEM_STATUS syncs tickets_enabled and reflects `.ticket togglesystem`.
    let _ = drain_packets(&admin_rx);
    dispatch_opcode(
        &mut admin_sess,
        &cats,
        ClientOpcodes::GmTicketGetSystemStatus,
        WorldPacket::new_empty(),
    )
    .await;
    let status_pkts = drain_packets(&admin_rx);
    let (_, raw_on) = status_pkts
        .iter()
        .find(|(op, _)| *op == Some(ServerOpcodes::GmTicketSystemStatus))
        .unwrap();
    assert_eq!(
        WorldPacket::from_bytes(&raw_on[2..]).read_int32().unwrap(),
        GmTicketSystemStatus::ENABLED
    );

    send_cmd(&mut admin_sess, &cats, ".ticket togglesystem").await;
    assert!(
        drain_system_texts(&admin_rx)
            .iter()
            .any(|s| s.contains("OFF"))
    );

    dispatch_opcode(
        &mut admin_sess,
        &cats,
        ClientOpcodes::GmTicketGetSystemStatus,
        WorldPacket::new_empty(),
    )
    .await;
    let status_pkts2 = drain_packets(&admin_rx);
    let (_, raw_off) = status_pkts2
        .iter()
        .find(|(op, _)| *op == Some(ServerOpcodes::GmTicketSystemStatus))
        .unwrap();
    assert_eq!(
        WorldPacket::from_bytes(&raw_off[2..]).read_int32().unwrap(),
        GmTicketSystemStatus::DISABLED
    );
}

#[tokio::test]
async fn gm_ticket_commands_rbac_lifecycle_and_reset_guards_like_cpp() {
    let _guard = SUPPORT_TEST_LOCK.lock().await;
    global_support_mgr_like_cpp().clear_all_for_test_like_cpp();

    // Verify default WotLK RBAC hierarchy for ticket permissions.
    let rbac = RbacCatalogLikeCpp::default_wotlk_like_cpp();
    let p_sec0 = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(0, &[], &rbac);
    let p_sec1 = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(1, &[], &rbac);
    let p_sec2 = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(2, &[], &rbac);
    let p_sec3 = RbacAccountPermissionsLikeCpp::compute_effective_like_cpp(3, &[], &rbac);
    assert!(!p_sec0.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET_BUG_LIST));
    assert!(!p_sec1.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET_BUG_LIST));
    assert!(p_sec2.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET_BUG_LIST));
    assert!(p_sec2.has_permission_like_cpp(RBAC_PERM_COMMANDS_BE_ASSIGNED_TICKET));
    assert!(!p_sec2.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET_RESET_ALL));
    assert!(!p_sec2.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM));
    assert!(p_sec3.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET_RESET_ALL));
    assert!(p_sec3.has_permission_like_cpp(RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM));

    let db = Arc::new(MockSupportDb::default());
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_world_map(0, 0);
    let registry = Arc::new(PlayerRegistry::new());

    let (mut player, _player_rx, _) = spawn_session(
        &canonical,
        &registry,
        &db,
        216_101,
        216_101,
        "NormalPlayer",
        0,
    );
    let (mut gm, gm_rx, _) =
        spawn_session(&canonical, &registry, &db, 216_102, 216_102, "JuniorGM", 2);
    let (mut admin, admin_rx, _) =
        spawn_session(&canonical, &registry, &db, 216_103, 216_103, "LeadAdmin", 3);

    let cats = support_catalogs(SupportFeaturePolicyLikeCpp {
        support_enabled: true,
        tickets_enabled: true,
        bugs_enabled: true,
        complaints_enabled: true,
        suggestions_enabled: true,
        ..Default::default()
    });

    // Player submits one bug (#1) and one suggestion (#1).
    dispatch_opcode(
        &mut player,
        &cats,
        ClientOpcodes::SubmitUserFeedback,
        build_submit_feedback_packet(false, "quest npc stuck"),
    )
    .await;
    dispatch_opcode(
        &mut player,
        &cats,
        ClientOpcodes::SubmitUserFeedback,
        build_submit_feedback_packet(true, "more pets"),
    )
    .await;
    let _ = drain_packets(&gm_rx);
    let _ = drain_packets(&admin_rx);

    // 1. `.ticket bug list` & `.ticket bug view 1` by JuniorGM.
    send_cmd(&mut gm, &cats, ".ticket bug list").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("Ticket: 1"))
    );
    send_cmd(&mut gm, &cats, ".ticket bug view 1").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("quest npc stuck"))
    );

    // 2. Assign to non-GM player is rejected (`cs_ticket.cpp:135`).
    send_cmd(&mut gm, &cats, ".ticket bug assign 1 NormalPlayer").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("cannot be assigned"))
    );

    // 3. LeadAdmin assigns ticket #1 to LeadAdmin.
    send_cmd(&mut admin, &cats, ".ticket bug assign 1 LeadAdmin").await;
    assert!(
        drain_system_texts(&admin_rx)
            .iter()
            .any(|s| s.contains("Assigned to: LeadAdmin"))
    );
    let _ = drain_packets(&gm_rx);

    // 4. JuniorGM (sec=2) cannot comment, close, or unassign LeadAdmin's (sec=3) ticket!
    send_cmd(&mut gm, &cats, ".ticket bug comment 1 sneaking in").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("another GM"))
    );
    send_cmd(&mut gm, &cats, ".ticket bug close 1").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("another GM"))
    );
    send_cmd(&mut gm, &cats, ".ticket bug unassign 1").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("higher security"))
    );

    // 5. LeadAdmin comments, unassigns, re-assigns to JuniorGM, cannot delete while open, then JuniorGM closes & deletes.
    send_cmd(&mut admin, &cats, ".ticket bug comment 1 verified bug").await;
    assert!(
        drain_system_texts(&admin_rx)
            .iter()
            .any(|s| s.contains("verified bug"))
    );
    send_cmd(&mut admin, &cats, ".ticket bug unassign 1").await;
    assert!(
        drain_system_texts(&admin_rx)
            .iter()
            .any(|s| s.contains("Unassigned by: LeadAdmin"))
    );
    send_cmd(&mut admin, &cats, ".ticket bug assign 1 JuniorGM").await;
    let _ = drain_packets(&gm_rx);
    let _ = drain_packets(&admin_rx);

    send_cmd(&mut gm, &cats, ".ticket bug delete 1").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("must be closed"))
    );

    send_cmd(&mut gm, &cats, ".ticket bug close 1").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("Closed by: JuniorGM"))
    );
    send_cmd(&mut gm, &cats, ".ticket bug closedlist").await;
    assert!(
        drain_system_texts(&gm_rx)
            .iter()
            .any(|s| s.contains("Ticket: 1"))
    );

    send_cmd(&mut gm, &cats, ".ticket bug delete 1").await;
    assert_eq!(*db.deleted_bugs.lock().unwrap(), vec![1]);
    assert_eq!(
        global_support_mgr_like_cpp().total_ticket_count_like_cpp(SupportTicketKindLikeCpp::Bug),
        0
    );

    // 6. `.ticket reset all` refuses while suggestion #1 is still open (`cs_ticket.cpp:76`).
    let _ = drain_packets(&admin_rx);
    send_cmd(&mut admin, &cats, ".ticket reset all").await;
    assert!(
        drain_system_texts(&admin_rx)
            .iter()
            .any(|s| s.contains("still open tickets"))
    );

    // Close suggestion #1 -> `.ticket reset all` succeeds and resets all 3 tables & IDs!
    send_cmd(&mut admin, &cats, ".ticket suggestion close 1").await;
    let _ = drain_packets(&admin_rx);
    send_cmd(&mut admin, &cats, ".ticket reset all").await;
    assert!(
        drain_system_texts(&admin_rx)
            .iter()
            .any(|s| s.contains("have been reset"))
    );
    assert_eq!(*db.reset_bugs.lock().unwrap(), 1);
    assert_eq!(*db.reset_complaints.lock().unwrap(), 1);
    assert_eq!(*db.reset_suggestions.lock().unwrap(), 1);
    assert_eq!(
        global_support_mgr_like_cpp().generate_next_id_like_cpp(SupportTicketKindLikeCpp::Bug),
        1
    );
}
