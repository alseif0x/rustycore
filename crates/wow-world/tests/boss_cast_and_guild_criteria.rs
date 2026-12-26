// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.117 integration tests:
//! 1. Boss `CastSpell` and SmartAI `pending_casts` wire broadcast (`SMSG_SPELL_START` `0x2C39` +
//!    `SMSG_SPELL_GO` `0x2C3A`, `CONNECTION_TYPE_INSTANCE`) with 2D range and `PhaseShift` gating.
//! 2. Live guild criteria evaluation (`DefeatDungeonEncounter` / `PlayerTriggerGameEvent`) with
//!    single-increment-per-guild deduplication, player-criterion exclusion, guild-scoped tracking
//!    for `SMSG_GUILD_CRITERIA_UPDATE` (`0x29C4`, `CONNECTION_TYPE_REALM`), realm-first
//!    `SMSG_BROADCAST_ACHIEVEMENT` (`0x2BBC`, `guild_achievement = true`), and
//!    `SMSG_GUILD_ACHIEVEMENT_EARNED` (`0x29C5`, `CONNECTION_TYPE_REALM`).

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, Mutex};

static BOSS_DISPATCH_TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

use wow_constants::ServerOpcodes;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE;
use wow_data::{SpellEffectInfo, SpellInfo, SpellStore};
use wow_entities::{Creature, MapObjectRecord, Player};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_social::guild::{GuildMemberSeed, GuildRegistry};
use wow_world::session::{
    BossEncounterPostLifecycleConfigLikeCpp, CreatureTextCatalogsLikeCpp,
    SmartScriptTickSummaryLikeCpp, boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    ACHIEVEMENT_FLAG_GUILD_LIKE_CPP, ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP,
    ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS_LIKE_CPP, CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp,
    CriteriaTreeNodeLikeCpp, CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
    global_guild_achievement_registry_like_cpp,
};
use wow_world_creature::{
    SmartScriptInstanceDataEventLikeCpp, SmartScriptPendingCastLikeCpp,
    SmartScriptTriggeredGameEventLikeCpp, deliver_creature_text_packets_like_cpp,
};
use wow_world_instances::{
    BossEncounterActionLikeCpp, BossSpellTargetLikeCpp, InstanceScriptStateLikeCpp,
    instance_script_clear_like_cpp, instance_script_register_like_cpp,
    push_pending_boss_encounter_actions_like_cpp,
};

struct TestPlayer {
    guid: ObjectGuid,
    send_rx: flume::Receiver<Vec<u8>>,
    realm_rx: flume::Receiver<Vec<u8>>,
    visible: wow_world::session::mailbox::SharedClientVisibleGuidsLikeCpp,
}

#[allow(clippy::too_many_arguments)]
fn spawn_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    map_id: u16,
    instance_id: u32,
    pos: Position,
    tz_offset_minutes: i32,
    extra_phase: Option<u32>,
) -> TestPlayer {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().set_active(true);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        if let Some(phase_id) = extra_phase {
            player.unit_mut().world_mut().phase_shift_mut().clear();
            player
                .unit_mut()
                .world_mut()
                .phase_shift_mut()
                .add_phase_like_cpp(phase_id, wow_constants::phasing::PhaseFlags::empty(), 1);
        }
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };

    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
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
    identity.timezone_offset_minutes = tz_offset_minutes;
    let visible = wow_world::session::mailbox::SharedClientVisibleGuidsLikeCpp::default();
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id,
                instance_id,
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
            client_visible_guids_like_cpp: visible.clone(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
    TestPlayer {
        guid,
        send_rx,
        realm_rx,
        visible,
    }
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        if raw.len() >= 2 {
            out.push((u16::from_le_bytes([raw[0], raw[1]]), raw[2..].to_vec()));
        }
    }
    out
}

