// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.236 end-to-end integration tests:
//! 1. Live `OutdoorPvP` CapturePoint (`42`, `-100..+100`) & 3.4.3 ControlZone (`29`, `0..100`)
//!    proximity slider capture engine, GM/mounted/dead filters, `GlobalOutdoorPvpRuntimeLikeCpp`
//!    mutations, and `SMSG_UPDATE_WORLD_STATE` (`INSTANCE`) delivery.
//! 2. Out-of-range group member `SMSG_PARTY_MEMBER_FULL_STATE` (`0x2759`, `REALM`) on 5s timer
//!    (excluding in-range peers `<= 100y`, delivering to `> 100y` and cross-map peers).
//! 3. `ToggleAFK` non-GM Battleground auto-leave (`Player.cpp:1209-1210`) vs GM & Arena exemptions.
//! 4. Delayed mail arrival (`Player.cpp:915-922, 2609-2633`): suppressing premature
//!    `SMSG_NOTIFY_RECEIVED_MAIL` and delivering once `now >= deliver_time`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes, UnitPvpFlags};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{MapEntry, MapStore};
use wow_entities::{
    GAMEOBJECT_TYPE_CAPTURE_POINT, GameObject, MapObjectRecord, Player,
    PlayerBattlegroundEntryPointLikeCpp, PlayerGroupState, PlayerMailRecord,
};
use wow_instances::InstanceLockMgr;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_social::group::{GroupInfo, GroupRegistry};
use wow_social::guild::GuildRegistry;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_application::tick_player_gameplay_timers_like_cpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{DurableCreatureRuntimeCommandsLikeCpp, SessionCommand};
use wow_world_entities::CorpseLifecycleCatalogsLikeCpp;
use wow_world_instances::{
    BgTeamLikeCpp, CapturePointStateLikeCpp, GAMEOBJECT_TYPE_CONTROL_ZONE_LIKE_CPP, HpTowerLikeCpp,
    ZmBeaconLikeCpp, capture_point_state_snapshot_like_cpp, global_outdoor_pvp_snapshot_like_cpp,
    reset_capture_point_runtime_for_tests_like_cpp, reset_global_outdoor_pvp_for_tests_like_cpp,
    tick_outdoor_pvp_capture_points_on_maps_like_cpp,
};
use wow_world_social::GROUP_UPDATE_INTERVAL_MS_LIKE_CPP;
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_OPVP_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn test_map_store() -> Arc<MapStore> {
    Arc::new(MapStore::from_entries([
        MapEntry {
            id: 0,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 1,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 489, // Warsong Gulch
            instance_type: 3,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 530, // Outland
            instance_type: 0,
            expansion_id: 1,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 559, // Nagrand Arena
            instance_type: 4,
            expansion_id: 1,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]))
}

#[allow(clippy::too_many_arguments)]
fn spawn_session_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    group_reg: &Arc<GroupRegistry>,
    guilds: &Arc<GuildRegistry>,
    lock_mgr: &Arc<RwLock<InstanceLockMgr>>,
    map_id: u32,
    instance_id: u32,
    zone_id: u32,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    race: u8,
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
        u.world_mut().set_map(map_id, instance_id).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(race);
        u.set_class(1);
        u.set_level(80);
        u.set_max_health(10_000);
        u.set_health(8_500);
        u.set_death_state(DeathState::Alive);
        u.set_pvp_flag_like_cpp(UnitPvpFlags::PVP);
        u.world_mut().object_mut().add_to_world();
        player.set_zone_id_like_cpp(zone_id);
        player
            .gameplay_state_mut()
            .world_local
            .set_zone_id_like_cpp(zone_id);
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        if g.find_map(map_id, instance_id).is_none() {
            g.create_world_map(map_id, instance_id);
        }
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(map_id, instance_id), pos)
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
        "enUS".into(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(test_map_store());
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id as u16;
        core.directory.group_registry = Some(Arc::clone(group_reg));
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
        race,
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
                map_id: map_id as u16,
                instance_id,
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

fn chat_afk_packet(text: &str) -> WorldPacket {
    let mut w = WorldPacket::new_server(ServerOpcodes::Chat);
    w.write_bits(text.len() as u32, 11);
    w.flush_bits();
    w.write_bytes(text.as_bytes());
    let mut raw = Vec::new();
    raw.extend_from_slice(&(ClientOpcodes::ChatMessageAfk as u16).to_le_bytes());
    raw.extend_from_slice(&w.data()[2..]);
    let mut pkt = WorldPacket::from_bytes(&raw);
    pkt.skip_opcode();
    pkt
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push(u16::from_le_bytes([bytes[0], bytes[1]]));
        }
    }
    out
}

