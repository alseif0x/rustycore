// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! Integration tests for combat-resurrection recharge ticking (`InstanceScript::UpdateCombatResurrection`)
//! and `PlayerAchievementMgr::SendAchievementEarned` chat / guild / realm-first broadcasts (`P2.104`).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::encounter_and_phase_hooks::PENDING_ENCOUNTER_QUEUE_TEST_LOCK;
use super::*;

fn decode_achievement_chat(
    payload: &[u8],
) -> (u8, u32, ObjectGuid, ObjectGuid, ObjectGuid, i32, String) {
    let mut pkt = WorldPacket::from_bytes(payload);
    let msg_type = pkt.read_uint8().unwrap();
    let language = pkt.read_uint32().unwrap();
    let sender_guid = pkt.read_packed_guid().unwrap();
    let sender_guild_guid = pkt.read_packed_guid().unwrap();
    let sender_account_guid = pkt.read_packed_guid().unwrap();
    let _target = pkt.read_packed_guid().unwrap();
    let _target_vrealm = pkt.read_uint32().unwrap();
    let _sender_vrealm = pkt.read_uint32().unwrap();
    let achievement_id = pkt.read_int32().unwrap();
    let _display_time = pkt.read_float().unwrap();
    let _spell_id = pkt.read_int32().unwrap();
    let sender_len = pkt.read_bits(11).unwrap() as usize;
    let target_len = pkt.read_bits(11).unwrap() as usize;
    let prefix_len = pkt.read_bits(5).unwrap() as usize;
    let channel_len = pkt.read_bits(7).unwrap() as usize;
    let text_len = pkt.read_bits(12).unwrap() as usize;
    let _flags = pkt.read_bits(15).unwrap();
    let _hide = pkt.read_bit().unwrap();
    let _fake = pkt.read_bit().unwrap();
    let _unused = pkt.read_bit().unwrap();
    let _has_chan = pkt.read_bit().unwrap();
    pkt.reset_bits();
    let _sender_name = pkt.read_string(sender_len).unwrap();
    let _target_name = pkt.read_string(target_len).unwrap();
    let _prefix = pkt.read_string(prefix_len).unwrap();
    let _channel = pkt.read_string(channel_len).unwrap();
    let text = pkt.read_string(text_len).unwrap();
    (
        msg_type,
        language,
        sender_guid,
        sender_guild_guid,
        sender_account_guid,
        achievement_id,
        text,
    )
}

#[test]
fn p2_104_combat_resurrection_tick_skips_snapshot_until_due_and_preserves_zero_player_quirk() {
    use wow_world::session::{
        SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_creature::SmartScriptInstanceDataEventLikeCpp;
    use wow_world_instances::{
        InstanceScriptStateLikeCpp, instance_script_clear_like_cpp,
        instance_script_combat_resurrections_like_cpp, instance_script_register_like_cpp,
    };

    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (map_id, inst_id, empty_inst_id) = (533_u16, 104_001_u32, 104_002_u32);
    instance_script_clear_like_cpp(map_id, inst_id);
    instance_script_clear_like_cpp(map_id, empty_inst_id);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_401),
        "Tank",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let p2 = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_402),
        "Healer",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(5.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let p_other = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_403),
        "Other",
        "enUS",
        1,
        map_id,
        104_003,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    instance_script_register_like_cpp(InstanceScriptStateLikeCpp::new_like_cpp(
        map_id,
        inst_id,
        [b'N', b'X'],
        1,
    ));

    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
    let snapshot_calls = AtomicUsize::new(0);
    let snapshot = || {
        snapshot_calls.fetch_add(1, Ordering::Relaxed);
        registry.creature_text_recipients(|_| None)
    };
    let mut dirty = Vec::new();

    // Start boss 0 -> InProgress (1): 2 players => interval = 5_400_000 / 2 = 2_700_000 ms.
    let mut start = SmartScriptTickSummaryLikeCpp::default();
    start
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id: inst_id,
            field: 0,
            data: 1,
            is_boss_state: true,
            guid: None,
        });
    let _ = deliver_creature_text_packets_like_cpp(
        &hook(
            &catalogs,
            &manager,
            &snapshot,
            &|_| None,
            None,
            0,
            Some(&start),
            &mut dirty,
        ),
        &registry,
    );
    drain_packets(&p1.send_rx);
    drain_packets(&p2.send_rx);
    snapshot_calls.store(0, Ordering::Relaxed);

    // Non-expiring tick decrements timer without snapshotting recipients or emitting packets.
    let mid = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        700_000,
        None,
        &mut dirty,
    );
    assert!(mid.is_empty());
    assert_eq!(snapshot_calls.load(Ordering::Relaxed), 0);
    let cres_mid = instance_script_combat_resurrections_like_cpp(map_id, inst_id).unwrap();
    assert_eq!(
        (
            cres_mid.charges(),
            cres_mid.timer_ms(),
            cres_mid.timer_started()
        ),
        (1, 2_000_000, true)
    );

    // Expiring tick grants charge 2 with recovery 2_700_000 ms on instance channel only.
    let due = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        2_000_000,
        None,
        &mut dirty,
    );
    assert_eq!(snapshot_calls.load(Ordering::Relaxed), 1);
    assert_eq!(deliver_creature_text_packets_like_cpp(&due, &registry), 2);
    for ep in [&p1, &p2] {
        let pkts = drain_packets(&ep.send_rx);
        assert_eq!(pkts.len(), 1);
        assert_eq!(
            pkts[0].0,
            ServerOpcodes::InstanceEncounterGainCombatResurrectionCharge as u16
        );
        let mut r = WorldPacket::from_bytes(&pkts[0].1);
        assert_eq!(r.read_int32().unwrap(), 2);
        assert_eq!(r.read_uint32().unwrap(), 2_700_000);
        assert!(drain_packets(&ep.realm_send_rx).is_empty());
    }
    assert!(drain_packets(&p_other.send_rx).is_empty());
    let cres_after = instance_script_combat_resurrections_like_cpp(map_id, inst_id).unwrap();
    assert_eq!(
        (
            cres_after.charges(),
            cres_after.timer_ms(),
            cres_after.timer_started()
        ),
        (2, 2_700_000, true)
    );

    // Empty instance (player_count == 0) reproduces C++ verbatim: timer_ms == 0, timer_started == true, charge += 1.
    let mut empty_script =
        InstanceScriptStateLikeCpp::new_like_cpp(map_id, empty_inst_id, [b'N', b'X'], 1);
    empty_script
        .combat_resurrections
        .initialize_like_cpp(1, 500_000);
    instance_script_register_like_cpp(empty_script);
    let _ = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        500_000,
        None,
        &mut dirty,
    );
    let after_zero = instance_script_combat_resurrections_like_cpp(map_id, empty_inst_id).unwrap();
    assert_eq!(after_zero.charges(), 2);
    assert_eq!(after_zero.timer_ms(), 0);
    assert!(after_zero.timer_started());

    instance_script_clear_like_cpp(map_id, inst_id);
    instance_script_clear_like_cpp(map_id, empty_inst_id);
}