#[test]
fn boss_and_smart_ai_casts_broadcast_spell_start_and_spell_go_respecting_range_and_phase() {
    let _guard = BOSS_DISPATCH_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let map_id = 602_u16;
    let instance_id = 117_001_u32;
    let boss_guid = ObjectGuid::create_creature_like_cpp(1, map_id, 28_923, 117_001);
    let p_near_guid = ObjectGuid::create_player(1, 117_101);
    let p_far_guid = ObjectGuid::create_player(1, 117_102);
    let p_phase_guid = ObjectGuid::create_player(1, 117_103);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let p_near = spawn_player(
        &manager,
        &registry,
        p_near_guid,
        "NearTank",
        map_id,
        instance_id,
        Position::new(10.0, 0.0, 0.0, 0.0),
        0,
        None,
    );
    let p_far = spawn_player(
        &manager,
        &registry,
        p_far_guid,
        "FarScout",
        map_id,
        instance_id,
        Position::new(250.0, 0.0, 0.0, 0.0),
        0,
        None,
    );
    let p_phase = spawn_player(
        &manager,
        &registry,
        p_phase_guid,
        "PhasedRogue",
        map_id,
        instance_id,
        Position::new(5.0, 0.0, 0.0, 0.0),
        0,
        Some(9_001),
    );
    let p_unseen = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 117_104),
        "PreVisibilityViewer",
        map_id,
        instance_id,
        Position::new(6.0, 0.0, 0.0, 0.0),
        0,
        None,
    );
    // C++ `HaveAtClient`: near, far, and phased players have visibility entries, while
    // `p_unseen` has not received `UpdateObject` CREATE for `boss_guid` yet.
    p_near.visible.insert(boss_guid);
    p_far.visible.insert(boss_guid);
    p_phase.visible.insert(boss_guid);

    {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut boss = Creature::new(false);
        boss.unit_mut().world_mut().object_mut().create(boss_guid);
        boss.unit_mut().world_mut().object_mut().set_entry(28_923);
        boss.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        boss.unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        boss.unit_mut().set_level(83);
        boss.unit_mut().set_max_health(50_000);
        boss.unit_mut().set_health(50_000);
        boss.unit_mut().set_attacking(Some(p_near_guid));
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(boss).unwrap())
            .unwrap();
    }

    let mut spells = SpellStore::new();
    for (spell_id, cast_time_ms, dmg) in [(52_921_i32, 1_500_u32, 120_i32), (77_117, 0, 80)] {
        spells.insert(
            spell_id,
            SpellInfo {
                spell_id,
                cast_time_ms,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
                effect_base_points: dmg,
                effect_bonus_coefficient: 0.0,
                aura_type: None,
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                    effect_base_points: dmg,
                    ..Default::default()
                }],
            },
        );
    }
    let catalogs =
        CreatureTextCatalogsLikeCpp::default().with_spell_store_like_cpp(Arc::new(spells));

    // Enqueue one Boss CastSpell + one SmartAI pending cast in the same post-lifecycle pass.
    push_pending_boss_encounter_actions_like_cpp(
        map_id,
        instance_id,
        boss_guid,
        vec![BossEncounterActionLikeCpp::CastSpell {
            spell_id: 52_921,
            target: BossSpellTargetLikeCpp::CurrentVictim,
            triggered: false,
        }],
    );
    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart.pending_casts.push(SmartScriptPendingCastLikeCpp {
        map_id,
        instance_id,
        caster_guid: boss_guid,
        spell_id: 77_117,
        cast_flags: 0,
        self_cast: false,
        invoker_cast: true,
        invoker_guid: Some(p_near_guid),
    });

    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
    let mut dirty = Vec::new();
    let deliveries = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&smart),
        &mut dirty,
    );
    deliver_creature_text_packets_like_cpp(&deliveries, &registry);

    // Near same-phase tank took 120 + 80 = 200 damage and received SpellStart + SpellGo x 2 on instance socket.
    let tank_hp = manager
        .lock()
        .unwrap()
        .find_map(u32::from(map_id), instance_id)
        .unwrap()
        .map()
        .get_typed_player(p_near_guid)
        .unwrap()
        .unit()
        .data()
        .health;
    assert_eq!(tank_hp, 800);

    let near_inst = drain_opcodes(&p_near.send_rx);
    let near_ops: Vec<u16> = near_inst.iter().map(|(op, _)| *op).collect();
    assert_eq!(
        near_ops,
        vec![
            ServerOpcodes::SpellStart as u16,
            ServerOpcodes::SpellGo as u16,
            ServerOpcodes::SpellNonMeleeDamageLog as u16,
            ServerOpcodes::HealthUpdate as u16,
            ServerOpcodes::SpellStart as u16,
            ServerOpcodes::SpellGo as u16,
            ServerOpcodes::SpellNonMeleeDamageLog as u16,
            ServerOpcodes::HealthUpdate as u16,
        ],
        "expected SpellStart + SpellGo + SpellNonMeleeDamageLog + HealthUpdate for both boss and SmartAI damage casts"
    );
    assert!(drain_opcodes(&p_near.realm_rx).is_empty());

    // Out-of-range, different-phase, and pre-visibility (`!HaveAtClient`) players receive zero spell packets.
    assert!(drain_opcodes(&p_far.send_rx).is_empty());
    assert!(drain_opcodes(&p_phase.send_rx).is_empty());
    assert!(drain_opcodes(&p_unseen.send_rx).is_empty());
}