#[tokio::test]
async fn opvp_capture_point_and_control_zone_engine_flips_runtime_and_emits_world_states_p2_236() {
    let _lock = GLOBAL_OPVP_TEST_LOCK.lock().await;
    reset_global_outdoor_pvp_for_tests_like_cpp();
    reset_capture_point_runtime_for_tests_like_cpp();

    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let group_reg = Arc::new(GroupRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));

    // Spawn Alliance player at Hellfire Stadium (zone 3483) and Alliance player at Zangarmarsh West Beacon (zone 3521).
    let hp_pos = Position::new(100.0, 200.0, 10.0, 0.0);
    let zm_pos = Position::new(500.0, 600.0, 10.0, 0.0);
    let (_s1, _r1i, _r1r, _c1, p1_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        530,
        0,
        3483,
        936_001,
        236_001,
        "HpAlliance",
        1,
        0,
        hp_pos,
    );
    let (_s2, _r2i, _r2r, _c2, p2_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        530,
        0,
        3521,
        936_002,
        236_002,
        "ZmAlliance",
        1,
        0,
        zm_pos,
    );

    let hp_go_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 530, 0, 182_173, 236_901);
    let zm_go_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 530, 0, 182_522, 236_902);
    {
        let mut mgr = canonical.lock().unwrap();
        let map = mgr.find_map_mut(530, 0).unwrap().map_mut();

        let mut hp_go = GameObject::new();
        hp_go.set_go_type(GAMEOBJECT_TYPE_CAPTURE_POINT as u8);
        hp_go.world_mut().object_mut().create(hp_go_guid);
        hp_go.world_mut().object_mut().set_entry(182_173);
        hp_go.world_mut().set_map(530, 0).unwrap();
        hp_go.world_mut().relocate(hp_pos);
        hp_go.world_mut().object_mut().add_to_world();
        map.insert_map_object_record(MapObjectRecord::new_game_object(hp_go).unwrap())
            .unwrap();

        let mut zm_go = GameObject::new();
        zm_go.set_go_type(GAMEOBJECT_TYPE_CONTROL_ZONE_LIKE_CPP as u8);
        zm_go.world_mut().object_mut().create(zm_go_guid);
        zm_go.world_mut().object_mut().set_entry(182_522);
        zm_go.world_mut().set_map(530, 0).unwrap();
        zm_go.world_mut().relocate(zm_pos);
        zm_go.world_mut().object_mut().add_to_world();
        map.insert_map_object_record(MapObjectRecord::new_game_object(zm_go).unwrap())
            .unwrap();
    }

    let recipients = registry.creature_text_recipients(|_| None);

    // Step 12 seconds -> both CapturePoint (-100..+100 @ 10/s) and ControlZone (0..100 @ 5/s) flip to Alliance.
    let deliveries =
        tick_outdoor_pvp_capture_points_on_maps_like_cpp(&canonical, &recipients, 12_000);
    assert!(
        deliveries.iter().any(|d| d.recipient_guid == p1_guid
            && u16::from_le_bytes([d.packet_bytes[0], d.packet_bytes[1]])
                == ServerOpcodes::UpdateWorldState as u16),
        "expected UpdateWorldState for Hellfire CapturePoint"
    );
    assert!(
        deliveries.iter().any(|d| d.recipient_guid == p2_guid
            && u16::from_le_bytes([d.packet_bytes[0], d.packet_bytes[1]])
                == ServerOpcodes::UpdateWorldState as u16),
        "expected UpdateWorldState for Zangarmarsh ControlZone"
    );

    let hp_state = capture_point_state_snapshot_like_cpp(hp_go_guid).unwrap();
    assert_eq!(hp_state.state, CapturePointStateLikeCpp::Alliance);
    let zm_state = capture_point_state_snapshot_like_cpp(zm_go_guid).unwrap();
    assert_eq!(zm_state.state, CapturePointStateLikeCpp::Alliance);

    let global = global_outdoor_pvp_snapshot_like_cpp().unwrap();
    assert_eq!(
        global.classic_tbc.hellfire.towers[HpTowerLikeCpp::Stadium as usize],
        Some(BgTeamLikeCpp::Alliance)
    );
    assert_eq!(
        global.classic_tbc.zangarmarsh.beacons[ZmBeaconLikeCpp::West as usize],
        Some(BgTeamLikeCpp::Alliance)
    );

    reset_capture_point_runtime_for_tests_like_cpp();
    reset_global_outdoor_pvp_for_tests_like_cpp();
}

