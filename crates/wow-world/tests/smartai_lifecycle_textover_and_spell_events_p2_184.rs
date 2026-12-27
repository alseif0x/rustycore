// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.184 end-to-end integration tests:
//! 1. `SMART_EVENT_TEXT_OVER` (`52`) armed by `SMART_ACTION_TALK` (strict `< diff`, chained re-arm,
//!    `SimpleTalk` does NOT arm).
//! 2. `SMART_EVENT_REACHED_HOME` (`21`) fired from live `Creature::take_ai_just_reached_home()`
//!    with `OnReset` + repeatable dispatch.
//! 3. `SMART_EVENT_JUST_SUMMONED` (`54`) fired on newly summoned creatures from both
//!    `SMART_ACTION_SUMMON_CREATURE` (`12`) and `SMART_ACTION_SUMMON_CREATURE_GROUP` (`107`).
//! 4. `SMART_EVENT_DAMAGED_TARGET` (`33`) fired on live creature melee damage and SmartAI cast damage.
//! 5. `SMART_EVENT_ON_SPELL_START` (`85`), `SMART_EVENT_ON_SPELL_CAST` (`83`), and
//!    `SMART_EVENT_ON_SPELL_FAILED` (`84`) fired on creature spell lifecycle outcomes.
//! 6. `SMART_EVENT_CORPSE_REMOVED` (`36`) & `SMART_EVENT_ON_DESPAWN` (`86`) fired on corpse decay
//!    (without `AI_INIT`) and timer-expired temporary summon despawn (without double-firing).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::ChatMsg;
use wow_constants::object::TempSummonType;
use wow_core::{ObjectGuid, Position};
use wow_data::{
    CreatureSummonGroupRowLikeCpp, CreatureSummonGroupStoreLikeCpp, CreatureTextEntryLikeCpp,
    CreatureTextRangeLikeCpp, CreatureTextStoreLikeCpp, SoundKitPlayTypeLikeCpp,
};
use wow_entities::{Creature, MapObjectRecord};
use wow_map::MapManager;
use wow_world::session::CreatureTextCatalogsLikeCpp;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    CreatureAttackStartLikeCppCommand, DurableCreatureRuntimeCommandsLikeCpp,
    SharedClientVisibleGuidsLikeCpp, SharedClientVisibleTransportsLikeCpp,
};
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, deliver_admitted_creature_lifecycle_talks_like_cpp,
    run_admitted_creature_smart_scripts_like_cpp,
};
use wow_world_entities::creature_aggro_contracts::{
    CreatureSmartCorpseRemovedEventLikeCpp, CreatureSmartDamagedTargetEventLikeCpp,
    CreatureSmartSpellLifecycleEventLikeCpp, CreatureSmartSpellLifecycleKindLikeCpp,
};

fn row(
    entry: u32,
    event_id: u32,
    event_type: SmartEventType,
    event_params: [u32; 5],
    action_type: SmartActionType,
    action_params: [u32; 7],
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid: i64::from(entry),
        source_type: SmartScriptType::Creature,
        event_id,
        link: 0,
        difficulties: Vec::new(),
        event_type: event_type as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params,
        event_param_string: String::new(),
        action_type: action_type as u8,
        action_params,
        target_type: SmartTargetType::Self_ as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }
}

fn spawn_creature(
    mgr: &mut MapManager,
    map_id: u16,
    instance_id: u32,
    entry: u32,
    spawn_id: u64,
    pos: Position,
) -> ObjectGuid {
    if mgr.find_map(u32::from(map_id), instance_id).is_none() {
        let _ = mgr.create_world_map(u32::from(map_id), instance_id);
    }
    let guid = ObjectGuid::create_creature_like_cpp(0, map_id, entry, spawn_id as i64);
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut()
        .world_mut()
        .set_map(u32::from(map_id), instance_id)
        .unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.set_ai_home_position(pos);
    c.set_spawn_id(spawn_id);
    c.unit_mut().set_max_health(1_000);
    c.unit_mut().set_health(1_000);
    mgr.find_map_mut(u32::from(map_id), instance_id)
        .unwrap()
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
    guid
}

fn register_observer(
    registry: &PlayerRegistry,
    map_id: u16,
    pos: Position,
) -> (ObjectGuid, flume::Receiver<Vec<u8>>) {
    let player_guid = ObjectGuid::create_player(0, 77_184);
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        "Observer", 77_184, 0, 0, 1, 1, 0, 2, "enUS", None,
    );
    let _ = registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx,
            realm_send_tx: realm_tx,
            command_tx: cmd_tx,
            session_phase_tx: phase_tx,
            durable_creature_runtime_commands_like_cpp: Arc::new(Mutex::new(
                DurableCreatureRuntimeCommandsLikeCpp::default(),
            )),
            client_visible_guids_like_cpp: SharedClientVisibleGuidsLikeCpp::default(),
            client_visible_transports_like_cpp: SharedClientVisibleTransportsLikeCpp::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Default::default(),
    );
    (player_guid, send_rx)
}

