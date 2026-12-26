// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.122 integration tests:
//! 1. Boss / SmartAI `CastSpell` `SPELL_EFFECT_APPLY_AURA` (`6`), `SMSG_AURA_UPDATE`,
//!    `SpellCastLogData` full-log routing (`advanced_combat_logging`), `SpellNonMeleeDamageLog`,
//!    and `SpellHealLog` (basic vs full log bytes).
//! 2. `TriggerGameEvent` executing `ScriptMgr::OnEventTrigger` hook, `sEventScripts` immediate
//!    (`delay == 0`) & delayed (`delay > 0`) steps, and Scenario-gated
//!    `CriteriaType::AnyoneTriggerGameEventScenario` (`92`).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

static BOSS_AURA_TEST_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

use wow_constants::ServerOpcodes;
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::map::{MAP_INSTANCE, MAP_SCENARIO};
use wow_data::spell::aura_types::SPELL_AURA_MOD_DECREASE_SPEED;
use wow_data::spell::spell_effect_types::{
    SPELL_EFFECT_APPLY_AURA, SPELL_EFFECT_HEAL, SPELL_EFFECT_SCHOOL_DAMAGE,
};
use wow_data::{
    EventScriptStepLikeCpp, EventScriptStoreLikeCpp, MapEntry, MapStore, ScriptCommandLikeCpp,
    SpellDurationEntry, SpellDurationStore, SpellEffectInfo, SpellInfo, SpellStore,
};
use wow_entities::{Creature, GameObject, GoState, MapObjectRecord, Player};
use wow_map::MapManager;
use wow_world::clear_scheduled_event_scripts_for_tests_like_cpp;
use wow_world::session::{
    CreatureTextCatalogsLikeCpp, SmartScriptTickSummaryLikeCpp,
    boss_encounter_post_lifecycle_hook_like_cpp,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_core::session::{
    CriteriaEntryLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
    CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp,
};
use wow_world_creature::{
    SmartScriptPendingCastLikeCpp, SmartScriptTriggeredGameEventLikeCpp,
    deliver_creature_text_packets_like_cpp,
};
use wow_world_instances::instance_script_clear_like_cpp;

struct TestPlayer {
    guid: ObjectGuid,
    send_rx: flume::Receiver<Vec<u8>>,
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
    advanced_combat_logging: bool,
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
        player.unit_mut().set_health(800);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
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
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(
                advanced_combat_logging,
            )),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
    TestPlayer {
        guid,
        send_rx,
        visible,
    }
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(frame) = rx.try_recv() {
        assert!(frame.len() >= 2);
        let op = u16::from_le_bytes([frame[0], frame[1]]);
        out.push((op, frame[2..].to_vec()));
    }
    out
}