#[tokio::test]
async fn group_oor_full_state_toggle_afk_bg_leave_and_delayed_mail_arrival_p2_236() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&canonical));
    let group_reg = Arc::new(GroupRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));
    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let corpse_catalogs = CorpseLifecycleCatalogsLikeCpp {
        item_guid_generator: catalogs.id_generators.item.as_ref(),
        creature_spawns: catalogs.creature_spawns.as_ref(),
        graveyards: catalogs.graveyards.as_ref(),
    };

    // 1. Out-of-range group member SMSG_PARTY_MEMBER_FULL_STATE (0x2759, REALM) on 5s timer.
    let (mut leader, _li, leader_realm, _lc, leader_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        0,
        0,
        1519,
        936_101,
        236_101,
        "GroupLead",
        1,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );
    let (_near, _ni, near_realm, _nc, near_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        0,
        0,
        1519,
        936_102,
        236_102,
        "NearPeer",
        1,
        0,
        Position::new(25.0, 0.0, 0.0, 0.0),
    );
    let (_far, _fi, far_realm, _fc, far_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        0,
        0,
        1519,
        936_103,
        236_103,
        "FarPeer",
        1,
        0,
        Position::new(250.0, 0.0, 0.0, 0.0),
    );
    let (_other, _oi, other_realm, _oc, other_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        1,
        0,
        1657,
        936_104,
        236_104,
        "OtherMapPeer",
        1,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
    );

    let mut group = GroupInfo::new(leader_guid);
    group.members.extend([near_guid, far_guid, other_guid]);
    let gid = group.group_guid;
    group_reg.register_group_like_cpp(gid, group);
    SessionHubHostLikeCpp::core(&leader).with_owned_player_mut_like_cpp(|p| {
        p.set_group_like_cpp(Some(PlayerGroupState {
            group_guid: ObjectGuid::create_group(gid),
            leader_guid,
            role_mask: 0,
            subgroup: 0,
        }));
    });

    // Send CMSG_CHAT_MESSAGE_AFK -> sets AFK flag and GROUP_UPDATE_FLAG_STATUS_LIKE_CPP.
    let afk_entry = registered_handler_entries_like_cpp()
        .into_iter()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageAfk)
        .unwrap();
    (afk_entry.handler)(&mut leader, &catalogs, chat_afk_packet("brb")).await;

    let now = unix_now() as u64;
    let early = tick_player_gameplay_timers_like_cpp(
        &mut leader,
        GROUP_UPDATE_INTERVAL_MS_LIKE_CPP - 1,
        now,
        corpse_catalogs,
    )
    .await;
    assert_eq!(early.group_oor_updates_sent, 0);
    assert!(drain_opcodes(&far_realm).is_empty());

    let due = tick_player_gameplay_timers_like_cpp(&mut leader, 1, now, corpse_catalogs).await;
    assert_eq!(due.group_oor_updates_sent, 2);
    assert!(
        drain_opcodes(&near_realm).is_empty(),
        "in-range peer (25y <= 100y) must not receive OOR full state"
    );
    assert!(drain_opcodes(&far_realm).contains(&(ServerOpcodes::PartyMemberFullState as u16)));
    assert!(drain_opcodes(&other_realm).contains(&(ServerOpcodes::PartyMemberFullState as u16)));

    // 2. Delayed mail arrival: deliver future mail (suppress premature NotifyReceivedMail), then arrive on tick.
    let future_ts = now + 3_600;
    let delayed_mail = PlayerMailRecord {
        mail_id: 88_236,
        deliver_time: future_ts,
        expire_time: future_ts + 86_400,
        subject: "Delayed Package".into(),
        ..Default::default()
    };
    assert!(registry.deliver_online_mail_like_cpp(leader_guid, delayed_mail, Vec::new(), 3600.0));
    assert!(
        drain_opcodes(&leader_realm).is_empty(),
        "premature SMSG_NOTIFY_RECEIVED_MAIL must be suppressed for delayed mail"
    );
    let pre =
        tick_player_gameplay_timers_like_cpp(&mut leader, 100, now + 100, corpse_catalogs).await;
    assert_eq!(pre.delayed_mails_notified, 0);
    assert!(drain_opcodes(&leader_realm).is_empty());

    let arrived =
        tick_player_gameplay_timers_like_cpp(&mut leader, 100, future_ts, corpse_catalogs).await;
    assert_eq!(arrived.delayed_mails_notified, 1);
    assert!(drain_opcodes(&leader_realm).contains(&(ServerOpcodes::NotifyReceivedMail as u16)));

    // 3. ToggleAFK Battleground auto-leave vs GM & Arena exemptions (`Player.cpp:1209-1210`).
    let (mut bg_player, bg_inst, bg_realm, _bc, _bg_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        489,
        55,
        3277,
        936_201,
        236_201,
        "WsgAfk",
        1,
        0,
        Position::new(1000.0, 1400.0, 300.0, 0.0),
    );
    let (mut bg_gm, _gi, _gr, _gc, _gm_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        489,
        55,
        3277,
        936_202,
        236_202,
        "WsgGm",
        1,
        3,
        Position::new(1005.0, 1400.0, 300.0, 0.0),
    );
    let (mut arena_player, _ai, _ar, _ac, _arena_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        559,
        77,
        3698,
        936_203,
        236_203,
        "ArenaAfk",
        1,
        0,
        Position::new(4050.0, 2920.0, 13.0, 0.0),
    );

    let entry_pos = Position::new(-8900.0, 500.0, 95.0, 0.0);
    let entry_point = PlayerBattlegroundEntryPointLikeCpp {
        map_id: 0,
        position: entry_pos,
        taxi_path: [0, 0],
        mount_spell: 0,
    };
    SessionHubHostLikeCpp::core(&bg_player).with_owned_player_mut_like_cpp(|p| {
        p.set_battleground_context_like_cpp(2, 489); // WSG
        p.set_battleground_instance_id_like_cpp(55);
        p.gameplay_state_mut().bg_entry_point = Some(entry_point);
    });
    SessionHubHostLikeCpp::core(&bg_gm).with_owned_player_mut_like_cpp(|p| {
        p.set_game_master_like_cpp(true);
        p.set_battleground_context_like_cpp(2, 489);
        p.set_battleground_instance_id_like_cpp(55);
        p.gameplay_state_mut().bg_entry_point = Some(entry_point);
    });
    SessionHubHostLikeCpp::core(&arena_player).with_owned_player_mut_like_cpp(|p| {
        p.set_battleground_context_like_cpp(4, 559); // Nagrand Arena
        p.set_battleground_instance_id_like_cpp(77);
        p.gameplay_state_mut().bg_entry_point = Some(entry_point);
    });

    (afk_entry.handler)(&mut bg_player, &catalogs, chat_afk_packet("gone")).await;
    (afk_entry.handler)(&mut bg_gm, &catalogs, chat_afk_packet("gm afk")).await;
    (afk_entry.handler)(&mut arena_player, &catalogs, chat_afk_packet("arena afk")).await;

    let _ = drain_opcodes(&bg_inst);
    let _ = drain_opcodes(&bg_realm);
    let bg_out =
        tick_player_gameplay_timers_like_cpp(&mut bg_player, 100, now, corpse_catalogs).await;
    assert_eq!(
        bg_out.afk_bg_leaves, 1,
        "non-GM AFK player must be removed from non-arena BG"
    );
    let bg_cleared = SessionHubHostLikeCpp::core(&bg_player)
        .with_owned_player_like_cpp(|p| {
            p.battleground_state_like_cpp()
                .battleground_instance_id_like_cpp()
                .unwrap_or(0)
        })
        .unwrap_or(99);
    assert_eq!(bg_cleared, 0, "BG context must be cleared after AFK leave");
    let mut bg_ops = drain_opcodes(&bg_realm);
    bg_ops.extend(drain_opcodes(&bg_inst));
    assert!(
        bg_ops.contains(&(ServerOpcodes::TransferPending as u16))
            || bg_ops.contains(&(ServerOpcodes::NewWorld as u16)),
        "far-teleport return to BG entry point must emit TransferPending/NewWorld (got {bg_ops:?})"
    );

    let gm_out = tick_player_gameplay_timers_like_cpp(&mut bg_gm, 100, now, corpse_catalogs).await;
    assert_eq!(
        gm_out.afk_bg_leaves, 0,
        "GM must be exempt from AFK BG leave"
    );
    assert_eq!(SessionHubHostLikeCpp::core(&bg_gm).current_map_id, 489);

    let arena_out =
        tick_player_gameplay_timers_like_cpp(&mut arena_player, 100, now, corpse_catalogs).await;
    assert_eq!(
        arena_out.afk_bg_leaves, 0,
        "Arena player must not be removed on AFK"
    );
    assert_eq!(
        SessionHubHostLikeCpp::core(&arena_player).current_map_id,
        559
    );
}