fn admitted_outcome(
    diff_ms: u32,
    creatures: Vec<(u16, u32, ObjectGuid)>,
) -> AdmittedCreatureCombatPhasesOutcomeLikeCpp {
    AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: 0,
        admitted_diff_ms: diff_ms,
        admitted_creatures: creatures,
        player_melee: Default::default(),
        lifecycle: Default::default(),
        movement: Default::default(),
        aggro: Default::default(),
        aggro_committed_starts: Vec::new(),
        aggro_committed_stops: Vec::new(),
        spell_phase_executed: false,
        spell: Default::default(),
        melee: Default::default(),
    }
}

fn creature_text(creature_id: u32, group_id: u8, text: &str) -> CreatureTextEntryLikeCpp {
    CreatureTextEntryLikeCpp {
        creature_id,
        group_id,
        id: 0,
        text: text.into(),
        chat_type: ChatMsg::MonsterSay,
        language: 0,
        probability: 100.0,
        emote: 0,
        duration: 0,
        sound: 0,
        sound_play_type: SoundKitPlayTypeLikeCpp::Normal,
        broadcast_text_id: 0,
        text_range: CreatureTextRangeLikeCpp::Normal,
    }
}

#[test]
fn p2_184_live_textover_and_reached_home_fire_end_to_end() {
    let entry = 94_101;
    let pos = Position::new(10.0, 20.0, 0.0, 0.0);
    let mut mgr = MapManager::new(300_000, 10);
    let guid = spawn_creature(&mut mgr, 0, 0, entry, 94_101, pos);
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(mgr));
    let registry = PlayerRegistry::new();
    let (player_guid, rx) = register_observer(&registry, 0, pos);

    let texts = Arc::new(CreatureTextStoreLikeCpp::from_rows_like_cpp(
        [
            creature_text(entry, 1, "Line one"),
            creature_text(entry, 2, "Line two after TextOver"),
            creature_text(entry, 3, "Simple talk no rearm"),
        ],
        std::iter::empty(),
        None,
        None,
    ));
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        // Aggro -> Talk(group=1, duration=1000ms)
        row(
            entry,
            0,
            SmartEventType::Aggro,
            [0; 5],
            SmartActionType::Talk,
            [1, 1_000, 0, 0, 0, 0, 0],
        ),
        // TextOver(group=1, entry=94_101) -> Talk(group=2, duration=500ms)
        row(
            entry,
            1,
            SmartEventType::TextOver,
            [1, entry, 0, 0, 0],
            SmartActionType::Talk,
            [2, 500, 0, 0, 0, 0, 0],
        ),
        // TextOver(group=2, entry=0) -> SimpleTalk(group=3, duration=400ms) + SetFaction(35)
        row(
            entry,
            2,
            SmartEventType::TextOver,
            [2, 0, 0, 0, 0],
            SmartActionType::SimpleTalk,
            [3, 400, 0, 0, 0, 0, 0],
        ),
        // TextOver(group=3) -> SetFaction(99) (must NOT fire from SimpleTalk)
        row(
            entry,
            3,
            SmartEventType::TextOver,
            [3, 0, 0, 0, 0],
            SmartActionType::SetFaction,
            [99, 0, 0, 0, 0, 0, 0],
        ),
        // ReachedHome -> SetEmoteState(25)
        row(
            entry,
            4,
            SmartEventType::ReachedHome,
            [0; 5],
            SmartActionType::SetEmoteState,
            [25, 0, 0, 0, 0, 0, 0],
        ),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_texts_like_cpp(texts)
        .with_smart_scripts_like_cpp(scripts);

    // Tick 1: Aggro delivers Talk(1) and arms 1000ms text timer.
    let mut aggro_tick = admitted_outcome(0, vec![(0, 0, guid)]);
    aggro_tick
        .aggro_committed_starts
        .push(CreatureAttackStartLikeCppCommand {
            attacker_guid: guid,
            victim_guid: player_guid,
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: false,
        });
    let s1 = run_admitted_creature_smart_scripts_like_cpp(
        &aggro_tick,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(s1.packets_delivered, 1);
    assert!(rx.try_recv().is_ok());

    // Tick 2: exact 1000ms does NOT fire TextOver yet (strict `< diff`).
    let s2 = run_admitted_creature_smart_scripts_like_cpp(
        &admitted_outcome(1_000, vec![(0, 0, guid)]),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(s2.packets_delivered, 0);

    // Tick 3: 1ms later fires TextOver(1, 94_101) -> Talk(2) and re-arms 500ms timer.
    let s3 = run_admitted_creature_smart_scripts_like_cpp(
        &admitted_outcome(1, vec![(0, 0, guid)]),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(s3.packets_delivered, 1);
    assert!(rx.try_recv().is_ok());

    // Tick 4: 501ms fires TextOver(2) -> SimpleTalk(3).
    let s4 = run_admitted_creature_smart_scripts_like_cpp(
        &admitted_outcome(501, vec![(0, 0, guid)]),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(s4.packets_delivered, 1);
    assert!(rx.try_recv().is_ok());

    // Tick 5: 2000ms later, SimpleTalk did NOT arm TextOver(3), so faction stayed untouched.
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &admitted_outcome(2_000, vec![(0, 0, guid)]),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    let faction = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .faction();
    assert_ne!(faction, 99);

    // Tick 6: Creature completes home movement -> ReachedHome fires SetEmoteState(25) and repeats.
    manager
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(guid, |c| {
            c.record_ai_just_reached_home();
        });
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &admitted_outcome(50, vec![(0, 0, guid)]),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    let emote = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .unit()
        .emote_state_like_cpp();
    assert_eq!(emote, 25);

    // Clear emote and record a second home arrival -> ReachedHome repeats!
    manager
        .lock()
        .unwrap()
        .find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .with_creature_mut_like_cpp(guid, |c| {
            c.unit_mut().set_emote_state_like_cpp(0);
            c.record_ai_just_reached_home();
        });
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &admitted_outcome(50, vec![(0, 0, guid)]),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    let emote2 = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_creature(guid)
        .unwrap()
        .unit()
        .emote_state_like_cpp();
    assert_eq!(emote2, 25);
}

#[test]
fn p2_184_live_just_summoned_from_summon_creature_and_group() {
    let boss_entry = 94_200;
    let add_single = 94_201;
    let add_group = 94_202;
    let pos = Position::new(5.0, 5.0, 0.0, 0.0);
    let mut mgr = MapManager::new(300_000, 10);
    let boss_guid = spawn_creature(&mut mgr, 0, 0, boss_entry, 94_200, pos);
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(mgr));
    let registry = PlayerRegistry::new();

    let groups = Arc::new(CreatureSummonGroupStoreLikeCpp::from_rows_like_cpp(
        [CreatureSummonGroupRowLikeCpp {
            summoner_id: boss_entry,
            summoner_type: 0,
            group_id: 1,
            entry: add_group,
            position_x: 7.0,
            position_y: 5.0,
            position_z: 0.0,
            orientation: 0.0,
            summon_type: 8,
            summon_time_ms: 0,
        }],
        |_| true,
        |_| false,
        |_| false,
    ));
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        // Boss Aggro -> SummonCreature(add_single) & SummonCreatureGroup(group=1)
        row(
            boss_entry,
            0,
            SmartEventType::Aggro,
            [0; 5],
            SmartActionType::SummonCreature,
            [add_single, 8, 0, 0, 0, 0, 0],
        ),
        row(
            boss_entry,
            1,
            SmartEventType::Aggro,
            [0; 5],
            SmartActionType::SummonCreatureGroup,
            [1, 0, 0, 0, 0, 0, 0],
        ),
        // Both summoned adds react to JustSummoned (`54`) by setting faction 35 & emote 11
        row(
            add_single,
            0,
            SmartEventType::JustSummoned,
            [0; 5],
            SmartActionType::SetEmoteState,
            [11, 0, 0, 0, 0, 0, 0],
        ),
        row(
            add_group,
            0,
            SmartEventType::JustSummoned,
            [0; 5],
            SmartActionType::SetEmoteState,
            [22, 0, 0, 0, 0, 0, 0],
        ),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(scripts)
        .with_summon_groups_like_cpp(groups);

    let mut tick = admitted_outcome(50, vec![(0, 0, boss_guid)]);
    tick.aggro_committed_starts
        .push(CreatureAttackStartLikeCppCommand {
            attacker_guid: boss_guid,
            victim_guid: ObjectGuid::create_player(0, 88),
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: false,
        });
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &tick,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );

    let guard = manager.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    let nearby = map.nearby_cell_guids_like_cpp(pos.x, pos.y, 20.0);
    let mut single_emote = None;
    let mut group_emote = None;
    for cg in nearby.grid.creatures {
        let c = map.get_typed_creature(cg).unwrap();
        if c.entry() == add_single {
            single_emote = Some(c.unit().emote_state_like_cpp());
        } else if c.entry() == add_group {
            group_emote = Some(c.unit().emote_state_like_cpp());
        }
    }
    assert_eq!(single_emote, Some(11));
    assert_eq!(group_emote, Some(22));
}

#[test]
fn p2_184_live_damaged_target_and_spell_lifecycle_events() {
    let entry = 94_301;
    let spell_id = 94_311_u32;
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let mut mgr = MapManager::new(300_000, 10);
    let guid = spawn_creature(&mut mgr, 0, 0, entry, 94_301, pos);
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(mgr));
    let registry = PlayerRegistry::new();
    let player_guid = ObjectGuid::create_player(0, 99);

    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        // DamagedTarget strict [100, 300], cd 2000ms -> SetEmoteState(5)
        row(
            entry,
            0,
            SmartEventType::DamagedTarget,
            [100, 300, 2_000, 2_000, 0],
            SmartActionType::SetEmoteState,
            [5, 0, 0, 0, 0, 0, 0],
        ),
        // OnSpellStart(spell_id) -> SetEmoteState(10)
        row(
            entry,
            1,
            SmartEventType::OnSpellStart,
            [spell_id, 0, 0, 0, 0],
            SmartActionType::SetEmoteState,
            [10, 0, 0, 0, 0, 0, 0],
        ),
        // OnSpellCast(spell_id) -> SetEmoteState(20)
        row(
            entry,
            2,
            SmartEventType::OnSpellCast,
            [spell_id, 0, 0, 0, 0],
            SmartActionType::SetEmoteState,
            [20, 0, 0, 0, 0, 0, 0],
        ),
        // OnSpellFailed(spell_id) -> SetEmoteState(30)
        row(
            entry,
            3,
            SmartEventType::OnSpellFailed,
            [spell_id, 0, 0, 0, 0],
            SmartActionType::SetEmoteState,
            [30, 0, 0, 0, 0, 0, 0],
        ),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(scripts);

    // Out-of-bounds damage (50 < 100) must not trigger DamagedTarget.
    let mut t1 = admitted_outcome(50, vec![(0, 0, guid)]);
    t1.melee
        .damaged_targets
        .push(CreatureSmartDamagedTargetEventLikeCpp {
            map_id: 0,
            instance_id: 0,
            attacker_guid: guid,
            victim_guid: player_guid,
            damage: 50,
        });
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &t1,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(guid)
            .unwrap()
            .unit()
            .emote_state_like_cpp(),
        0
    );

    // In-bounds damage (200 in [100, 300]) triggers SetEmoteState(5).
    let mut t2 = admitted_outcome(50, vec![(0, 0, guid)]);
    t2.melee
        .damaged_targets
        .push(CreatureSmartDamagedTargetEventLikeCpp {
            map_id: 0,
            instance_id: 0,
            attacker_guid: guid,
            victim_guid: player_guid,
            damage: 200,
        });
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &t2,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_creature(guid)
            .unwrap()
            .unit()
            .emote_state_like_cpp(),
        5
    );

    // OnSpellStart / OnSpellCast / OnSpellFailed exact spell_id dispatch.
    for (kind, expected_emote) in [
        (CreatureSmartSpellLifecycleKindLikeCpp::Start, 10_u32),
        (CreatureSmartSpellLifecycleKindLikeCpp::Cast, 20_u32),
        (CreatureSmartSpellLifecycleKindLikeCpp::Failed, 30_u32),
    ] {
        let mut t = admitted_outcome(50, vec![(0, 0, guid)]);
        t.spell
            .spell_lifecycle_events
            .push(CreatureSmartSpellLifecycleEventLikeCpp {
                map_id: 0,
                instance_id: 0,
                caster_guid: guid,
                spell_id,
                kind,
            });
        let _ = run_admitted_creature_smart_scripts_like_cpp(
            &t,
            &catalogs,
            &manager,
            &registry,
            |_| None,
            None,
        );
        assert_eq!(
            manager
                .lock()
                .unwrap()
                .find_map(0, 0)
                .unwrap()
                .map()
                .get_typed_creature(guid)
                .unwrap()
                .unit()
                .emote_state_like_cpp(),
            expected_emote
        );
    }
}

