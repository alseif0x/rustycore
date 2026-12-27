// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.185 end-to-end integration tests:
//! 1. Live SmartAI polling combat/friendly/distance events (`Range` 9, `HasAura` 23,
//!    `VictimCasting` 13, `TargetBuffed` 24, `FriendlyHealthPct` 74, `FriendlyIsCc` 15,
//!    `FriendlyMissingBuff` 16, `DistanceCreature` 75, `DistanceGameObject` 76).
//! 2. Live `SmartTrigger` (`AreaTriggerScript("SmartTrigger")`, `SMART_SCRIPT_TYPE_AREATRIGGER = 2`,
//!    `SMART_EVENT_AREATRIGGER_ONTRIGGER = 46`) via `handle_area_trigger_with_catalogs_like_cpp`,
//!    including alive-player gating and consumption.
//! 3. Live `SmartEventTrigger` (`SMART_SCRIPT_TYPE_EVENT = 3`, `SMART_EVENT_SEND_EVENT_TRIGGER = 87`),
//!    `SmartGameObjectAI::EventInform` (`71`), and `SmartGameObjectAI::OnLootStateChanged` (`70`)
//!    across both canonical `set_canonical_gameobject_loot_state_like_cpp` and SmartAI GO actions.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::spell::SpellState;
use wow_constants::{DeathState, UnitState};
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position, guid::HighGuid};
use wow_data::{
    AreaTriggerDb2Entry, AreaTriggerDb2Store, AreaTriggerScriptRowLikeCpp,
    AreaTriggerScriptStoreLikeCpp, AreaTriggerStore, Db2Position3, ScriptNameInternerLikeCpp,
    TavernAreaTriggerStoreLikeCpp,
};
use wow_entities::{
    AuraApplicationLikeCpp, Creature, CurrentSpellRef, CurrentSpellSlot, GameObject, GoState,
    LootState, MapObjectRecord, Player,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_world::session::registry::build_dispatch_table;
use wow_world::session::{CreatureTextCatalogsLikeCpp, WorldSession};
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp,
};
use wow_world_core::session::mailbox::{
    DurableCreatureRuntimeCommandsLikeCpp, SharedClientVisibleGuidsLikeCpp,
    SharedClientVisibleTransportsLikeCpp,
};
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState, SharedCanonicalMapManager};
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, dispatch_smart_game_event_trigger_and_go_inform_like_cpp,
    live_creature_text_catalogs_like_cpp, register_live_creature_text_catalogs_like_cpp,
    run_admitted_creature_smart_scripts_like_cpp,
};
use wow_world_instances::handle_area_trigger_with_catalogs_like_cpp;

const AT_SMART_TRIGGER_ID: u32 = 95_100;
const AT_TARGET_GO_ENTRY: u32 = 95_101;
const EVENT_SMART_ID: u32 = 95_200;
const GO_EVENT_INFORM_ENTRY: u32 = 95_201;
const GO_LOOT_STATE_ENTRY: u32 = 95_202;
const GO_CONTROLLED_DOOR_ENTRY: u32 = 95_203;

fn smart_row(
    entry: u32,
    source_type: SmartScriptType,
    event_id: u32,
    event_type: SmartEventType,
    event_params: [u32; 5],
    action_type: SmartActionType,
    action_params: [u32; 7],
    target_type: SmartTargetType,
    target_params: [u32; 4],
) -> SmartScriptHolder {
    SmartScriptHolder {
        entry_or_guid: i64::from(entry),
        source_type,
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
        target_type: target_type as u8,
        target_params,
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    }
}

fn spawn_creature(
    mgr: &mut MapManager,
    entry: u32,
    spawn_id: u64,
    faction: u32,
    pos: Position,
    hp: u64,
    max_hp: u64,
) -> ObjectGuid {
    if mgr.find_map(0, 0).is_none() {
        let _ = mgr.create_world_map(0, 0);
    }
    let guid = ObjectGuid::create_creature_like_cpp(0, 0, entry, spawn_id as i64);
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut().world_mut().set_map(0, 0).unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.set_spawn_id(spawn_id);
    c.set_faction(faction);
    c.unit_mut().set_max_health(max_hp);
    c.unit_mut().set_health(hp);
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
    guid
}

