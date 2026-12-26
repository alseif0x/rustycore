// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.239 end-to-end integration tests:
//! 1. Live `Player::Update` online `RestMgr::Update`, `m_zoneUpdateTimer` tavern exit,
//!    `SPELL_PVP_RULES_ENABLED` (`134735`) refresh, `UpdateAfkReport` decay,
//!    `m_weaponChangeTimer` countdown, `m_Played_time` live increment, `_instanceResetTimes`
//!    pruning, and `CinematicMgr::UpdateCinematicLocation` lookahead / 10s grace force-end.
//! 2. `Group::Update` 2-minute offline-leader handover (`SelectNewPartyOrRaidLeader` raid
//!    assistant-first + party fallback + REALM `GroupNewLeader` & `PartyUpdate`) and
//!    `Guild::Member` in-memory `AFK`/`DND` flags via live chat away toggles.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::{ObjectGuid, Position};
use wow_data::{AreaTriggerDb2Entry, AreaTriggerDb2Store, Db2Position3, MapEntry, MapStore};
use wow_entities::{
    AuraApplicationLikeCpp, CinematicFlyByFrameLikeCpp, CombatReferenceState, Player,
};
use wow_instances::InstanceLockMgr;
use wow_map::MapKey;
use wow_packet::WorldPacket;
use wow_social::group::{GroupInfo, GroupRegistry, MEMBER_FLAG_ASSISTANT_LIKE_CPP};
use wow_social::group_offline_leader::{
    GROUP_LEADER_OFFLINE_HANDOVER_MS_LIKE_CPP, GroupLeaderOfflineTrackerLikeCpp,
};
use wow_social::guild::{GuildMemberSeed, GuildRegistry, member_flags};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{SessionHandlerCatalogsLikeCpp, SessionState, WorldSession};
use wow_world_application::{
    BG_AFK_REPORT_WINDOW_SECS_LIKE_CPP, SPELL_PVP_RULES_ENABLED_LIKE_CPP,
    WEAPON_CHANGE_TIMER_MS_LIKE_CPP, ZONE_UPDATE_INTERVAL_MS_LIKE_CPP,
    tick_player_online_rest_zone_pvp_and_cinematic_like_cpp,
};
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_instances::REST_FLAG_IN_TAVERN_LIKE_CPP;
use wow_world_social::{
    OfflineLeaderMemberSnapshotLikeCpp, build_offline_leader_handover_realm_packets_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

fn opcode_of(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}

fn test_map_store() -> Arc<MapStore> {
    Arc::new(MapStore::from_entries([MapEntry {
        id: 0,
        instance_type: 0,
        expansion_id: 0,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    }]))
}

#[allow(clippy::too_many_arguments)]
fn spawn_session_player(
    canonical: &wow_world::session::SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    group_reg: &Arc<GroupRegistry>,
    guilds: &Arc<GuildRegistry>,
    lock_mgr: &Arc<RwLock<InstanceLockMgr>>,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    pos: Position,
) -> (
    WorldSession,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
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
        u.set_level(40);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        player.set_next_level_xp(50_000);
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
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.into(),
        0,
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
        core.current_map_id = 0;
        core.directory.group_registry = Some(Arc::clone(group_reg));
        core.directory.guild_registry = Some(Arc::clone(guilds));
        core.instance_lock_mgr = Some(Arc::clone(lock_mgr));
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);

    let reg = PlayerSessionRegistrationLikeCpp {
        identity: PlayerDirectoryIdentityLikeCpp::new(name, account_id, 0, 1, 1, 0, 2),
        placement: PlayerDirectoryPlacementLikeCpp {
            map_id: 0,
            instance_id: 0,
            position: pos,
            is_in_world: true,
            level: 40,
            is_alive: true,
        },
        active_loot_rolls: Vec::new(),
        realm_send_tx: tx_realm,
        send_tx: tx_inst,
        command_tx: cmd_tx,
        session_phase_tx: detached_session_phase_rail_like_cpp(),
        durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
            DurableCreatureRuntimeCommandsLikeCpp::default(),
        )),
        client_visible_guids_like_cpp: Default::default(),
        client_visible_transports_like_cpp: Default::default(),
        advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
        visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
    };
    let _ = registry.register_or_replace(guid, reg, Default::default());
    (session, rx_inst, rx_realm, guid)
}