#[test]
fn p2_104_achievement_broadcast_guild_local_and_realm_first_with_gender_text() {
    use wow_social::guild::{GuildMemberSeed, GuildRegistry};
    use wow_world::session::{
        BossEncounterPostLifecycleConfigLikeCpp, SmartScriptTickSummaryLikeCpp,
        boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::{
        ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP, CriteriaEntryLikeCpp,
        CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp,
        CriteriaTypeLikeCpp,
    };
    use wow_world_creature::SmartScriptTriggeredGameEventLikeCpp;

    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (map_id, inst_id) = (533_u16, 104_100_u32);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let earner = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_411),
        "Jaina",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let near = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_412),
        "NearAlly",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(10.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let far = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_413),
        "FarAlly",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(60.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let phased = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_414),
        "PhasedAlly",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(5.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let guildmate = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_415),
        "Guildie",
        "enUS",
        1,
        0,
        0,
        Position::new(500.0, 500.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    {
        let mut g = manager.lock().unwrap();
        let m = g
            .find_map_mut(u32::from(map_id), inst_id)
            .unwrap()
            .map_mut();
        m.get_typed_player_mut(earner.guid)
            .unwrap()
            .set_native_gender(wow_constants::Gender::Female); // Female -> text1
        m.get_typed_player_mut(phased.guid)
            .unwrap()
            .unit_mut()
            .world_mut()
            .phase_shift_mut()
            .insert(777);
    }

    let guild_registry = Arc::new(GuildRegistry::new());
    let mk_seed = |guid, name: &str| GuildMemberSeed {
        guid,
        account_id: guid.counter() as u32,
        name: name.to_owned(),
        level: 80,
        class_id: 1,
        race_id: 1,
        gender: 0,
        area_id: 0,
        online: true,
        now_unix: 1_700_000_000,
    };
    let guild = guild_registry
        .create_guild("Kirin Tor", mk_seed(earner.guid, "Jaina"), 1_700_000_000)
        .unwrap();
    let expected_guild_guid =
        ObjectGuid::create_guild(HighGuid::Guild, earner.guid.realm_id(), guild.id as i64);
    guild_registry
        .invite_member(earner.guid, guildmate.guid, "Guildie", true, 1_700_000_001)
        .unwrap();
    guild_registry
        .accept_invite(mk_seed(guildmate.guid, "Guildie"))
        .unwrap();

    let bct = Arc::new(BroadcastTextStore::from_entries([BroadcastTextEntry {
        id: 29_245,
        text: "%s has earned the achievement $a! (m)".into(),
        text1: "%s has earned the achievement $a! (f)".into(),
        language_id: 0,
        condition_id: 0,
        emotes_id: 0,
        flags: 0,
        chat_bubble_duration_ms: 0,
        voice_over_priority_id: 0,
        sound_kit_id: [0, 0],
        emote_id: [0; 3],
        emote_delay: [0; 3],
    }]));

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    for (event_id, cid, tid, aid, flags) in [
        (104_201, 104_301, 104_401, 104_501, 0),
        (
            104_202,
            104_302,
            104_402,
            104_502,
            ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP,
        ),
    ] {
        cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
            id: cid,
            criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent,
            asset: event_id,
            start_event: 0,
            start_asset: 0,
            start_timer_secs: 0,
            fail_event: 0,
            fail_asset: 0,
            reset_on_start: false,
        });
        cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
            id: tid,
            parent_id: 0,
            criteria_id: Some(cid),
            operator: CriteriaTreeOperatorLikeCpp::Complete,
            amount: 1,
            flags: 0,
            achievement_id: Some(aid),
        });
        cat.insert_achievement_flags_like_cpp(aid, flags);
    }

    let mut catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    catalogs.broadcast_texts = Some(bct);
    let hook =
        boss_encounter_post_lifecycle_hook_like_cpp(BossEncounterPostLifecycleConfigLikeCpp {
            encounter_lock: None,
            lfg: None,
            guild_registry: Some(guild_registry),
            arena_persistence: None,
        });
    let snapshot = || registry.creature_text_recipients(|_| None);
    let mut dirty = Vec::new();

    // 1. Normal achievement (104_501):
    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id: inst_id,
            event_id: 104_201,
            source_guid: Some(earner.guid),
            target_guid: None,
        });
    let deliv = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    // Exact delivery order: CriteriaUpdate(earner) -> GuildAchievement(guildmate) ->
    // Achievement(earner, near) -> AchievementEarned(earner, near).
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv, &registry), 6);

    let earner_realm = drain_packets(&earner.realm_send_rx);
    assert_eq!(earner_realm.len(), 1); // earner does NOT get GuildAchievement
    assert_eq!(earner_realm[0].0, ServerOpcodes::Chat as u16);
    let expected_account_guid = ObjectGuid::create_global(
        HighGuid::WowAccount,
        0,
        i64::from(earner.guid.counter() as u32),
    );
    assert_eq!(
        decode_achievement_chat(&earner_realm[0].1),
        (
            0x2E,
            0,
            earner.guid,
            expected_guild_guid,
            expected_account_guid,
            104_501,
            "%s has earned the achievement $a! (f)".into()
        )
    );
    let near_realm = drain_packets(&near.realm_send_rx);
    assert_eq!(near_realm.len(), 1);
    assert_eq!(decode_achievement_chat(&near_realm[0].1).0, 0x2E);
    let gm_realm = drain_packets(&guildmate.realm_send_rx);
    assert_eq!(gm_realm.len(), 1);
    assert_eq!(
        decode_achievement_chat(&gm_realm[0].1),
        (
            0x2F,
            0,
            earner.guid,
            expected_guild_guid,
            expected_account_guid,
            104_501,
            "%s has earned the achievement $a! (f)".into()
        )
    );
    assert!(drain_packets(&far.realm_send_rx).is_empty());
    assert!(drain_packets(&phased.realm_send_rx).is_empty());

    assert_eq!(
        drain_packets(&earner.send_rx)
            .iter()
            .map(|(op, _)| *op)
            .collect::<Vec<_>>(),
        vec![
            ServerOpcodes::CriteriaUpdate as u16,
            ServerOpcodes::AchievementEarned as u16
        ]
    );
    assert_eq!(
        drain_packets(&near.send_rx)
            .iter()
            .map(|(op, _)| *op)
            .collect::<Vec<_>>(),
        vec![ServerOpcodes::AchievementEarned as u16]
    );
    assert!(drain_packets(&far.send_rx).is_empty());
    assert!(drain_packets(&phased.send_rx).is_empty());
    assert!(drain_packets(&guildmate.send_rx).is_empty());

    // 2. Realm-first kill achievement (104_502):
    let mut smart_rf = SmartScriptTickSummaryLikeCpp::default();
    smart_rf
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id: inst_id,
            event_id: 104_202,
            source_guid: Some(earner.guid),
            target_guid: None,
        });
    let deliv_rf = hook(
        &catalogs,
        &manager,
        &snapshot,
        &|_| None,
        None,
        0,
        Some(&smart_rf),
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliv_rf, &registry);

    // Guildmate gets GuildAchievement first, then BroadcastAchievement (no CHAT_MSG_ACHIEVEMENT).
    let gm_rf = drain_packets(&guildmate.realm_send_rx);
    assert_eq!(
        gm_rf.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::Chat as u16,
            ServerOpcodes::BroadcastAchievement as u16
        ]
    );
    assert_eq!(decode_achievement_chat(&gm_rf[0].1).0, 0x2F);

    // Every other in-world player gets only BroadcastAchievement on realm channel.
    for ep in [&earner, &near, &far, &phased] {
        let pkts = drain_packets(&ep.realm_send_rx);
        assert_eq!(pkts.len(), 1);
        assert_eq!(pkts[0].0, ServerOpcodes::BroadcastAchievement as u16);
        let mut r = WorldPacket::from_bytes(&pkts[0].1);
        let len = r.read_bits(7).unwrap() as usize;
        let is_guild = r.read_bit().unwrap();
        r.reset_bits();
        assert!(!is_guild);
        assert_eq!(r.read_packed_guid().unwrap(), earner.guid);
        assert_eq!(r.read_uint32().unwrap(), 104_502);
        assert_eq!(r.read_string(len).unwrap(), "Jaina");
    }
    assert_eq!(
        drain_packets(&earner.send_rx)
            .iter()
            .map(|(op, _)| *op)
            .collect::<Vec<_>>(),
        vec![
            ServerOpcodes::CriteriaUpdate as u16,
            ServerOpcodes::AchievementEarned as u16
        ]
    );
    assert_eq!(drain_packets(&near.send_rx).len(), 1);
    assert!(drain_packets(&far.send_rx).is_empty());
    assert!(drain_packets(&phased.send_rx).is_empty());
    assert!(drain_packets(&guildmate.send_rx).is_empty());
}

