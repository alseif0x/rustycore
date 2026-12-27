// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.225 end-to-end integration tests:
//! 1. Localized `GameEventMgr::AnnounceEvent` (`LANG_EVENTMESSAGE = 4`) per recipient locale
//!    with real `virtual_realm` delivered over `CONNECTION_TYPE_REALM` (never `INSTANCE`).
//! 2. `GameEventMgr::SendWorldStateUpdate` (`SMSG_UPDATE_WORLD_STATE`, `INSTANCE`) fanout to
//!    all in-world players or a specific target player, plus active event world-state bridge.
//! 3. Live `SMART_EVENT_GAME_EVENT_START` dispatch delivering packets to online players when
//!    `player_registry` is passed into `dispatch_game_event_smart_ai_scripts_like_cpp`.
//! 4. Coalesced map visibility refresh notification (`RefreshVisibleWorldCreaturesLikeCpp`)
//!    scoped strictly to mutated `(map_id, instance_id)` pairs.
//! 5. Global `ForceGameEventUpdate` atomic wakeup and RBAC-gated `.event {activelist,info,start,stop}`
//!    (`367`–`370`) commands.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ChatMsg, ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CreatureTextEntryLikeCpp, CreatureTextRangeLikeCpp, CreatureTextStoreLikeCpp, MapEntry,
    MapStore, SmartTalkCatalogLikeCpp, SoundKitPlayTypeLikeCpp, TrinityStringEntryLikeCpp,
    TrinityStringStoreLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord, Player};
use wow_map::MapKey;
use wow_packet::{ServerPacket, WorldPacket};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    CreatureTextCatalogsLikeCpp, SessionHandlerCatalogsLikeCpp, SessionState, SmartScriptHolder,
    SmartScriptStore, WorldSession, dispatch_game_event_smart_ai_scripts_like_cpp,
};
use wow_world::{
    fanout_global_game_event_world_state_updates_like_cpp,
    notify_global_mutated_game_event_maps_visibility_like_cpp,
};
use wow_world_core::game_event_runtime_bridge::{
    GameEventControlResultLikeCpp, GameEventInfoSnapshotLikeCpp,
    GameEventRuntimeControlPortLikeCpp, LANG_EVENTMESSAGE_LIKE_CPP,
    global_game_event_control_port_like_cpp, install_global_game_event_control_port_like_cpp,
    is_force_game_event_update_requested_like_cpp, request_force_game_event_update_like_cpp,
    take_force_game_event_update_requested_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{DurableCreatureRuntimeCommandsLikeCpp, SessionCommand};
use wow_world_test_support::map_objects::shared_map_manager;

struct FakeGameEventControlPort {
    events: Mutex<BTreeMap<u16, (String, bool, Vec<(i32, i32)>)>>,
}

impl FakeGameEventControlPort {
    fn new() -> Self {
        let mut map = BTreeMap::new();
        map.insert(
            12,
            (
                "Darkmoon Faire".to_string(),
                false,
                vec![(2111, 42), (2110, 100)],
            ),
        );
        Self {
            events: Mutex::new(map),
        }
    }
}

impl GameEventRuntimeControlPortLikeCpp for FakeGameEventControlPort {
    fn active_events_like_cpp(&self) -> Vec<(u16, String)> {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(&id, (desc, active, _))| active.then(|| (id, desc.clone())))
            .collect()
    }

    fn event_info_like_cpp(
        &self,
        event_id: u16,
        _now_unix_secs: u64,
    ) -> Option<GameEventInfoSnapshotLikeCpp> {
        let guard = self.events.lock().unwrap();
        let (desc, active, _) = guard.get(&event_id)?;
        Some(GameEventInfoSnapshotLikeCpp {
            event_id,
            description: desc.clone(),
            is_active: *active,
            start_unix: 1_700_000_000,
            end_unix: 1_900_000_000,
            occurence_minutes: 43_200,
            length_minutes: 10_080,
            next_check_secs: Some(600),
            holiday_id: 374,
            announce: 1,
        })
    }

    fn start_event_like_cpp(
        &self,
        event_id: u16,
        _now_unix_secs: u64,
    ) -> GameEventControlResultLikeCpp {
        let mut guard = self.events.lock().unwrap();
        let Some((desc, active, _)) = guard.get_mut(&event_id) else {
            return GameEventControlResultLikeCpp::NotFound { event_id };
        };
        if *active {
            return GameEventControlResultLikeCpp::AlreadyActive { event_id };
        }
        *active = true;
        request_force_game_event_update_like_cpp();
        GameEventControlResultLikeCpp::Started {
            event_id,
            description: desc.clone(),
        }
    }

    fn stop_event_like_cpp(
        &self,
        event_id: u16,
        _now_unix_secs: u64,
    ) -> GameEventControlResultLikeCpp {
        let mut guard = self.events.lock().unwrap();
        let Some((desc, active, _)) = guard.get_mut(&event_id) else {
            return GameEventControlResultLikeCpp::NotFound { event_id };
        };
        if !*active {
            return GameEventControlResultLikeCpp::NotActive { event_id };
        }
        *active = false;
        request_force_game_event_update_like_cpp();
        GameEventControlResultLikeCpp::Stopped {
            event_id,
            description: desc.clone(),
        }
    }

    fn active_world_state_updates_like_cpp(&self) -> Vec<(i32, i32)> {
        self.events
            .lock()
            .unwrap()
            .values()
            .filter(|(_, active, _)| *active)
            .flat_map(|(_, _, ws)| ws.iter().copied())
            .collect()
    }

    fn world_state_updates_for_event_like_cpp(&self, event_id: u16) -> Vec<(i32, i32)> {
        self.events
            .lock()
            .unwrap()
            .get(&event_id)
            .map(|(_, _, ws)| ws.clone())
            .unwrap_or_default()
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    locale: &str,
    security: u8,
    map_id: u16,
    is_in_world: bool,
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
        u.world_mut().set_map(u32::from(map_id), 0).unwrap();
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
        if g.find_map(u32::from(map_id), 0).is_none() {
            g.create_world_map(u32::from(map_id), 0);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(u32::from(map_id), 0), pos)
            .unwrap();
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
        locale.into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
        id: u32::from(map_id),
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
        core.current_map_id = map_id;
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
        locale,
        Some(handle),
    );
    identity.security = security;
    identity.can_be_game_master = security > 0;
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id: 0,
                position: pos,
                is_in_world,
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

async fn run_gm_cmd(
    session: &mut WorldSession,
    catalogs: &SessionHandlerCatalogsLikeCpp,
    rx_inst: &flume::Receiver<Vec<u8>>,
    cmd_text: &str,
) -> String {
    while rx_inst.try_recv().is_ok() {}
    let entries = registered_handler_entries_like_cpp();
    let entry = entries
        .into_iter()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageSay)
        .unwrap();
    (entry.handler)(session, catalogs, chat_say_packet(cmd_text)).await;
    let mut lines = Vec::new();
    while let Ok(bytes) = rx_inst.try_recv() {
        if bytes.len() >= 2
            && u16::from_le_bytes([bytes[0], bytes[1]]) == ServerOpcodes::Chat as u16
        {
            let s: String = bytes[2..]
                .iter()
                .map(|&b| {
                    if b.is_ascii_graphic() || b == b' ' {
                        b as char
                    } else {
                        '\n'
                    }
                })
                .collect();
            lines.push(s);
        }
    }
    lines.join("\n")
}