#[test]
fn guild_criteria_evaluates_once_per_guild_streams_tracked_updates_and_earns_realm_first_guild_achievement()
 {
    let _guard = BOSS_DISPATCH_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let map_id = 533_u16;
    let instance_id = 117_002_u32;
    let enc_id = 1_118_u32;
    let event_id = 10_286_u32;
    instance_script_clear_like_cpp(map_id, instance_id);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let ga_tracker = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 117_201),
        "GaTracker",
        map_id,
        instance_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        60,
        None,
    );
    let ga_nontracker = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 117_202),
        "GaNonTracker",
        map_id,
        instance_id,
        Position::new(5.0, 0.0, 0.0, 0.0),
        -120,
        None,
    );
    let ga_outside = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 117_203),
        "GaOutside",
        0,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
        -60,
        None,
    );
    let gb_tracker = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 117_204),
        "GbTracker",
        0,
        0,
        Position::new(0.0, 0.0, 0.0, 0.0),
        0,
        None,
    );

    let guild_registry = Arc::new(GuildRegistry::new());
    let mk_seed = |guid: ObjectGuid, name: &str| GuildMemberSeed {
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
    let guild_a = guild_registry
        .create_guild(
            "Order of Dawn",
            mk_seed(ga_tracker.guid, "GaTracker"),
            1_700_000_000,
        )
        .unwrap();
    guild_registry
        .invite_member(
            ga_tracker.guid,
            ga_nontracker.guid,
            "GaNonTracker",
            true,
            1_700_000_001,
        )
        .unwrap();
    guild_registry
        .accept_invite(mk_seed(ga_nontracker.guid, "GaNonTracker"))
        .unwrap();
    guild_registry
        .invite_member(
            ga_tracker.guid,
            ga_outside.guid,
            "GaOutside",
            true,
            1_700_000_002,
        )
        .unwrap();
    guild_registry
        .accept_invite(mk_seed(ga_outside.guid, "GaOutside"))
        .unwrap();

    let guild_b = guild_registry
        .create_guild(
            "Rival Guild",
            mk_seed(gb_tracker.guid, "GbTracker"),
            1_700_000_003,
        )
        .unwrap();

    let mut cat = CriteriaTreeCatalogLikeCpp::new();
    // Guild-only encounter criterion 95_001 (amount 2) -> Guild Realm-First achievement 95_100
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 95_001,
        criteria_type: CriteriaTypeLikeCpp::DefeatDungeonEncounter,
        asset: enc_id,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_achievement_flags_like_cpp(
        95_100,
        ACHIEVEMENT_FLAG_GUILD_LIKE_CPP
            | ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP
            | ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS_LIKE_CPP,
    );
    cat.insert_achievement_points_like_cpp(95_100, 20);
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 96_100,
        parent_id: 0,
        criteria_id: Some(95_001),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 2,
        flags: 0,
        achievement_id: Some(95_100),
    });

    // Guild-only PlayerTriggerGameEvent criterion 95_002 (amount 1) -> Guild achievement 95_101
    cat.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 95_002,
        criteria_type: CriteriaTypeLikeCpp::PlayerTriggerGameEvent,
        asset: event_id,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    cat.insert_achievement_flags_like_cpp(95_101, ACHIEVEMENT_FLAG_GUILD_LIKE_CPP);
    cat.insert_achievement_points_like_cpp(95_101, 10);
    cat.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 96_101,
        parent_id: 0,
        criteria_id: Some(95_002),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(95_101),
    });
    cat.recompute_criteria_flags_cu_like_cpp();

    // Register tracking: ga_tracker, ga_outside (Guild A), and gb_tracker (Guild B) track 95_100.
    // ga_nontracker tracks nothing.
    let guild_ach = global_guild_achievement_registry_like_cpp();
    guild_ach.remove_guild_like_cpp(guild_a.id);
    guild_ach.remove_guild_like_cpp(guild_b.id);
    let _ = guild_ach.set_member_tracked_achievements_like_cpp(
        guild_a.id,
        ga_tracker.guid,
        &[95_100],
        Some(&cat),
        60,
    );
    let _ = guild_ach.set_member_tracked_achievements_like_cpp(
        guild_a.id,
        ga_outside.guid,
        &[95_100],
        Some(&cat),
        -60,
    );
    let _ = guild_ach.set_member_tracked_achievements_like_cpp(
        guild_b.id,
        gb_tracker.guid,
        &[95_100],
        Some(&cat),
        0,
    );

    let mut inst_state =
        InstanceScriptStateLikeCpp::new_like_cpp(map_id, instance_id, [b'N', b'X'], 2);
    inst_state.bind_dungeon_encounter_like_cpp(0, enc_id);
    inst_state.bind_dungeon_encounter_like_cpp(1, enc_id);
    instance_script_register_like_cpp(inst_state);

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(cat)));
    let hook =
        boss_encounter_post_lifecycle_hook_like_cpp(BossEncounterPostLifecycleConfigLikeCpp {
            guild_registry: Some(Arc::clone(&guild_registry)),
            ..Default::default()
        });
    let mut dirty = Vec::new();

    // 1. First encounter kill (boss slot 0 -> DONE = 3): Guild A progress increments ONCE (1/2).
    let mut smart1 = SmartScriptTickSummaryLikeCpp::default();
    smart1
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id,
            field: 0,
            data: 3,
            is_boss_state: true,
            guid: None,
        });
    let d1 = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&smart1),
        &mut dirty,
    );
    deliver_creature_text_packets_like_cpp(&d1, &registry);

    // Neither player received player SMSG_CRITERIA_UPDATE for guild-only criterion 95_001.
    let ga_tr_inst_1 = drain_opcodes(&ga_tracker.send_rx);
    assert!(
        !ga_tr_inst_1
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CriteriaUpdate as u16)
    );
    let _ = drain_opcodes(&ga_nontracker.send_rx);

    // GuildCriteriaUpdate (0x29C4, realm) went ONLY to ga_tracker and ga_outside with quantity == 1.
    let ga_tr_realm_1 = drain_opcodes(&ga_tracker.realm_rx);
    let ga_out_realm_1 = drain_opcodes(&ga_outside.realm_rx);
    assert_eq!(ga_tr_realm_1.len(), 1);
    assert_eq!(
        ga_tr_realm_1[0].0,
        ServerOpcodes::GuildCriteriaUpdate as u16
    );
    assert_eq!(ga_out_realm_1.len(), 1);
    assert_eq!(
        ga_out_realm_1[0].0,
        ServerOpcodes::GuildCriteriaUpdate as u16
    );
    assert!(drain_opcodes(&ga_nontracker.realm_rx).is_empty());
    assert!(drain_opcodes(&gb_tracker.realm_rx).is_empty());

    let decode_gcu = |payload: &[u8]| -> (i32, i64, u64) {
        let mut pkt = WorldPacket::from_bytes(payload);
        assert_eq!(pkt.read_uint32().unwrap(), 1);
        let cid = pkt.read_int32().unwrap();
        let _dc = pkt.read_int64().unwrap();
        let _ds = pkt.read_int64().unwrap();
        let updated = pkt.read_int64().unwrap();
        let qty = pkt.read_uint64().unwrap();
        (cid, updated, qty)
    };
    let (cid_tr, upd_tr, qty_tr) = decode_gcu(&ga_tr_realm_1[0].1);
    let (cid_out, upd_out, qty_out) = decode_gcu(&ga_out_realm_1[0].1);
    assert_eq!((cid_tr, qty_tr), (95_001, 1));
    assert_eq!((cid_out, qty_out), (95_001, 1));
    assert_ne!(
        upd_tr, upd_out,
        "per-receiver timezone offset must customize GuildCriteriaUpdate DateUpdated"
    );

    // 2. Second encounter kill (boss slot 1 -> DONE = 3): Guild A reaches 2/2 -> earns Realm-First 95_100!
    let mut smart2 = SmartScriptTickSummaryLikeCpp::default();
    smart2
        .instance_data_events
        .push(SmartScriptInstanceDataEventLikeCpp {
            map_id,
            instance_id,
            field: 1,
            data: 3,
            is_boss_state: true,
            guid: None,
        });
    let d2 = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&smart2),
        &mut dirty,
    );
    deliver_creature_text_packets_like_cpp(&d2, &registry);
    let _ = drain_opcodes(&ga_tracker.send_rx);
    let _ = drain_opcodes(&ga_nontracker.send_rx);

    let ga_tr_realm_2 = drain_opcodes(&ga_tracker.realm_rx);
    let ga_nt_realm_2 = drain_opcodes(&ga_nontracker.realm_rx);
    let ga_out_realm_2 = drain_opcodes(&ga_outside.realm_rx);
    let gb_tr_realm_2 = drain_opcodes(&gb_tracker.realm_rx);

    // Tracking Guild A members get GuildCriteriaUpdate(2), BroadcastAchievement(guild=true), GuildAchievementEarned.
    assert_eq!(
        ga_tr_realm_2.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::GuildCriteriaUpdate as u16,
            ServerOpcodes::BroadcastAchievement as u16,
            ServerOpcodes::GuildAchievementEarned as u16,
        ]
    );
    assert_eq!(
        ga_out_realm_2.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::GuildCriteriaUpdate as u16,
            ServerOpcodes::BroadcastAchievement as u16,
            ServerOpcodes::GuildAchievementEarned as u16,
        ]
    );
    // Non-tracking Guild A member gets BroadcastAchievement + GuildAchievementEarned (no GuildCriteriaUpdate).
    assert_eq!(
        ga_nt_realm_2.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::BroadcastAchievement as u16,
            ServerOpcodes::GuildAchievementEarned as u16,
        ]
    );
    // Rival Guild B member gets ONLY the global realm-first BroadcastAchievement (no GuildCriteriaUpdate, no GuildAchievementEarned).
    assert_eq!(
        gb_tr_realm_2.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![ServerOpcodes::BroadcastAchievement as u16]
    );

    // Verify BroadcastAchievement wire payload carries guild_achievement = true & Guild A GUID.
    let expected_guild_a_guid = ObjectGuid::create_guild(
        HighGuid::Guild,
        ga_tracker.guid.realm_id(),
        guild_a.id as i64,
    );
    let mut b_pkt = WorldPacket::from_bytes(&gb_tr_realm_2[0].1);
    let name_len = b_pkt.read_bits(7).unwrap() as usize;
    let is_guild_ach = b_pkt.read_bit().unwrap();
    b_pkt.reset_bits();
    let b_guid = b_pkt.read_packed_guid().unwrap();
    let b_ach_id = b_pkt.read_uint32().unwrap();
    let b_name = b_pkt.read_string(name_len).unwrap();
    assert!(is_guild_ach);
    assert_eq!(b_guid, expected_guild_a_guid);
    assert_eq!(b_ach_id, 95_100);
    assert_eq!(b_name, "Order of Dawn");

    // Verify SHOW_GUILD_MEMBERS captured both participating Guild A members.
    let members = guild_ach
        .with_guild_state_like_cpp(guild_a.id, |s| {
            s.build_guild_achievement_members_packet_like_cpp(95_100)
                .unwrap()
                .members
        })
        .unwrap();
    assert_eq!(members, vec![ga_tracker.guid, ga_nontracker.guid]);

    // 3. SmartAI PlayerTriggerGameEvent (10_286) earns non-realm-first Guild A achievement 95_101.
    let mut smart3 = SmartScriptTickSummaryLikeCpp::default();
    smart3
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id,
            instance_id,
            event_id,
            source_guid: None,
            target_guid: None,
        });
    let d3 = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&smart3),
        &mut dirty,
    );
    deliver_creature_text_packets_like_cpp(&d3, &registry);
    assert_eq!(
        drain_opcodes(&ga_tracker.realm_rx)
            .iter()
            .map(|(op, _)| *op)
            .collect::<Vec<_>>(),
        vec![ServerOpcodes::GuildAchievementEarned as u16]
    );
    assert_eq!(
        drain_opcodes(&ga_nontracker.realm_rx)
            .iter()
            .map(|(op, _)| *op)
            .collect::<Vec<_>>(),
        vec![ServerOpcodes::GuildAchievementEarned as u16]
    );
    assert_eq!(
        drain_opcodes(&ga_outside.realm_rx)
            .iter()
            .map(|(op, _)| *op)
            .collect::<Vec<_>>(),
        vec![ServerOpcodes::GuildAchievementEarned as u16]
    );
    assert!(drain_opcodes(&gb_tracker.realm_rx).is_empty());

    // Cleanup global test state.
    guild_ach.clear_member_tracking_like_cpp(ga_tracker.guid);
    guild_ach.clear_member_tracking_like_cpp(ga_outside.guid);
    guild_ach.clear_member_tracking_like_cpp(gb_tracker.guid);
    guild_ach.remove_guild_like_cpp(guild_a.id);
    guild_ach.remove_guild_like_cpp(guild_b.id);
    instance_script_clear_like_cpp(map_id, instance_id);
}