#[test]
fn p2_107_resurrect_response_consumes_combat_res_and_broadcasts_or_preserves_request() {
    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        use wow_constants::DeathState;
        use wow_entities::PlayerResurrectionRequestLikeCpp;
        use wow_world::session::registry::build_dispatch_table;
        use wow_world::session::{SessionHandlerCatalogsLikeCpp, WorldSession};
        use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
        use wow_world_entities::CorpseHandlerHostLikeCpp;
        use wow_world_instances::{
            EncounterStateLikeCpp, InstanceScriptStateLikeCpp, instance_script_clear_like_cpp,
            instance_script_combat_resurrections_like_cpp, instance_script_register_like_cpp,
        };

        let (map_id, inst_id, other_inst) = (533_u16, 107_100_u32, 107_101_u32);
        instance_script_clear_like_cpp(map_id, inst_id);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let registry = Arc::new(PlayerRegistry::new());
        registry.bind_canonical_map_manager(Arc::clone(&manager));

        let victim_guid = ObjectGuid::create_player(1, 10_701);
        let victim = register_player_in_instance(
            &manager,
            &registry,
            victim_guid,
            "DeadTank",
            "enUS",
            1,
            map_id,
            inst_id,
            Position::new(0.0, 0.0, 0.0, 0.0),
            0,
            0,
            false,
        );
        let healer = register_player_in_instance(
            &manager,
            &registry,
            ObjectGuid::create_player(1, 10_702),
            "Druid",
            "enUS",
            1,
            map_id,
            inst_id,
            Position::new(5.0, 0.0, 0.0, 0.0),
            0,
            0,
            false,
        );
        // Beyond VISIBILITY_RADIUS (~100yd) to prove whole-instance Map::SendToPlayers delivery.
        let far_raider = register_player_in_instance(
            &manager,
            &registry,
            ObjectGuid::create_player(1, 10_703),
            "FarDps",
            "enUS",
            1,
            map_id,
            inst_id,
            Position::new(1_000.0, 0.0, 0.0, 0.0),
            0,
            0,
            false,
        );
        let other = register_player_in_instance(
            &manager,
            &registry,
            ObjectGuid::create_player(1, 10_704),
            "OtherInst",
            "enUS",
            1,
            map_id,
            other_inst,
            Position::new(0.0, 0.0, 0.0, 0.0),
            0,
            0,
            false,
        );
        let victim_handle = victim.handle;
        let req = PlayerResurrectionRequestLikeCpp {
            resurrecter: healer.guid,
            map_id: u32::from(map_id),
            position: Position::new(2.0, 0.0, 0.0, 0.0),
            health: 500,
            mana: 0,
            aura: 0,
        };
        {
            let mut g = manager.lock().unwrap();
            let p = g
                .find_map_mut(u32::from(map_id), inst_id)
                .unwrap()
                .map_mut()
                .get_typed_player_mut(victim_guid)
                .unwrap();
            p.unit_mut().set_death_state(DeathState::Dead);
            p.unit_mut().set_health(0);
            p.set_resurrection_request_like_cpp(req);
        }

        let mut script = InstanceScriptStateLikeCpp::new_like_cpp(map_id, inst_id, [b'N', b'X'], 1);
        script.bosses[0].state = EncounterStateLikeCpp::InProgress;
        script.combat_resurrections.initialize_like_cpp(0, 540_000);
        instance_script_register_like_cpp(script);

        let (_ptx, prx) = flume::bounded(8);
        let (stx, _srx) = flume::unbounded();
        let mut session = WorldSession::new(
            1,
            "DeadTank".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            prx,
            stx,
            build_dispatch_table(),
        );
        session.set_canonical_map_manager(Arc::clone(&manager));
        session.set_player_registry(Arc::clone(&registry));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(victim_guid);
            core.player_handle_like_cpp = Some(victim_handle);
            core.current_map_id = map_id;
        }
        session.set_state(SessionState::LoggedIn);
        let catalogs = SessionHandlerCatalogsLikeCpp::default();
        let mk_pkt = |resurrecter: ObjectGuid| {
            let mut pkt = WorldPacket::new_empty();
            pkt.write_packed_guid(&resurrecter);
            pkt.write_uint32(0);
            WorldPacket::from_bytes(&pkt.into_data())
        };

        // 1. 0 charges -> rejected without clearing request or admitting delayed_after_teleport.
        CorpseHandlerHostLikeCpp::handle_resurrect_response_with_catalogs_like_cpp(
            &mut session,
            &catalogs,
            mk_pkt(healer.guid),
        )
        .await;
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(victim_handle, |p| {
                assert_eq!(p.gameplay_state().resurrection.request, Some(req));
                assert!(
                    p.gameplay_state()
                        .resurrection
                        .delayed_after_teleport
                        .is_none()
                );
            })
            .unwrap();
        assert!(drain_packets(&victim.send_rx).is_empty());

        // 2. Grant 1 charge; mismatched resurrecter must NOT consume charge.
        let mut script1 =
            InstanceScriptStateLikeCpp::new_like_cpp(map_id, inst_id, [b'N', b'X'], 1);
        script1.bosses[0].state = EncounterStateLikeCpp::InProgress;
        script1.combat_resurrections.initialize_like_cpp(1, 540_000);
        script1.combat_res_charges = 1;
        instance_script_register_like_cpp(script1);
        CorpseHandlerHostLikeCpp::handle_resurrect_response_with_catalogs_like_cpp(
            &mut session,
            &catalogs,
            mk_pkt(far_raider.guid),
        )
        .await;
        assert_eq!(
            instance_script_combat_resurrections_like_cpp(map_id, inst_id)
                .unwrap()
                .charges(),
            1
        );

        // 3. Matching same-instance resurrecter consumes 1 -> 0 and broadcasts 0x27BB to all in instance.
        CorpseHandlerHostLikeCpp::handle_resurrect_response_with_catalogs_like_cpp(
            &mut session,
            &catalogs,
            mk_pkt(healer.guid),
        )
        .await;
        assert_eq!(
            instance_script_combat_resurrections_like_cpp(map_id, inst_id)
                .unwrap()
                .charges(),
            0
        );
        let op_in_combat = ServerOpcodes::InstanceEncounterInCombatResurrection as u16;
        for ep in [&victim, &healer, &far_raider] {
            let hits: Vec<_> = drain_packets(&ep.send_rx)
                .into_iter()
                .filter(|(op, _)| *op == op_in_combat)
                .collect();
            assert_eq!(hits.len(), 1);
            assert!(hits[0].1.is_empty());
        }
        assert!(drain_packets(&other.send_rx).is_empty());

        // 4. Other-instance resurrecter skips combat-res check even with 0 charges.
        let req_other = PlayerResurrectionRequestLikeCpp {
            resurrecter: other.guid,
            ..req
        };
        manager
            .lock()
            .unwrap()
            .with_player_mut_like_cpp(victim_handle, |p| {
                p.unit_mut().set_death_state(DeathState::Dead);
                p.unit_mut().set_health(0);
                p.gameplay_state_mut().resurrection.delayed_after_teleport = None;
                p.set_resurrection_request_like_cpp(req_other);
            })
            .unwrap();
        let _ = drain_packets(&victim.send_rx);
        CorpseHandlerHostLikeCpp::handle_resurrect_response_with_catalogs_like_cpp(
            &mut session,
            &catalogs,
            mk_pkt(other.guid),
        )
        .await;
        assert!(drain_packets(&healer.send_rx).is_empty());
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(victim_handle, |p| {
                assert!(
                    p.unit().is_alive()
                        || p.gameplay_state()
                            .resurrection
                            .delayed_after_teleport
                            .is_some()
                );
            })
            .unwrap();

        instance_script_clear_like_cpp(map_id, inst_id);
    });
}