#[test]
fn boss_cast_applies_aura_and_routes_basic_vs_full_combat_logs() {
    let _guard = BOSS_AURA_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let map_id = 533_u16;
    let instance_id = 122_001_u32;
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let p_basic = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 122_010),
        "BasicTank",
        map_id,
        instance_id,
        Position::new(5.0, 0.0, 0.0, 0.0),
        false,
    );
    let p_adv = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 122_011),
        "AdvLogger",
        map_id,
        instance_id,
        Position::new(8.0, 0.0, 0.0, 0.0),
        true,
    );
    let boss_guid =
        ObjectGuid::create_world_object(HighGuid::Creature, 0, 0, map_id, 0, 15_956, 122_001);
    p_basic.visible.insert(boss_guid);
    p_adv.visible.insert(boss_guid);
    p_adv.visible.insert(p_basic.guid);
    {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut boss = Creature::new(false);
        boss.unit_mut().world_mut().object_mut().create(boss_guid);
        boss.unit_mut().world_mut().object_mut().set_entry(15_956);
        boss.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        boss.unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        boss.unit_mut().set_level(83);
        boss.unit_mut().set_max_health(100_000);
        boss.unit_mut().set_health(90_000);
        boss.unit_mut().set_attacking(Some(p_basic.guid));
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(boss).unwrap())
            .unwrap();
    }

    let mut spells = SpellStore::new();
    // Spell 1: damage + APPLY_AURA slow debuff with 12_000ms duration.
    spells.insert(
        55_100,
        SpellInfo {
            spell_id: 55_100,
            cast_time_ms: 1_000,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_SCHOOL_DAMAGE,
            effect_base_points: 150,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(SPELL_AURA_MOD_DECREASE_SPEED),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![
                SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_SCHOOL_DAMAGE,
                    effect_base_points: 150,
                    ..Default::default()
                },
                SpellEffectInfo {
                    effect_index: 1,
                    effect: SPELL_EFFECT_APPLY_AURA,
                    effect_aura: SPELL_AURA_MOD_DECREASE_SPEED,
                    effect_base_points: -50,
                    ..Default::default()
                },
            ],
        },
    );
    spells.insert_spell_duration_index_like_cpp(55_100, 0, 12);
    // Spell 2: self heal (overheal > 0 check).
    spells.insert(
        55_101,
        SpellInfo {
            spell_id: 55_101,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_HEAL,
            effect_base_points: 15_000,
            effect_bonus_coefficient: 0.0,
            aura_type: None,
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: SPELL_EFFECT_HEAL,
                effect_base_points: 15_000,
                ..Default::default()
            }],
        },
    );
    let durations = SpellDurationStore::from_entries([SpellDurationEntry {
        id: 12,
        duration: 12_000,
        duration_per_level: 0,
        max_duration: 12_000,
    }]);
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_spell_store_like_cpp(Arc::new(spells))
        .with_spell_duration_store_like_cpp(Arc::new(durations));

    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart.pending_casts.push(SmartScriptPendingCastLikeCpp {
        map_id,
        instance_id,
        caster_guid: boss_guid,
        spell_id: 55_100,
        cast_flags: 0,
        self_cast: false,
        invoker_cast: true,
        invoker_guid: Some(p_basic.guid),
    });
    smart.pending_casts.push(SmartScriptPendingCastLikeCpp {
        map_id,
        instance_id,
        caster_guid: boss_guid,
        spell_id: 55_101,
        cast_flags: 0,
        self_cast: true,
        invoker_cast: false,
        invoker_guid: None,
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

    // Canonical player received damage AND canonical runtime aura application with 12_000ms duration.
    {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(u32::from(map_id), instance_id).unwrap().map();
        let tank = map.get_typed_player(p_basic.guid).unwrap();
        assert_eq!(tank.unit().data().health, 650);
        let auras = &tank.unit().subsystems().auras;
        let app = auras
            .runtime_applications_like_cpp()
            .values()
            .find(|a| a.spell_id == 55_100)
            .expect("expected APPLY_AURA 55100 on player");
        assert_eq!(app.duration_total, 12_000);
        assert_eq!(app.effect_mask, 1 << 1);
        assert!(
            auras
                .applied_aura_types
                .get(&SPELL_AURA_MOD_DECREASE_SPEED)
                .is_some_and(|list| !list.is_empty())
        );
        let boss = map.get_typed_creature(boss_guid).unwrap();
        assert_eq!(boss.current_health(), 100_000);
    }

    let basic_pkts = drain_opcodes(&p_basic.send_rx);
    let adv_pkts = drain_opcodes(&p_adv.send_rx);
    let expected_basic_ops = vec![
        ServerOpcodes::SpellStart as u16,
        ServerOpcodes::SpellGo as u16,
        ServerOpcodes::SpellNonMeleeDamageLog as u16,
        ServerOpcodes::HealthUpdate as u16,
        ServerOpcodes::AuraUpdate as u16,
        ServerOpcodes::SpellStart as u16,
        ServerOpcodes::SpellGo as u16,
        ServerOpcodes::SpellHealLog as u16,
    ];
    let expected_adv_ops = vec![
        ServerOpcodes::SpellStart as u16,
        ServerOpcodes::SpellGo as u16,
        ServerOpcodes::SpellNonMeleeDamageLog as u16,
        ServerOpcodes::AuraUpdate as u16,
        ServerOpcodes::SpellStart as u16,
        ServerOpcodes::SpellGo as u16,
        ServerOpcodes::SpellHealLog as u16,
    ];
    assert_eq!(
        basic_pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        expected_basic_ops
    );
    assert_eq!(
        adv_pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        expected_adv_ops
    );

    // Viewer with advanced_combat_logging receives strictly longer full-log SpellGo, DamageLog, and HealLog.
    assert!(
        adv_pkts[1].1.len() > basic_pkts[1].1.len(),
        "SpellGo full log must include SpellCastLogData"
    );
    assert!(
        adv_pkts[2].1.len() > basic_pkts[2].1.len(),
        "SpellNonMeleeDamageLog full log must include SpellCastLogData"
    );
    assert!(
        adv_pkts[6].1.len() > basic_pkts[7].1.len(),
        "SpellHealLog full log must include target SpellCastLogData"
    );
}

#[test]
fn trigger_game_event_runs_event_scripts_on_event_trigger_and_scenario_only_criteria() {
    let _guard = BOSS_AURA_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    clear_scheduled_event_scripts_for_tests_like_cpp();
    let scenario_map_id = 1_000_u16;
    let dungeon_map_id = 576_u16;
    let instance_id = 122_002_u32;
    let event_id = 12_201_u32;
    instance_script_clear_like_cpp(scenario_map_id, instance_id);
    instance_script_clear_like_cpp(dungeon_map_id, instance_id);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    let p_scen = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 122_020),
        "ScenarioHero",
        scenario_map_id,
        instance_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        false,
    );
    let p_dung = spawn_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 122_021),
        "DungeonHero",
        dungeon_map_id,
        instance_id,
        Position::new(0.0, 0.0, 0.0, 0.0),
        false,
    );

    // Spawn a door GameObject on the scenario map with spawn_id 44_001.
    let door_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        0,
        scenario_map_id,
        0,
        190_001,
        44_001,
    );
    {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(u32::from(scenario_map_id), instance_id);
        let mut go = GameObject::new();
        go.world_mut().object_mut().create(door_guid);
        go.world_mut().object_mut().set_entry(190_001);
        go.set_spawn_id(44_001);
        go.set_go_state(GoState::Ready);
        go.world_mut()
            .set_map(u32::from(scenario_map_id), instance_id)
            .unwrap();
        go.world_mut().relocate(Position::new(5.0, 0.0, 0.0, 0.0));
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
    }

    let map_store = Arc::new(MapStore::from_entries([
        MapEntry {
            id: u32::from(scenario_map_id),
            instance_type: MAP_SCENARIO,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: u32::from(dungeon_map_id),
            instance_type: MAP_INSTANCE,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ]));
    let mut criteria_catalog = CriteriaTreeCatalogLikeCpp::new();
    criteria_catalog.insert_criteria_like_cpp(CriteriaEntryLikeCpp {
        id: 92_001,
        criteria_type: CriteriaTypeLikeCpp::AnyoneTriggerGameEventScenario,
        asset: event_id,
        start_event: 0,
        start_asset: 0,
        start_timer_secs: 0,
        fail_event: 0,
        fail_asset: 0,
        reset_on_start: false,
    });
    criteria_catalog.insert_tree_node_like_cpp(CriteriaTreeNodeLikeCpp {
        id: 92_100,
        parent_id: 0,
        criteria_id: Some(92_001),
        operator: CriteriaTreeOperatorLikeCpp::Complete,
        amount: 1,
        flags: 0,
        achievement_id: Some(92_500),
    });

    let event_scripts = Arc::new(EventScriptStoreLikeCpp::from_rows_like_cpp(
        [
            EventScriptStepLikeCpp {
                event_id,
                delay_secs: 0,
                command: ScriptCommandLikeCpp::OpenDoor,
                datalong: 44_001,
                datalong2: 0,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
            EventScriptStepLikeCpp {
                event_id,
                delay_secs: 2,
                command: ScriptCommandLikeCpp::PlaySound,
                datalong: 12_345,
                datalong2: 0,
                dataint: 0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                o: 0.0,
            },
        ],
        [(event_id, "event_p2_122_script".to_string())],
    ));
    let hook_hits = Arc::new(AtomicUsize::new(0));
    let hook_hits_clone = Arc::clone(&hook_hits);
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_criteria_tree_catalog_like_cpp(Some(Arc::new(criteria_catalog)))
        .with_map_store_like_cpp(map_store)
        .with_event_scripts_like_cpp(event_scripts)
        .with_event_trigger_hook_like_cpp(Arc::new(
            move |script_name, ev_id, _target, _source, _map_id, _inst_id| {
                if script_name == "event_p2_122_script" && ev_id == event_id {
                    hook_hits_clone.fetch_add(1, Ordering::SeqCst);
                    1
                } else {
                    0
                }
            },
        ));

    let mut smart = SmartScriptTickSummaryLikeCpp::default();
    smart
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id: scenario_map_id,
            instance_id,
            event_id,
            source_guid: Some(p_scen.guid),
            target_guid: None,
        });
    smart
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id: dungeon_map_id,
            instance_id,
            event_id,
            source_guid: Some(p_dung.guid),
            target_guid: None,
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

    // 1. OnEventTrigger fired for both triggers.
    assert_eq!(hook_hits.load(Ordering::SeqCst), 2);
    // 2. Immediate sEventScripts step (delay == 0) opened door 44_001 on scenario map.
    {
        let mgr = manager.lock().unwrap();
        let scen_map = mgr
            .find_map(u32::from(scenario_map_id), instance_id)
            .unwrap()
            .map();
        let door = scen_map
            .get_gameobject_by_spawn_id_like_cpp(44_001)
            .expect("door exists");
        assert_eq!(door.data().state, GoState::Active as i8);
        // 3. AnyoneTriggerGameEventScenario (92) awarded ONLY on Scenario map, NOT dungeon map!
        let scen_player = scen_map.get_typed_player(p_scen.guid).unwrap();
        assert!(
            scen_player
                .gameplay_state()
                .achievements
                .iter()
                .any(|a| a.achievement_id == 92_500),
            "Scenario player must earn AnyoneTriggerGameEventScenario achievement"
        );
        let dung_map = mgr
            .find_map(u32::from(dungeon_map_id), instance_id)
            .unwrap()
            .map();
        let dung_player = dung_map.get_typed_player(p_dung.guid).unwrap();
        assert!(
            !dung_player
                .gameplay_state()
                .achievements
                .iter()
                .any(|a| a.achievement_id == 92_500),
            "Normal dungeon player must NOT earn AnyoneTriggerGameEventScenario achievement"
        );
    }

    // Delayed PlaySound (delay == 2s) has not fired yet before ticking 2000ms.
    let initial_ops: Vec<u16> = drain_opcodes(&p_scen.send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert!(!initial_ops.contains(&(ServerOpcodes::PlaySound as u16)));

    // Tick 1_000ms -> still pending.
    let d1 = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        1_000,
        None,
        &mut dirty,
    );
    deliver_creature_text_packets_like_cpp(&d1, &registry);
    assert!(drain_opcodes(&p_scen.send_rx).is_empty());

    // Tick another 1_000ms -> delayed PlaySound fires!
    let d2 = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        1_000,
        None,
        &mut dirty,
    );
    deliver_creature_text_packets_like_cpp(&d2, &registry);
    let delayed_ops: Vec<u16> = drain_opcodes(&p_scen.send_rx)
        .into_iter()
        .map(|(op, _)| op)
        .collect();
    assert_eq!(delayed_ops, vec![ServerOpcodes::PlaySound as u16]);

    clear_scheduled_event_scripts_for_tests_like_cpp();
    instance_script_clear_like_cpp(scenario_map_id, instance_id);
    instance_script_clear_like_cpp(dungeon_map_id, instance_id);
}