#[test]
fn player_world_ticks_online_rest_tavern_exit_pvp_aura_cinematic_and_timers_e2e() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let group_reg = Arc::new(GroupRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));

    // Player stands at (500, 0, 0), far outside inn trigger 77 at (0, 0, 0) radius 20.
    let (mut session, rx_inst, _rx_realm, guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        23901,
        239_001,
        "OnlineTickP239",
        Position::xyz(500.0, 0.0, 0.0),
    );
    let at_store = AreaTriggerDb2Store::from_entries([AreaTriggerDb2Entry {
        id: 77,
        message: String::new(),
        pos: Db2Position3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
        continent_id: 0,
        phase_use_flags: 0,
        phase_id: 0,
        phase_group_id: 0,
        radius: 20.0,
        box_length: 0.0,
        box_width: 0.0,
        box_height: 0.0,
        box_yaw: 0.0,
        shape_type: 0,
        shape_id: 0,
        area_trigger_action_set_id: 0,
        flags: 0,
    }]);

    {
        let mut guard = canonical.lock().unwrap();
        let p = guard
            .find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(guid)
            .unwrap();
        p.mutate_rest_state_like_cpp(|s| {
            s.set_flag_like_cpp(REST_FLAG_IN_TAVERN_LIKE_CPP, 77, || 1_000);
        });
        p.add_instance_enter_time_like_cpp(10, 500);
        p.add_instance_enter_time_like_cpp(11, 2_000);
        p.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
            spell_id: SPELL_PVP_RULES_ENABLED_LIKE_CPP,
            difficulty_id: 0,
            caster_guid: guid,
            slot: 0,
            duration_total: 300_000,
            duration_remaining: 45_000,
            stack_count: 1,
            aura_flags: 0x10,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
        p.unit_mut().subsystems_mut().combat.pvp_refs.insert(
            ObjectGuid::create_player(0, 239_999),
            CombatReferenceState::pvp(),
        );
        let gs = p.gameplay_state_mut();
        gs.bg_afk_reported_count_like_cpp = 3;
        gs.bg_afk_reported_timer_secs_like_cpp = 2_000;
        gs.weapon_change_timer_ms_like_cpp = WEAPON_CHANGE_TIMER_MS_LIKE_CPP;
        gs.cinematic
            .begin_cinematic_like_cpp(42, [1, 0, 0, 0, 0, 0, 0, 0]);
    }

    let frames = [
        CinematicFlyByFrameLikeCpp {
            timestamp_ms: 0,
            position: Position::xyz(0.0, 0.0, 0.0),
        },
        CinematicFlyByFrameLikeCpp {
            timestamp_ms: 4_000,
            position: Position::xyz(40.0, 0.0, 0.0),
        },
    ];

    // Tick 1 (1,500ms @ now=4,600): hits rest bonus, tavern exit (zone timer >= 1s), PvP aura refresh,
    // AFK report decay, weapon timer expiry, +1s played time, instance reset prune, cinematic move.
    let out1 = tick_player_online_rest_zone_pvp_and_cinematic_like_cpp(
        &mut session,
        WEAPON_CHANGE_TIMER_MS_LIKE_CPP.max(ZONE_UPDATE_INTERVAL_MS_LIKE_CPP),
        4_600,
        1.0,
        Some(&at_store),
        &frames,
        true,
    );
    assert!(out1.rest_bonus_updated);
    assert!(out1.zone_tick_fired);
    assert!(out1.afk_report_reset);
    assert!(out1.pvp_rules_aura_refreshed);
    assert!(out1.weapon_timer_expired);
    assert_eq!(out1.played_time_advanced_secs, 1);
    assert_eq!(out1.instance_resets_pruned, 1);
    assert!(out1.cinematic_moved && !out1.cinematic_ended);

    let mut opcodes = Vec::new();
    while let Ok(pkt) = rx_inst.try_recv() {
        opcodes.push(opcode_of(&pkt));
    }
    assert!(
        opcodes.contains(&(ServerOpcodes::AuraUpdate as u16)),
        "expected AuraUpdate for SPELL_PVP_RULES_ENABLED refresh, got {opcodes:?}"
    );
    assert!(
        opcodes.contains(&(ServerOpcodes::UpdateObject as u16)),
        "expected UpdateObject for RestInfo/resting flag update, got {opcodes:?}"
    );

    {
        let guard = canonical.lock().unwrap();
        let p = guard
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(guid)
            .unwrap();
        assert!(p.rest_state_like_cpp().rest_bonus_like_cpp() > 0.0);
        // Outside tavern radius -> REST_FLAG_IN_TAVERN removed on zone tick.
        assert!(
            !p.rest_state_like_cpp()
                .has_rest_flag_like_cpp(REST_FLAG_IN_TAVERN_LIKE_CPP)
        );
        assert_eq!(
            p.unit().subsystems().auras.runtime_applications_like_cpp()[&0].duration_remaining,
            300_000
        );
        let gs = p.gameplay_state();
        assert_eq!(gs.bg_afk_reported_count_like_cpp, 0);
        assert_eq!(
            gs.bg_afk_reported_timer_secs_like_cpp,
            4_600 + BG_AFK_REPORT_WINDOW_SECS_LIKE_CPP
        );
        assert_eq!(gs.weapon_change_timer_ms_like_cpp, 0);
        assert_eq!(p.instance_reset_times_like_cpp().len(), 1);
        assert!(p.instance_reset_times_like_cpp().contains_key(&11));
    }

    // Tick 2 (+13,000ms): cinematic diff = 14,500ms > 4,000 + 10,000ms -> ForceEnd clears cinematic.
    let out2 = tick_player_online_rest_zone_pvp_and_cinematic_like_cpp(
        &mut session,
        13_000,
        4_613,
        1.0,
        Some(&at_store),
        &frames,
        false,
    );
    assert!(out2.cinematic_ended);
    let guard = canonical.lock().unwrap();
    let p = guard
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(guid)
        .unwrap();
    assert!(
        p.gameplay_state()
            .cinematic
            .cinematic_id_like_cpp()
            .is_none()
    );
}