#[test]
fn p2_107_at_end_of_encounter_cancels_play_scene_auras_after_aura_update() {
    use std::time::Instant;
    use wow_data::spell::aura_types::SPELL_AURA_PLAY_SCENE;
    use wow_data::{SpellEffectInfo, SpellInfo, SpellStore};
    use wow_entities::{AppliedAuraRef, AuraApplicationLikeCpp};
    use wow_world::session::boss_encounter_post_lifecycle_hook_like_cpp;
    use wow_world_instances::push_pending_ended_dungeon_encounter_like_cpp;

    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (map_id, inst_id) = (533_u16, 107_200_u32);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_721),
        "Raider",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::ZERO,
        0,
        0,
        false,
    );
    let mut store = SpellStore::new();
    for (sid, scene_id) in [(107_501, 88), (107_502, 89)] {
        store.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: 6,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                aura_type: Some(SPELL_AURA_PLAY_SCENE),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: 6,
                    effect_aura: SPELL_AURA_PLAY_SCENE,
                    effect_misc_value_1: scene_id,
                    ..Default::default()
                }],
            },
        );
    }
    let (inst_vis, inst_app) = {
        let mut g = manager.lock().unwrap();
        let p = g
            .find_map_mut(u32::from(map_id), inst_id)
            .unwrap()
            .map_mut()
            .get_typed_player_mut(p1.guid)
            .unwrap();
        let iv = p.gameplay_state_mut().scenes.allocate_like_cpp(88, 0);
        let ia = p.gameplay_state_mut().scenes.allocate_like_cpp(89, 0);
        p.insert_player_visible_aura_like_cpp(AuraApplicationLikeCpp {
            spell_id: 107_501,
            difficulty_id: 0,
            caster_guid: p1.guid,
            slot: 0,
            duration_total: 60_000,
            duration_remaining: 60_000,
            stack_count: 1,
            aura_flags: 1,
            effect_mask: 1,
            aura_interrupt_flags: 0,
            aura_interrupt_flags2: 0x0000_0200,
            represented_effect: None,
            represented_amount: 0,
            represented_effect_amounts: Vec::new(),
            represented_misc_value: None,
            represented_multiplier: 1.0,
            applied_at: Instant::now(),
        });
        let aref = AppliedAuraRef {
            spell_id: 107_502,
            caster_guid: p1.guid,
            slot: 1,
            effect_mask: 1,
        };
        p.unit_mut().subsystems_mut().auras.add_applied(aref);
        p.unit_mut()
            .subsystems_mut()
            .auras
            .aura_interrupt_flags
            .insert(aref, (0, 0x0000_0200));
        (iv as i32, ia as i32)
    };
    let catalogs =
        CreatureTextCatalogsLikeCpp::default().with_spell_store_like_cpp(Arc::new(store));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
    push_pending_ended_dungeon_encounter_like_cpp(map_id, inst_id);
    let mut dirty = Vec::new();
    let deliv = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        None,
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliv, &registry);
    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(
        pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::InstanceEncounterEnd as u16,
            ServerOpcodes::AuraUpdate as u16,
            ServerOpcodes::CancelScene as u16,
            ServerOpcodes::CancelScene as u16,
        ]
    );
    assert_eq!(
        WorldPacket::from_bytes(&pkts[2].1).read_int32().unwrap(),
        inst_vis
    );
    assert_eq!(
        WorldPacket::from_bytes(&pkts[3].1).read_int32().unwrap(),
        inst_app
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(u32::from(map_id), inst_id)
            .unwrap()
            .map()
            .get_typed_player(p1.guid)
            .unwrap()
            .gameplay_state()
            .scenes
            .active_count_like_cpp(),
        0
    );
}