#[tokio::test]
async fn localized_realm_announce_world_states_smartai_visibility_and_event_commands_p2_225() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let catalogs = SessionHandlerCatalogsLikeCpp::default();

    let (mut admin, admin_inst, admin_realm, admin_cmd, admin_guid) = spawn_player(
        &canonical,
        &registry,
        925_001,
        225_001,
        "EventAdmin",
        "enUS",
        3,
        0,
        true,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );
    let (mut gm, gm_inst, gm_realm, gm_cmd, gm_guid) = spawn_player(
        &canonical,
        &registry,
        925_002,
        225_002,
        "EventGm",
        "esES",
        2,
        1,
        true,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );
    let (mut player, player_inst, player_realm, _player_cmd, _player_guid) = spawn_player(
        &canonical,
        &registry,
        925_003,
        225_003,
        "OfflineChar",
        "enUS",
        0,
        0,
        false,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );

    registry.install_as_global_live_game_event_registry_like_cpp();

    // 1. Localized AnnounceEvent (LANG_EVENTMESSAGE = 4) over CONNECTION_TYPE_REALM with real virtual_realm.
    let mut content = std::array::from_fn(|_| String::new());
    content[0] = "|cffff0000[Event Message]: %s|r".to_string(); // enUS
    content[6] = "|cffff0000[Mensaje de evento]: %s|r".to_string(); // esES
    let strings = TrinityStringStoreLikeCpp::from_entries_like_cpp([TrinityStringEntryLikeCpp {
        entry: LANG_EVENTMESSAGE_LIKE_CPP,
        content,
    }]);
    let ann = registry.fanout_localized_game_event_announcement_like_cpp(
        Some(&strings),
        777,
        "Darkmoon Faire",
    );
    assert_eq!(ann.lines, 1);
    assert_eq!(ann.not_in_world_skipped, 1);
    assert_eq!(ann.send_attempted, 2);
    assert_eq!(ann.send_queued, 2);
    assert_eq!(ann.send_failed, 0);
    assert!(
        admin_inst.try_recv().is_err(),
        "AnnounceEvent must not use INSTANCE socket"
    );
    assert!(
        gm_inst.try_recv().is_err(),
        "AnnounceEvent must not use INSTANCE socket"
    );
    assert!(
        player_realm.try_recv().is_err(),
        "!is_in_world player must be skipped"
    );

    let expected_en = wow_packet::packets::chat::ChatPkt {
        msg_type: wow_packet::packets::chat::ChatMsg::System,
        language: 0,
        sender_guid: ObjectGuid::EMPTY,
        sender_name: String::new(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text: "|cffff0000[Event Message]: Darkmoon Faire|r".into(),
        virtual_realm: 777,
    }
    .to_bytes();
    let expected_es = wow_packet::packets::chat::ChatPkt {
        msg_type: wow_packet::packets::chat::ChatMsg::System,
        language: 0,
        sender_guid: ObjectGuid::EMPTY,
        sender_name: String::new(),
        target_guid: ObjectGuid::EMPTY,
        target_name: String::new(),
        prefix: String::new(),
        channel: String::new(),
        text: "|cffff0000[Mensaje de evento]: Darkmoon Faire|r".into(),
        virtual_realm: 777,
    }
    .to_bytes();
    assert_eq!(
        admin_realm.try_recv().expect("enUS REALM announce"),
        expected_en
    );
    assert_eq!(
        gm_realm.try_recv().expect("esES REALM announce"),
        expected_es
    );

    // 2. GameEventMgr::SendWorldStateUpdate (`SMSG_UPDATE_WORLD_STATE`, INSTANCE).
    let queued_all =
        fanout_global_game_event_world_state_updates_like_cpp(&[(2111, 42), (2110, 100)]);
    assert_eq!(queued_all, 4, "2 world states x 2 in-world players");
    for rx in [&admin_inst, &gm_inst] {
        let p1 = rx.try_recv().expect("first UpdateWorldState");
        let p2 = rx.try_recv().expect("second UpdateWorldState");
        assert_eq!(
            u16::from_le_bytes([p1[0], p1[1]]),
            ServerOpcodes::UpdateWorldState as u16
        );
        assert_eq!(
            u16::from_le_bytes([p2[0], p2[1]]),
            ServerOpcodes::UpdateWorldState as u16
        );
    }
    assert!(player_inst.try_recv().is_err());

    let queued_single =
        registry.fanout_game_event_world_state_updates_like_cpp(&[(2111, 99)], Some(gm_guid));
    assert_eq!(queued_single, 1);
    assert!(admin_inst.try_recv().is_err());
    assert!(gm_inst.try_recv().is_ok());

    // 3. SMART_EVENT_GAME_EVENT_START (`68`) live packet delivery even when `None` is passed
    // (resolving the live global PlayerRegistry automatically like world-server runtime!).
    let creature_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, 0, 0, 12500, 1);
    {
        let mut c = Creature::new(false);
        let u = c.unit_mut();
        u.world_mut().object_mut().create(creature_guid);
        u.world_mut().object_mut().set_entry(12500);
        u.world_mut().set_name("Event Herald");
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(Position::new(12.0, 10.0, 0.0, 0.0));
        u.set_max_health(500);
        u.set_health(500);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        let mut g = canonical.lock().unwrap();
        g.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }
    let text_store = Arc::new(CreatureTextStoreLikeCpp::from_rows_like_cpp(
        [CreatureTextEntryLikeCpp {
            creature_id: 12500,
            group_id: 0,
            id: 0,
            text: "The Darkmoon Faire has arrived!".into(),
            chat_type: ChatMsg::MonsterSay,
            language: 0,
            probability: 100.0,
            emote: 0,
            duration: 0,
            sound: 0,
            sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
            broadcast_text_id: 0,
            text_range: CreatureTextRangeLikeCpp::Normal,
        }],
        [],
        None,
        None,
    ));
    let smart_holder = SmartScriptHolder::from_raw_columns(
        12500,
        0, // SMART_SCRIPT_TYPE_CREATURE
        0,
        0,
        Vec::new(),
        68, // SMART_EVENT_GAME_EVENT_START
        0,
        100,
        0,
        [12, 0, 0, 0, 0],
        String::new(),
        1, // SMART_ACTION_TALK
        [0, 0, 0, 0, 0, 0, 0],
        1, // SMART_TARGET_SELF
        [0, 0, 0, 0],
        0.0,
        0.0,
        0.0,
        0.0,
    )
    .expect("valid SMART_EVENT_GAME_EVENT_START row");
    let text_catalogs = CreatureTextCatalogsLikeCpp::from_loaded_parts_like_cpp(
        text_store,
        Arc::new(SmartTalkCatalogLikeCpp::default()),
        None,
        25.0,
        300.0,
        25.0,
        1,
    )
    .with_smart_scripts_like_cpp(Arc::new(SmartScriptStore::from_rows(vec![smart_holder])));
    let smart_summary = {
        let mut g = canonical.lock().unwrap();
        dispatch_game_event_smart_ai_scripts_like_cpp(&mut g, 12, true, &text_catalogs, None)
    };
    assert_eq!(smart_summary.creature_candidates, 1);
    let mut saw_herald_talk = false;
    for rx in [&admin_inst, &admin_realm] {
        while let Ok(bytes) = rx.try_recv() {
            if bytes.len() >= 2
                && u16::from_le_bytes([bytes[0], bytes[1]]) == ServerOpcodes::Chat as u16
                && String::from_utf8_lossy(&bytes).contains("Darkmoon Faire has arrived!")
            {
                saw_herald_talk = true;
            }
        }
    }
    assert!(
        saw_herald_talk,
        "SMART_EVENT_GAME_EVENT_START must deliver creature talk to in-range online player"
    );

    // 4. Visibility refresh notification scoped to mutated maps only.
    let mut mutated = HashSet::new();
    mutated.insert((0u16, 0u32));
    let refreshed = notify_global_mutated_game_event_maps_visibility_like_cpp(&mutated);
    assert_eq!(
        refreshed, 1,
        "only EventAdmin on map 0 is in-world; EventGm is on map 1"
    );
    assert!(matches!(
        admin_cmd.try_recv().expect("map 0 player visibility refresh"),
        SessionCommand::RefreshVisibleWorldCreaturesLikeCpp(cmd) if cmd.map_id == 0 && cmd.instance_id == 0
    ));
    assert!(
        gm_cmd.try_recv().is_err(),
        "untouched map 1 player must not be refreshed"
    );

    // 5. RBAC .event {activelist,info,start,stop} (367-370) & ForceGameEventUpdate wakeup.
    let _ = take_force_game_event_update_requested_like_cpp();
    let control_port = Arc::new(FakeGameEventControlPort::new());
    install_global_game_event_control_port_like_cpp(Some(
        Arc::clone(&control_port) as Arc<dyn GameEventRuntimeControlPortLikeCpp>
    ));

    // sec=0 player denied all .event subcommands.
    let _ = run_gm_cmd(&mut player, &catalogs, &player_realm, ".event start 12").await;
    assert!(!is_force_game_event_update_requested_like_cpp());

    // sec=2 GM can run activelist (368) and info (367), including hyperlink, but NOT start (369).
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".event activelist").await;
    assert!(
        out.contains("No active events found"),
        "gm activelist: {out}"
    );
    let out = run_gm_cmd(
        &mut gm,
        &catalogs,
        &gm_realm,
        ".event info |Hgameevent:12|h[Darkmoon]|h",
    )
    .await;
    assert!(
        out.contains("Darkmoon Faire") && out.contains("Holiday: 374"),
        "gm info: {out}"
    );
    let out = run_gm_cmd(&mut gm, &catalogs, &gm_realm, ".event start 12").await;
    assert!(
        !out.contains("started"),
        "sec=2 GM must be denied .event start: {out}"
    );
    assert!(!is_force_game_event_update_requested_like_cpp());

    // sec=3 Admin starts & stops event 12, flipping active world states and ForceGameEventUpdate.
    let out = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".event start 12").await;
    assert!(
        out.contains("Event 12 (Darkmoon Faire) started."),
        "admin start: {out}"
    );
    assert!(take_force_game_event_update_requested_like_cpp());
    assert_eq!(
        global_game_event_control_port_like_cpp()
            .unwrap()
            .active_world_state_updates_like_cpp(),
        vec![(2111, 42), (2110, 100)]
    );
    let out = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".event activelist").await;
    assert!(
        out.contains("12 - Darkmoon Faire (Active)"),
        "admin activelist: {out}"
    );

    let out = run_gm_cmd(&mut admin, &catalogs, &admin_realm, ".event stop 12").await;
    assert!(
        out.contains("Event 12 (Darkmoon Faire) stopped."),
        "admin stop: {out}"
    );
    assert!(take_force_game_event_update_requested_like_cpp());
    assert!(
        global_game_event_control_port_like_cpp()
            .unwrap()
            .active_world_state_updates_like_cpp()
            .is_empty()
    );
    let _ = admin_guid;

    PlayerRegistry::clear_global_live_game_event_registry_like_cpp();
    install_global_game_event_control_port_like_cpp(None);
}
