// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! Integration tests for combat-resurrection recharge ticking (`InstanceScript::UpdateCombatResurrection`)
//! and `PlayerAchievementMgr::SendAchievementEarned` chat / guild / realm-first broadcasts (`P2.104`).

use std::sync::atomic::{AtomicUsize, Ordering};

use super::encounter_and_phase_hooks::PENDING_ENCOUNTER_QUEUE_TEST_LOCK;
use super::*;

fn decode_achievement_chat(payload: &[u8]) -> (u8, u32, ObjectGuid, ObjectGuid, i32, String) {
    let mut pkt = WorldPacket::from_bytes(payload);
    let msg_type = pkt.read_uint8().unwrap();
    let language = pkt.read_uint32().unwrap();
    let sender_guid = pkt.read_packed_guid().unwrap();
    let sender_guild_guid = pkt.read_packed_guid().unwrap();
    let _acct = pkt.read_packed_guid().unwrap();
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
    (msg_type, language, sender_guid, sender_guild_guid, achievement_id, text)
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

    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
    start.instance_data_events.push(SmartScriptInstanceDataEventLikeCpp {
        map_id,
        instance_id: inst_id,
        field: 0,
        data: 1,
        is_boss_state: true,
        guid: None,
    });
    let _ = deliver_creature_text_packets_like_cpp(
        &hook(&catalogs, &manager, &snapshot, &|_| None, None, 0, Some(&start), &mut dirty),
        &registry,
    );
    drain_packets(&p1.send_rx);
    drain_packets(&p2.send_rx);
    snapshot_calls.store(0, Ordering::Relaxed);

    // Non-expiring tick decrements timer without snapshotting recipients or emitting packets.
    let mid = hook(&catalogs, &manager, &snapshot, &|_| None, None, 700_000, None, &mut dirty);
    assert!(mid.is_empty());
    assert_eq!(snapshot_calls.load(Ordering::Relaxed), 0);
    let cres_mid = instance_script_combat_resurrections_like_cpp(map_id, inst_id).unwrap();
    assert_eq!((cres_mid.charges(), cres_mid.timer_ms(), cres_mid.timer_started()), (1, 2_000_000, true));

    // Expiring tick grants charge 2 with recovery 2_700_000 ms on instance channel only.
    let due = hook(&catalogs, &manager, &snapshot, &|_| None, None, 2_000_000, None, &mut dirty);
    assert_eq!(snapshot_calls.load(Ordering::Relaxed), 1);
    assert_eq!(deliver_creature_text_packets_like_cpp(&due, &registry), 2);
    for ep in [&p1, &p2] {
        let pkts = drain_packets(&ep.send_rx);
        assert_eq!(pkts.len(), 1);
        assert_eq!(pkts[0].0, ServerOpcodes::InstanceEncounterGainCombatResurrectionCharge as u16);
        let mut r = WorldPacket::from_bytes(&pkts[0].1);
        assert_eq!(r.read_int32().unwrap(), 2);
        assert_eq!(r.read_uint32().unwrap(), 2_700_000);
        assert!(drain_packets(&ep.realm_send_rx).is_empty());
    }
    assert!(drain_packets(&p_other.send_rx).is_empty());
    let cres_after = instance_script_combat_resurrections_like_cpp(map_id, inst_id).unwrap();
    assert_eq!((cres_after.charges(), cres_after.timer_ms(), cres_after.timer_started()), (2, 2_700_000, true));

    // Empty instance (player_count == 0) reproduces C++ verbatim: timer_ms == 0, timer_started == true, charge += 1.
    let mut empty_script =
        InstanceScriptStateLikeCpp::new_like_cpp(map_id, empty_inst_id, [b'N', b'X'], 1);
    empty_script.combat_resurrections.initialize_like_cpp(1, 500_000);
    instance_script_register_like_cpp(empty_script);
    let _ = hook(&catalogs, &manager, &snapshot, &|_| None, None, 500_000, None, &mut dirty);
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
        ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP, CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp,
        CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    };
    use wow_world_creature::SmartScriptTriggeredGameEventLikeCpp;

    let _q_guard = PENDING_ENCOUNTER_QUEUE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
        let m = g.find_map_mut(u32::from(map_id), inst_id).unwrap().map_mut();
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
    guild_registry.accept_invite(mk_seed(guildmate.guid, "Guildie")).unwrap();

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
        (104_202, 104_302, 104_402, 104_502, ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP),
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
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(BossEncounterPostLifecycleConfigLikeCpp {
        encounter_lock: None,
        lfg: None,
        guild_registry: Some(guild_registry),
    });
    let snapshot = || registry.creature_text_recipients(|_| None);
    let mut dirty = Vec::new();

    // 1. Normal achievement (104_501):
    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart.triggered_game_events.push(SmartScriptTriggeredGameEventLikeCpp {
        map_id,
        instance_id: inst_id,
        event_id: 104_201,
        source_guid: Some(earner.guid),
        target_guid: None,
    });
    let deliv = hook(&catalogs, &manager, &snapshot, &|_| None, None, 0, Some(&smart), &mut dirty);
    // Exact delivery order: CriteriaUpdate(earner) -> GuildAchievement(guildmate) ->
    // Achievement(earner, near) -> AchievementEarned(earner, near).
    assert_eq!(deliver_creature_text_packets_like_cpp(&deliv, &registry), 6);

    let earner_realm = drain_packets(&earner.realm_send_rx);
    assert_eq!(earner_realm.len(), 1); // earner does NOT get GuildAchievement
    assert_eq!(earner_realm[0].0, ServerOpcodes::Chat as u16);
    assert_eq!(
        decode_achievement_chat(&earner_realm[0].1),
        (0x2E, 0, earner.guid, expected_guild_guid, 104_501, "%s has earned the achievement $a! (f)".into())
    );
    let near_realm = drain_packets(&near.realm_send_rx);
    assert_eq!(near_realm.len(), 1);
    assert_eq!(decode_achievement_chat(&near_realm[0].1).0, 0x2E);
    let gm_realm = drain_packets(&guildmate.realm_send_rx);
    assert_eq!(gm_realm.len(), 1);
    assert_eq!(
        decode_achievement_chat(&gm_realm[0].1),
        (0x2F, 0, earner.guid, expected_guild_guid, 104_501, "%s has earned the achievement $a! (f)".into())
    );
    assert!(drain_packets(&far.realm_send_rx).is_empty());
    assert!(drain_packets(&phased.realm_send_rx).is_empty());

    assert_eq!(
        drain_packets(&earner.send_rx).iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![ServerOpcodes::CriteriaUpdate as u16, ServerOpcodes::AchievementEarned as u16]
    );
    assert_eq!(
        drain_packets(&near.send_rx).iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![ServerOpcodes::AchievementEarned as u16]
    );
    assert!(drain_packets(&far.send_rx).is_empty());
    assert!(drain_packets(&phased.send_rx).is_empty());
    assert!(drain_packets(&guildmate.send_rx).is_empty());

    // 2. Realm-first kill achievement (104_502):
    let mut smart_rf = SmartScriptTickSummaryLikeCpp::default();
    smart_rf.triggered_game_events.push(SmartScriptTriggeredGameEventLikeCpp {
        map_id,
        instance_id: inst_id,
        event_id: 104_202,
        source_guid: Some(earner.guid),
        target_guid: None,
    });
    let deliv_rf =
        hook(&catalogs, &manager, &snapshot, &|_| None, None, 0, Some(&smart_rf), &mut dirty);
    let _ = deliver_creature_text_packets_like_cpp(&deliv_rf, &registry);

    // Guildmate gets GuildAchievement first, then BroadcastAchievement (no CHAT_MSG_ACHIEVEMENT).
    let gm_rf = drain_packets(&guildmate.realm_send_rx);
    assert_eq!(
        gm_rf.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![ServerOpcodes::Chat as u16, ServerOpcodes::BroadcastAchievement as u16]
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
        drain_packets(&earner.send_rx).iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![ServerOpcodes::CriteriaUpdate as u16, ServerOpcodes::AchievementEarned as u16]
    );
    assert_eq!(drain_packets(&near.send_rx).len(), 1);
    assert!(drain_packets(&far.send_rx).is_empty());
    assert!(drain_packets(&phased.send_rx).is_empty());
    assert!(drain_packets(&guildmate.send_rx).is_empty());
}