#[test]
fn p2_109_cast_prerequisites_rejects_combat_res_spell_when_charges_exhausted() {
    use wow_constants::{DeathState, SpellCastResult};
    use wow_data::spell::attributes::SPELL_ATTR8_ENFORCE_IN_COMBAT_RESSURECTION_LIMIT;
    use wow_data::spell::spell_effect_types::SPELL_EFFECT_RESURRECT;
    use wow_data::{
        EffectiveCoreSpellDb2StoresLikeCpp, SpellCastTimesStore, SpellCastingRequirementsStore,
        SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Store, SpellEffectInfo, SpellInfo,
        SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
        SpellPowerStore, SpellShapeshiftStore, SpellStore,
    };
    use wow_entities::SpellCastMetadata;
    use wow_packet::ServerPacket;
    use wow_packet::packets::spell::{CastFailed, SpellCastVisual};
    use wow_world::session::WorldSession;
    use wow_world::session::registry::build_dispatch_table;
    use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
    use wow_world_instances::{
        EncounterStateLikeCpp, InstanceScriptStateLikeCpp, instance_script_clear_like_cpp,
        instance_script_register_like_cpp,
    };
    use wow_world_spell::check_client_cast_prerequisites_like_cpp;

    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (map_id, inst_id) = (533_u16, 109_100_u32);
    instance_script_clear_like_cpp(map_id, inst_id);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = Arc::new(PlayerRegistry::new());
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let healer = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_901),
        "Druid",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::ZERO,
        0,
        0,
        false,
    );
    let dead = register_player_in_instance(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 10_902),
        "DeadTank",
        "enUS",
        1,
        map_id,
        inst_id,
        Position::new(5.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(dead.handle, |p| {
            p.unit_mut().set_death_state(DeathState::Dead);
            p.unit_mut().set_health(0);
        })
        .unwrap();

    let (combat_res_id, normal_res_id) = (20_484_i32, 50_769_i32);
    let mut attrs_limit = [0_i32; 15];
    attrs_limit[8] = SPELL_ATTR8_ENFORCE_IN_COMBAT_RESSURECTION_LIMIT as i32;
    let misc_store = SpellMiscStore::from_entries([
        SpellMiscEntry {
            id: 1,
            attributes: attrs_limit,
            difficulty_id: 0,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: 8,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
            spell_id: combat_res_id as u32,
        },
        SpellMiscEntry {
            id: 2,
            attributes: [0; 15],
            difficulty_id: 0,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: 8,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
            spell_id: normal_res_id as u32,
        },
    ]);
    let spell_store = SpellStore::new().hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([]),
            misc_store,
            SpellEffectDb2Store::from_entries([]),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    );
    let mk_spell = |spell_id: i32| SpellInfo {
        spell_id,
        cast_time_ms: 2_000,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_RESURRECT,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_RESURRECT,
            ..Default::default()
        }],
    };
    let combat_res = mk_spell(combat_res_id);
    let normal_res = mk_spell(normal_res_id);

    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let mut session = WorldSession::new(
        1,
        "Druid".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        prx,
        stx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(&manager));
    session.set_player_registry(Arc::clone(&registry));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(healer.guid);
        core.player_handle_like_cpp = Some(healer.handle);
        core.current_map_id = map_id;
    }
    wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session)
        .spell_catalogs
        .spell_store = Some(Arc::new(spell_store));
    session.set_state(SessionState::LoggedIn);

    let cast_id = ObjectGuid::create_client(HighGuid::Cast, 1, 0, 1);
    let visual = SpellCastVisual::default();
    let meta = SpellCastMetadata {
        from_client: true,
        ..SpellCastMetadata::default()
    };

    // 1. Encounter InProgress with 0 charges -> rejected with TargetCannotBeResurrected (232).
    let mut script = InstanceScriptStateLikeCpp::new_like_cpp(map_id, inst_id, [b'N', b'X'], 1);
    script.bosses[0].state = EncounterStateLikeCpp::InProgress;
    script.combat_resurrections.initialize_like_cpp(0, 540_000);
    instance_script_register_like_cpp(script);
    assert!(!check_client_cast_prerequisites_like_cpp(
        &mut session,
        &combat_res,
        cast_id,
        &visual,
        dead.guid,
        None,
        2_000,
        true,
        meta,
    ));
    let pkts = drain_packets(&srx);
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].0, ServerOpcodes::CastFailed as u16);
    assert_eq!(
        pkts[0].1,
        CastFailed {
            cast_id,
            spell_id: combat_res_id,
            visual: visual.clone(),
            reason: SpellCastResult::TargetCannotBeResurrected as i32,
            fail_arg1: 0,
            fail_arg2: 0,
        }
        .to_bytes()[2..]
    );
    // Spell without SPELL_ATTR8_ENFORCE_IN_COMBAT_RESSURECTION_LIMIT is unaffected.
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &normal_res,
        cast_id,
        &visual,
        dead.guid,
        None,
        2_000,
        true,
        meta,
    ));
    assert!(drain_packets(&srx).is_empty());

    // 2. Grant 1 charge -> combat-res cast is admitted.
    let mut script1 = InstanceScriptStateLikeCpp::new_like_cpp(map_id, inst_id, [b'N', b'X'], 1);
    script1.bosses[0].state = EncounterStateLikeCpp::InProgress;
    script1.combat_resurrections.initialize_like_cpp(1, 540_000);
    instance_script_register_like_cpp(script1);
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &combat_res,
        cast_id,
        &visual,
        dead.guid,
        None,
        2_000,
        true,
        meta,
    ));
    assert!(drain_packets(&srx).is_empty());

    // 3. 0 charges when encounter is NOT InProgress -> combat-res cast is admitted.
    let mut script_idle =
        InstanceScriptStateLikeCpp::new_like_cpp(map_id, inst_id, [b'N', b'X'], 1);
    script_idle
        .combat_resurrections
        .initialize_like_cpp(0, 540_000);
    instance_script_register_like_cpp(script_idle);
    assert!(check_client_cast_prerequisites_like_cpp(
        &mut session,
        &combat_res,
        cast_id,
        &visual,
        dead.guid,
        None,
        2_000,
        true,
        meta,
    ));
    assert!(drain_packets(&srx).is_empty());

    instance_script_clear_like_cpp(map_id, inst_id);
}