#[test]
fn p2_184_live_corpse_removed_and_on_despawn_for_corpse_and_temp_summon() {
    let normal_entry = 94_401;
    let summoner_entry = 94_402;
    let summon_entry = 94_403;
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let mut mgr = MapManager::new(300_000, 10);
    let summoner_guid = spawn_creature(&mut mgr, 0, 0, summoner_entry, 94_402, pos);
    let normal_guid = ObjectGuid::create_creature_like_cpp(0, 0, normal_entry, 94_401);

    // Spawn a timer-expiring temporary summon with 100ms remaining.
    let summon_guid = wow_world_creature::summon_temporary_creature_with_type_like_cpp(
        &mut mgr,
        0,
        0,
        summoner_guid,
        summon_entry,
        Some(pos),
        TempSummonType::TimedDespawn,
        100,
        false,
        None,
        None,
    )
    .unwrap();
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(mgr));
    let registry = PlayerRegistry::new();

    let game_event_starts = Arc::new(AtomicUsize::new(0));
    let corpse_events = Arc::new(Mutex::new(Vec::<u16>::new()));
    let starts_ref = Arc::clone(&game_event_starts);
    let events_ref = Arc::clone(&corpse_events);

    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        // AI_INIT on normal_entry -> StartGameEvent(999) (MUST NOT fire on corpse decay!)
        row(
            normal_entry,
            0,
            SmartEventType::AiInit,
            [0; 5],
            SmartActionType::GameEventStart,
            [999, 0, 0, 0, 0, 0, 0],
        ),
        // CorpseRemoved -> StartGameEvent(101)
        row(
            normal_entry,
            1,
            SmartEventType::CorpseRemoved,
            [0; 5],
            SmartActionType::GameEventStart,
            [101, 0, 0, 0, 0, 0, 0],
        ),
        // OnDespawn -> StartGameEvent(102)
        row(
            normal_entry,
            2,
            SmartEventType::OnDespawn,
            [0; 5],
            SmartActionType::GameEventStart,
            [102, 0, 0, 0, 0, 0, 0],
        ),
        // Temp summon OnDespawn -> StartGameEvent(202)
        row(
            summon_entry,
            0,
            SmartEventType::OnDespawn,
            [0; 5],
            SmartActionType::GameEventStart,
            [202, 0, 0, 0, 0, 0, 0],
        ),
        // Summoner SummonDespawned(summon_entry) -> SetEmoteState(44)
        row(
            summoner_entry,
            0,
            SmartEventType::SummonDespawned,
            [summon_entry, 0, 0, 0, 0],
            SmartActionType::SetEmoteState,
            [44, 0, 0, 0, 0, 0, 0],
        ),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(scripts)
        .with_game_event_control_hook_like_cpp(Arc::new(move |start, event_id| {
            if start {
                starts_ref.fetch_add(1, Ordering::Relaxed);
                events_ref.lock().unwrap().push(event_id);
            }
            true
        }));

    // Tick 1 (150ms): decays normal_guid corpse AND expires summon_guid timer (100ms).
    let mut tick = admitted_outcome(150, vec![(0, 0, summoner_guid)]);
    tick.lifecycle
        .corpses_removed_like_cpp
        .push(CreatureSmartCorpseRemovedEventLikeCpp {
            map_id: 0,
            instance_id: 0,
            creature_guid: normal_guid,
            entry: normal_entry,
            spawn_id: 94_401,
            respawn_delay_secs: 60,
            is_temp_summon: false,
        });
    let _ = deliver_admitted_creature_lifecycle_talks_like_cpp(
        &tick,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        |_| None,
        None,
    );

    let fired = corpse_events.lock().unwrap().clone();
    assert_eq!(
        fired,
        vec![101, 102, 202],
        "AI_INIT(999) must not fire; CorpseRemoved(101), OnDespawn(102), and temp-summon OnDespawn(202) must fire once each"
    );
    assert_eq!(game_event_starts.load(Ordering::Relaxed), 3);
    // Summoner received SummonDespawned and temp summon was removed from map & runtime state.
    let guard = manager.lock().unwrap();
    let map = guard.find_map(0, 0).unwrap().map();
    assert!(map.get_typed_creature(summon_guid).is_none());
    assert_eq!(
        map.get_typed_creature(summoner_guid)
            .unwrap()
            .unit()
            .emote_state_like_cpp(),
        44
    );
    assert!(
        catalogs
            .smart_runtime_state
            .lock()
            .unwrap()
            .get(0, 0, normal_guid)
            .is_none()
    );
    assert!(
        catalogs
            .smart_runtime_state
            .lock()
            .unwrap()
            .get(0, 0, summon_guid)
            .is_none()
    );
}