fn spawn_go(mgr: &mut MapManager, entry: u32, spawn_id: u64, pos: Position) -> ObjectGuid {
    if mgr.find_map(0, 0).is_none() {
        let _ = mgr.create_world_map(0, 0);
    }
    let guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 0, 0, 0, entry, spawn_id as i64);
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(guid);
    go.world_mut().object_mut().set_entry(entry);
    go.world_mut().set_map(0, 0).unwrap();
    go.world_mut().relocate(pos);
    go.set_spawn_id(spawn_id);
    go.set_go_state(GoState::Ready);
    go.set_loot_state(LootState::Ready, None);
    mgr.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
    guid
}

fn aura_app(slot: u8, spell_id: i32, stacks: u8, caster: ObjectGuid) -> AuraApplicationLikeCpp {
    AuraApplicationLikeCpp {
        spell_id,
        difficulty_id: 0,
        caster_guid: caster,
        slot,
        duration_total: 60_000,
        duration_remaining: 60_000,
        stack_count: stacks,
        aura_flags: 0,
        effect_mask: 1,
        aura_interrupt_flags: 0,
        aura_interrupt_flags2: 0,
        represented_effect: None,
        represented_amount: 0,
        represented_effect_amounts: Vec::new(),
        represented_misc_value: None,
        represented_multiplier: 1.0,
        applied_at: Instant::now(),
    }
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

#[test]
fn p2_185_live_polling_events_range_aura_casting_friendly_and_distance() {
    let boss_entry = 95_001;
    let ally_entry = 95_002;
    let landmark_entry = 95_003;
    let go_entry = 95_004;

    let mut mgr = MapManager::new(300_000, 10);
    let boss = spawn_creature(
        &mut mgr,
        boss_entry,
        1001,
        14,
        Position::new(0.0, 0.0, 0.0, 0.0),
        1000,
        1000,
    );
    let ally_low = spawn_creature(
        &mut mgr,
        ally_entry,
        1002,
        14,
        Position::new(5.0, 0.0, 0.0, 0.0),
        200,
        1000,
    );
    let ally_cc = spawn_creature(
        &mut mgr,
        ally_entry,
        1003,
        14,
        Position::new(6.0, 0.0, 0.0, 0.0),
        900,
        1000,
    );
    let landmark = spawn_creature(
        &mut mgr,
        landmark_entry,
        1004,
        35,
        Position::new(8.0, 0.0, 0.0, 0.0),
        1000,
        1000,
    );
    let _go_landmark = spawn_go(&mut mgr, go_entry, 2001, Position::new(4.0, 0.0, 0.0, 0.0));

    // Spawn player victim at distance 15 yards casting spell 600 with 2 stacks of aura 700.
    let player_guid = ObjectGuid::create_player(0, 95_010);
    {
        let map = mgr.find_map_mut(0, 0).unwrap().map_mut();
        let mut p = Player::new(Some(95_010), false);
        p.unit_mut().world_mut().object_mut().create(player_guid);
        p.unit_mut().world_mut().set_map(0, 0).unwrap();
        p.unit_mut()
            .world_mut()
            .relocate(Position::new(15.0, 0.0, 0.0, 0.0));
        p.unit_mut().world_mut().object_mut().add_to_world();
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_max_health(1000);
        p.unit_mut().set_health(1000);
        p.unit_mut().subsystems_mut().spells.set_current_spell(
            CurrentSpellSlot::Generic,
            CurrentSpellRef {
                spell_id: 600,
                caster_guid: Some(player_guid),
                cast_id: None,
                cast_time_ms: 2_000,
                state: SpellState::Preparing,
                interruptible: true,
                allow_actions_during_channel: false,
                delay_combat_timer_during_cast: true,
            },
        );
        p.unit_mut()
            .subsystems_mut()
            .auras
            .insert_runtime_application_like_cpp(aura_app(0, 700, 2, player_guid));
        map.insert_map_object_record(MapObjectRecord::new_player(p).unwrap())
            .unwrap();

        // Boss has 2 stacks of aura 500, is in combat with player_guid.
        map.with_creature_mut_like_cpp(boss, |c| {
            c.unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(aura_app(0, 500, 2, boss));
            let _ =
                c.unit_mut()
                    .subsystems_mut()
                    .combat
                    .set_in_combat_with(player_guid, false, false);
            c.unit_mut().set_attacking(Some(player_guid));
        });
        // ally_low is in combat (20% HP, missing buff 800); ally_cc is in combat + STUNNED (has buff 800).
        map.with_creature_mut_like_cpp(ally_low, |c| {
            let _ =
                c.unit_mut()
                    .subsystems_mut()
                    .combat
                    .set_in_combat_with(player_guid, false, false);
        });
        map.with_creature_mut_like_cpp(ally_cc, |c| {
            let _ =
                c.unit_mut()
                    .subsystems_mut()
                    .combat
                    .set_in_combat_with(player_guid, false, false);
            c.unit_mut().add_unit_state(UnitState::STUNNED.bits());
            c.unit_mut()
                .subsystems_mut()
                .auras
                .insert_runtime_application_like_cpp(aura_app(0, 800, 1, boss));
        });
    }

    // Track each event via unique GameEventStart IDs.
    let fired = Arc::new(Mutex::new(Vec::<u16>::new()));
    let fired_ref = Arc::clone(&fired);
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            0,
            SmartEventType::Range,
            [10, 20, 5_000, 5_000, 0],
            SmartActionType::GameEventStart,
            [1, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            1,
            SmartEventType::HasAura,
            [500, 2, 5_000, 5_000, 0],
            SmartActionType::GameEventStart,
            [2, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            2,
            SmartEventType::VictimCasting,
            [5_000, 5_000, 600, 0, 0],
            SmartActionType::GameEventStart,
            [3, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            3,
            SmartEventType::TargetBuffed,
            [700, 2, 5_000, 5_000, 0],
            SmartActionType::GameEventStart,
            [4, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            4,
            SmartEventType::FriendlyHealthPct,
            [1, 30, 5_000, 5_000, 20],
            SmartActionType::GameEventStart,
            [5, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            5,
            SmartEventType::FriendlyIsCc,
            [20, 5_000, 5_000, 0, 0],
            SmartActionType::GameEventStart,
            [6, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            6,
            SmartEventType::FriendlyMissingBuff,
            [800, 20, 5_000, 5_000, 0],
            SmartActionType::GameEventStart,
            [7, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            7,
            SmartEventType::DistanceCreature,
            [0, landmark_entry, 10, 500, 0],
            SmartActionType::GameEventStart,
            [8, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
        smart_row(
            boss_entry,
            SmartScriptType::Creature,
            8,
            SmartEventType::DistanceGameObject,
            [2001, 0, 10, 500, 0],
            SmartActionType::GameEventStart,
            [9, 0, 0, 0, 0, 0, 0],
            SmartTargetType::Self_,
            [0; 4],
        ),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(scripts)
        .with_game_event_control_hook_like_cpp(Arc::new(move |start, id| {
            if start {
                fired_ref.lock().unwrap().push(id);
            }
            true
        }));
    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(mgr));
    let registry = PlayerRegistry::new();

    // Tick 1 (100ms): fires events 1..=7; DistanceCreature/DistanceGameObject wait on InitTimer(500ms).
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &admitted_outcome(
            100,
            vec![
                (0, 0, boss),
                (0, 0, ally_low),
                (0, 0, ally_cc),
                (0, 0, landmark),
            ],
        ),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(fired.lock().unwrap().clone(), vec![1, 2, 3, 4, 5, 6, 7]);

    // Tick 2 (450ms): DistanceCreature (8) & DistanceGameObject (9) now expire and fire!
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &admitted_outcome(450, vec![(0, 0, boss)]),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(
        fired.lock().unwrap().clone(),
        vec![1, 2, 3, 4, 5, 6, 7, 8, 9]
    );
}

fn ensure_p2_185_global_smart_catalogs() {
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        let scripts = Arc::new(SmartScriptStore::from_rows(vec![
            // SmartTrigger (AreaTrigger 95_100) -> GoSetGoState(Active=0) on closest GO entry AT_TARGET_GO_ENTRY
            smart_row(
                AT_SMART_TRIGGER_ID,
                SmartScriptType::AreaTrigger,
                0,
                SmartEventType::AreaTriggerOnTrigger,
                [0; 5],
                SmartActionType::GoSetGoState,
                [0, 0, 0, 0, 0, 0, 0],
                SmartTargetType::ClosestGameObject,
                [AT_TARGET_GO_ENTRY, 50, 0, 0],
            ),
            // SmartEventTrigger (Event 95_200) -> GoSetGoState(Active=0) on closest GO entry GO_CONTROLLED_DOOR_ENTRY
            smart_row(
                EVENT_SMART_ID,
                SmartScriptType::Event,
                0,
                SmartEventType::SendEventTrigger,
                [0; 5],
                SmartActionType::GoSetGoState,
                [0, 0, 0, 0, 0, 0, 0],
                SmartTargetType::ClosestGameObject,
                [GO_CONTROLLED_DOOR_ENTRY, 50, 0, 0],
            ),
            // SmartGameObjectAI::EventInform (GO_EVENT_INFORM_ENTRY, event_id=EVENT_SMART_ID) -> GoSetGoState(Active=0) on self
            smart_row(
                GO_EVENT_INFORM_ENTRY,
                SmartScriptType::GameObject,
                0,
                SmartEventType::GoEventInform,
                [EVENT_SMART_ID, 0, 0, 0, 0],
                SmartActionType::GoSetGoState,
                [0, 0, 0, 0, 0, 0, 0],
                SmartTargetType::Self_,
                [0; 4],
            ),
            // SmartGameObjectAI::OnLootStateChanged (GO_LOOT_STATE_ENTRY, state=Activated=2) -> GoSetGoState(Active=0) on self
            smart_row(
                GO_LOOT_STATE_ENTRY,
                SmartScriptType::GameObject,
                0,
                SmartEventType::GoLootStateChanged,
                [LootState::Activated as u32, 0, 0, 0, 0],
                SmartActionType::GoSetGoState,
                [0, 0, 0, 0, 0, 0, 0],
                SmartTargetType::Self_,
                [0; 4],
            ),
        ]));
        register_live_creature_text_catalogs_like_cpp(Arc::new(
            CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(scripts),
        ));
    });
}

#[tokio::test]
async fn p2_185_live_smart_trigger_event_trigger_go_event_inform_and_loot_state() {
    ensure_p2_185_global_smart_catalogs();

    let pos = Position::new(10.0, 20.0, 0.0, 0.0);
    let mut mgr = MapManager::new(300_000, 10);
    let go_at = spawn_go(&mut mgr, AT_TARGET_GO_ENTRY, 3001, pos);
    let go_event_inform = spawn_go(&mut mgr, GO_EVENT_INFORM_ENTRY, 3002, pos);
    let go_loot_state = spawn_go(&mut mgr, GO_LOOT_STATE_ENTRY, 3003, pos);
    let go_event_door = spawn_go(&mut mgr, GO_CONTROLLED_DOOR_ENTRY, 3004, pos);

    let player_guid = ObjectGuid::create_player(0, 95_110);
    let handle = {
        let mut player = Player::new(Some(95_110), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(0, 0).unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(1000);
        player.unit_mut().set_health(1000);
        mgr.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    let manager: SharedCanonicalMapManager = Arc::new(Mutex::new(mgr));
    let registry = Arc::new(PlayerRegistry::new());
    let (_in_tx, packet_rx) = flume::bounded(16);
    let (send_tx, _send_rx) = flume::unbounded();
    let (realm_tx, _realm_rx) = flume::unbounded();
    let (cmd_tx, _cmd_rx) = flume::unbounded();
    let (phase_tx, _phase_rx) = flume::unbounded();
    let identity = PlayerDirectoryIdentityLikeCpp::new_with_bnet(
        "TriggerHero",
        95_110,
        0,
        0,
        1,
        1,
        0,
        2,
        "enUS",
        Some(handle),
    );
    let _ = registry.register_or_replace(
        player_guid,
        PlayerSessionRegistrationLikeCpp {
            identity,
            placement: PlayerDirectoryPlacementLikeCpp {
                position: pos,
                map_id: 0,
                instance_id: 0,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: send_tx.clone(),
            realm_send_tx: realm_tx.clone(),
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

    let mut session = WorldSession::new(
        95_110,
        "P2185Tester".into(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        packet_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_player_registry(Arc::clone(&registry));
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
        core.install_realm_send_channel_for_test(realm_tx);
    }
    session.set_state(SessionState::LoggedIn);

    // 1. Live SmartTrigger via handle_area_trigger_with_catalogs_like_cpp
    let at_db2 = AreaTriggerDb2Store::from_entries([AreaTriggerDb2Entry {
        id: AT_SMART_TRIGGER_ID,
        message: String::new(),
        pos: Db2Position3 {
            x: pos.x,
            y: pos.y,
            z: pos.z,
        },
        continent_id: 0,
        phase_use_flags: 0,
        phase_id: 0,
        phase_group_id: 0,
        radius: 10.0,
        box_length: 0.0,
        box_width: 0.0,
        box_height: 0.0,
        box_yaw: 0.0,
        shape_type: 0,
        shape_id: 0,
        area_trigger_action_set_id: 0,
        flags: 0,
    }]);
    let mut interner = ScriptNameInternerLikeCpp::new();
    let script_store = AreaTriggerScriptStoreLikeCpp::from_rows_like_cpp(
        [AreaTriggerScriptRowLikeCpp {
            entry: AT_SMART_TRIGGER_ID,
            script_name: "SmartTrigger".into(),
        }],
        |id| id == AT_SMART_TRIGGER_ID,
        &mut interner,
    )
    .store;
    assert!(script_store.is_smart_trigger_like_cpp(AT_SMART_TRIGGER_ID));

    let at_catalogs = wow_world::session::AreaTriggerCatalogsLikeCpp {
        db2: Arc::new(at_db2),
        destinations: Arc::new(AreaTriggerStore::new()),
        scripts: Arc::new(script_store),
        taverns: Arc::new(TavernAreaTriggerStoreLikeCpp::default()),
        script_dispatcher: None,
    };
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(AT_SMART_TRIGGER_ID);
    pkt.write_bit(true); // entered
    pkt.write_bit(true); // from_client
    pkt.flush_bits();
    pkt.reset_read();
    handle_area_trigger_with_catalogs_like_cpp(&mut session, &at_catalogs, &item_gen, pkt).await;
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_at)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8,
        "SmartTrigger must activate nearby GO via SMART_EVENT_AREATRIGGER_ONTRIGGER"
    );

    // 2. Live SmartEventTrigger (87) + SmartGameObjectAI::EventInform (71)
    let catalogs = live_creature_text_catalogs_like_cpp().unwrap();
    let mut casts = Vec::new();
    let mut dirty = Vec::new();
    let mut deliveries = Vec::new();
    let fired = dispatch_smart_game_event_trigger_and_go_inform_like_cpp(
        catalogs,
        &manager,
        0,
        0,
        EVENT_SMART_ID,
        "SmartEventTrigger",
        Some(player_guid),
        Some(go_event_inform),
        &[],
        &mut casts,
        &mut dirty,
        &mut deliveries,
    );
    assert_eq!(fired, 2);
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_event_door)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8,
        "SmartEventTrigger must activate GO_CONTROLLED_DOOR_ENTRY via SMART_EVENT_SEND_EVENT_TRIGGER"
    );
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_event_inform)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8,
        "SmartGameObjectAI::EventInform must activate GO_EVENT_INFORM_ENTRY via SMART_EVENT_GO_EVENT_INFORM"
    );

    // 3. Live SmartGameObjectAI::OnLootStateChanged (70) via canonical GO loot-state mutation outside locks
    let outcome = SessionHubHostLikeCpp::core(&session)
        .loot_release_access_like_cpp()
        .set_canonical_gameobject_loot_state_like_cpp(
            go_loot_state,
            LootState::Activated,
            Some(player_guid),
            0,
            false,
        )
        .unwrap();
    assert_eq!(outcome.new_loot_state, Some(LootState::Activated));
    assert_eq!(
        manager
            .lock()
            .unwrap()
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_game_object(go_loot_state)
            .unwrap()
            .data()
            .state,
        GoState::Active as i8,
        "SmartGameObjectAI::OnLootStateChanged must activate GO_LOOT_STATE_ENTRY when LootState becomes Activated"
    );
}