#[tokio::test]
async fn group_offline_leader_handover_and_guild_away_flags_e2e() {
    let canonical = shared_map_manager();
    let registry = Arc::new(PlayerRegistry::new());
    let group_reg = Arc::new(GroupRegistry::new());
    let guilds = Arc::new(GuildRegistry::new());
    let lock_mgr = Arc::new(RwLock::new(InstanceLockMgr::default()));

    let (mut member_sess, _m_inst, m_realm, member_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        23902,
        239_002,
        "MemberP239",
        Position::xyz(0.0, 0.0, 0.0),
    );
    let (_assist_sess, _a_inst, a_realm, assist_guid) = spawn_session_player(
        &canonical,
        &registry,
        &group_reg,
        &guilds,
        &lock_mgr,
        23903,
        239_003,
        "AssistP239",
        Position::xyz(5.0, 0.0, 0.0),
    );

    // 1. Offline raid leader -> after 2 minutes, online raid assistant promoted & REALM packets sent.
    let offline_leader = ObjectGuid::create_player(0, 239_009);
    let mut raid = GroupInfo::new(offline_leader);
    raid.add_member(member_guid);
    raid.add_member(assist_guid);
    raid.convert_to_raid_like_cpp();
    raid.set_assistant_leader_flag_like_cpp(assist_guid, true);
    let gid = raid.group_guid;
    group_reg.register_group_like_cpp(gid, raid);

    let tracker = GroupLeaderOfflineTrackerLikeCpp::default();
    let snaps = group_reg.snapshots();
    assert!(
        tracker
            .tick_offline_group_leader_plans_like_cpp(&snaps, 60_000, |g| {
                registry.current_registration_like_cpp(g).is_some()
            })
            .is_empty()
    );
    let plans = tracker.tick_offline_group_leader_plans_like_cpp(
        &snaps,
        GROUP_LEADER_OFFLINE_HANDOVER_MS_LIKE_CPP - 60_000,
        |g| registry.current_registration_like_cpp(g).is_some(),
    );
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].new_leader, assist_guid);
    let outcome = group_reg
        .change_leader_transition_like_cpp(
            plans[0].group_guid,
            plans[0].previous_leader,
            plans[0].new_leader,
        )
        .unwrap();
    assert_eq!(outcome.facts.1 & MEMBER_FLAG_ASSISTANT_LIKE_CPP, 0);
    assert_eq!(group_reg.get(&gid).unwrap().leader_guid, assist_guid);

    let member_snaps: Vec<_> = outcome
        .group
        .members
        .iter()
        .map(|&m| OfflineLeaderMemberSnapshotLikeCpp {
            guid: m,
            name: registry
                .player_name_query_snapshot_like_cpp(m)
                .map_or_else(String::new, |s| s.name),
            class: 1,
            faction_group: 1,
            online: registry.current_registration_like_cpp(m).is_some(),
        })
        .collect();
    let (nl, updates) = build_offline_leader_handover_realm_packets_like_cpp(
        &outcome.group,
        "AssistP239",
        &member_snaps,
    );
    for (g, pu) in updates {
        let reg = registry.current_registration_like_cpp(g).unwrap();
        let _ = registry.try_send_current_realm_packet(reg, nl.clone());
        let _ = registry.try_send_current_realm_packet(reg, pu);
    }
    for rx in [&m_realm, &a_realm] {
        let nl_pkt = rx.try_recv().expect("GroupNewLeader over REALM");
        assert_eq!(opcode_of(&nl_pkt), ServerOpcodes::GroupNewLeader as u16);
        let pu_pkt = rx.try_recv().expect("PartyUpdate over REALM");
        assert_eq!(opcode_of(&pu_pkt), ServerOpcodes::PartyUpdate as u16);
    }

    // 2. Guild member AFK/DND flags update in memory via live CMSG_CHAT_MESSAGE_AFK / DND.
    let guild = guilds
        .create_guild(
            "AwayFlagGuild",
            GuildMemberSeed {
                guid: member_guid,
                account_id: 23902,
                name: "MemberP239".into(),
                level: 40,
                class_id: 1,
                race_id: 1,
                gender: 0,
                area_id: 0,
                online: true,
                now_unix: 1_700_000_000,
            },
            1_700_000_000,
        )
        .unwrap();
    let guild_id = guild.id;
    assert_eq!(
        guilds
            .get_by_id(guild_id)
            .unwrap()
            .members
            .get(&member_guid)
            .unwrap()
            .flags,
        member_flags::ONLINE
    );

    let catalogs = SessionHandlerCatalogsLikeCpp::default();
    let dispatch: Vec<_> = registered_handler_entries_like_cpp().collect();
    let afk_entry = dispatch
        .iter()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageAfk)
        .expect("ChatMessageAfk handler");
    let dnd_entry = dispatch
        .iter()
        .find(|e| e.opcode == ClientOpcodes::ChatMessageDnd)
        .expect("ChatMessageDnd handler");

    let mk_chat = |msg: &str| {
        let mut p = WorldPacket::new_empty();
        p.write_bits(msg.len() as u32, 11);
        p.write_string(msg);
        WorldPacket::from_bytes(p.data())
    };
    (afk_entry.handler)(&mut member_sess, &catalogs, mk_chat("brb")).await;
    assert_eq!(
        guilds
            .get_by_id(guild_id)
            .unwrap()
            .members
            .get(&member_guid)
            .unwrap()
            .flags,
        member_flags::ONLINE | member_flags::AFK
    );

    (dnd_entry.handler)(&mut member_sess, &catalogs, mk_chat("busy")).await;
    assert_eq!(
        guilds
            .get_by_id(guild_id)
            .unwrap()
            .members
            .get(&member_guid)
            .unwrap()
            .flags,
        member_flags::ONLINE | member_flags::DND
    );

    // Toggle DND off with empty string -> clears DND while keeping ONLINE.
    (dnd_entry.handler)(&mut member_sess, &catalogs, mk_chat("")).await;
    assert_eq!(
        guilds
            .get_by_id(guild_id)
            .unwrap()
            .members
            .get(&member_guid)
            .unwrap()
            .flags,
        member_flags::ONLINE
    );
}