#[test]
fn p2_110_achievement_broadcast_3d_vs_2d_gender_none_account_guid_and_timezones() {
    use wow_world::session::{
        BossEncounterPostLifecycleConfigLikeCpp, SmartScriptTickSummaryLikeCpp,
        boss_encounter_post_lifecycle_hook_like_cpp,
    };
    use wow_world_core::session::{
        CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
        CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_creature::SmartScriptTriggeredGameEventLikeCpp;

    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let (map_id, inst_id) = (533_u16, 110_200_u32);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let reg_tz = |id: i64, name: &str, pos: Position, tz_minutes: i32| {
        let ep = register_player_in_instance(
            &manager,
            &registry,
            ObjectGuid::create_player(1, id),
            name,
            "enUS",
            1,
            map_id,
            inst_id,
            pos,
            0,
            0,
            false,
        );
        if tz_minutes != 0 {
            let (send_tx, send_rx) = flume::unbounded();
            let (realm_tx, realm_send_rx) = flume::unbounded();
            let (cmd_tx, _cmd_rx) = flume::unbounded();
            let mut identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                id as u32,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(ep.handle),
            );
            identity.timezone_offset_minutes = tz_minutes;
            registry.register_or_replace(
                ep.guid,
                PlayerSessionRegistrationLikeCpp {
                    identity,
                    placement: PlayerDirectoryPlacementLikeCpp {
                        map_id,
                        instance_id: inst_id,
                        position: pos,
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
            return TestPlayerEndpoint {
                guid: ep.guid,
                handle: ep.handle,
                send_rx,
                realm_send_rx,
            };
        }
        ep
    };

    // listen_range_say = 25.0, default combat_reach = 1.5 each (3D chat threshold = 28.0).
    let earner = reg_tz(11_011, "Earner", Position::ZERO, -180);
    // Z=35: 2D=0 <= 25 (AchievementEarned), 3D=35 > 28 (NO CHAT_MSG_ACHIEVEMENT).
    let high_z = reg_tz(11_012, "HighZ", Position::new(0.0, 0.0, 35.0, 0.0), 120);
    // X=26: 2D=26 > 25 (NO AchievementEarned), 3D=26 <= 28 (CHAT_MSG_ACHIEVEMENT via combat_reach).
    let edge_reach = reg_tz(11_013, "EdgeReach", Position::new(26.0, 0.0, 0.0, 0.0), 0);

    // C++ `DB2Manager::GetBroadcastTextValue` (`DB2Stores.cpp:1814`): `GENDER_NONE` (2) selects
    // `text1` when default `text1` is non-empty.
    {
        let mut g = manager.lock().unwrap();
        g.with_player_mut_like_cpp(earner.handle, |p| {
            p.set_native_gender(wow_constants::Gender::None);
            p.unit_mut().set_combat_reach(1.5);
        })
        .unwrap();
        g.with_player_mut_like_cpp(high_z.handle, |p| p.unit_mut().set_combat_reach(1.5))
            .unwrap();
        g.with_player_mut_like_cpp(edge_reach.handle, |p| p.unit_mut().set_combat_reach(1.5))
            .unwrap();
    }

    let bct = Arc::new(BroadcastTextStore::from_entries([BroadcastTextEntry {
        id: 29_245,
        text: "male-default".into(),
        text1: "female-only".into(),
        language_id: 0,
        condition_id: 0,
        emotes_id: 0,
        flags: 0,
        chat_bubble_duration_ms: 0,
        voice_over_priority_id: 0,
        sound_kit_id: [0, 0],
        emote_id: [0; 3],
        emote_delay: [0; 3],
    }]));
    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 110_301,
        criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent,
        asset: 110_201,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 110_401,
        parent_id: 0,
        amount: 1,
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        criteria_id: Some(110_301),
        flags: 0,
        achievement_id: Some(110_501),
    });
    cat.insert_achievement_flags_like_cpp(110_501, 0);

    let mut catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    catalogs.broadcast_texts = Some(bct);
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );
    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id: inst_id,
            event_id: 110_201,
            source_guid: Some(earner.guid),
            target_guid: None,
        });
    let mut dirty = Vec::new();
    let deliv = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliv, &registry);

    let earner_chat = drain_packets(&earner.realm_send_rx);
    assert_eq!(earner_chat.len(), 1);
    let (_, _, _, _, acct, aid, text) = decode_achievement_chat(&earner_chat[0].1);
    assert_eq!(
        (acct, aid, text.as_str()),
        (
            ObjectGuid::create_global(HighGuid::WowAccount, 0, 11_011),
            110_501,
            "female-only"
        )
    );
    assert!(drain_packets(&high_z.realm_send_rx).is_empty());
    let high_z_inst = drain_packets(&high_z.send_rx);
    assert_eq!(high_z_inst.len(), 1);
    assert_eq!(high_z_inst[0].0, ServerOpcodes::AchievementEarned as u16);
    assert_eq!(drain_packets(&edge_reach.realm_send_rx).len(), 1);
    assert!(drain_packets(&edge_reach.send_rx).is_empty());

    let read_earned_date = |payload: &[u8]| -> u32 {
        let mut r = WorldPacket::from_bytes(payload);
        let (_s, _e, _id) = (
            r.read_packed_guid().unwrap(),
            r.read_packed_guid().unwrap(),
            r.read_uint32().unwrap(),
        );
        r.read_uint32().unwrap()
    };
    let earner_earned = drain_packets(&earner.send_rx)
        .into_iter()
        .find(|(op, _)| *op == ServerOpcodes::AchievementEarned as u16)
        .unwrap();
    assert_ne!(
        read_earned_date(&earner_earned.1),
        read_earned_date(&high_z_inst[0].1)
    );
}
