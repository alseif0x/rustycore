// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.237 end-to-end integration tests:
//! 1. `DoFleeToGetAssistance` (seek nearest ally -> arrival `CallAssistance`, timed flee fallback),
//!    `m_cannotReachTimer` (`>= 5000ms` NoPath evade + `ThreatClear`), and open-world home-leash
//!    evade (`> 60y`) with HP restoration and return-home `MonsterMove`.
//! 2. `WaypointMovementGenerator` polish (`move_type` Walk vs Run, explicit facing `orientation`,
//!    path-end `wander_distance_at_path_ends` + `SetHomePosition`).
//! 3. Live server-side `AreaTrigger` runtime (Sphere/Box/Cylinder/Polygon containment,
//!    `CONDITION_SOURCE_TYPE_AREATRIGGER = 28`, OnEnter `AddAura` + OnExit removal, spline & orbit
//!    motion, duration expiry + `dirty_maps` visibility refresh).

use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::unit::UnitFlags;
use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_entities::{
    AreaTrigger, AreaTriggerPosition2, AreaTriggerShapeInfo, AreaTriggerShapeType, Creature,
    MapObjectRecord, Player,
};
use wow_movement::MovementWalkRunSpeedSelectionMode;
use wow_movement::generators::{
    WaypointMoveType, WaypointMovementGenerator, WaypointNode, WaypointPath,
};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{
    AREATRIGGER_ACTION_ADDAURA_LIKE_CPP, AreaTriggerActionSpecLikeCpp,
    AreaTriggerRuntimeMetadataLikeCpp, CREATURE_NOPATH_EVADE_TIME_MS_LIKE_CPP,
    CreatureFleeModeLikeCpp, DEFAULT_CREATURE_FLEE_ASSISTANCE_RADIUS_LIKE_CPP,
    execute_do_flee_to_get_assistance_on_map_like_cpp,
    reset_area_trigger_runtime_for_tests_like_cpp, reset_flee_assist_runtime_for_tests_like_cpp,
    spawn_area_trigger_on_map_like_cpp, tick_area_triggers_on_maps_like_cpp,
    tick_creature_flee_and_evade_on_maps_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

static P237_TEST_LOCK: Mutex<()> = Mutex::new(());

fn spawn_online_player(
    mgr: &wow_world::session::SharedCanonicalMapManager,
    reg: &PlayerRegistry,
    low: i64,
    pos: Position,
) -> (
    ObjectGuid,
    flume::Receiver<Vec<u8>>,
    flume::Receiver<Vec<u8>>,
) {
    let guid = ObjectGuid::create_player(0, low);
    let mut p = Player::new(Some(low as u64), false);
    {
        let u = p.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_level(80);
        u.set_max_health(10_000);
        u.set_health(10_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    {
        let mut g = mgr.lock().unwrap();
        if g.find_map(0, 0).is_none() {
            g.create_world_map(0, 0);
        }
        g.find_map_mut(0, 0)
            .unwrap()
            .map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
    }
    let (tx_inst, rx_inst) = flume::bounded(128);
    let (tx_realm, rx_realm) = flume::bounded(128);
    let (cmd_tx, _cmd_rx) = flume::bounded(32);
    reg.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new(
                format!("Hero{low}"),
                low as u32,
                0,
                1,
                1,
                0,
                2,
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
    (guid, rx_inst, rx_realm)
}

fn spawn_creature(
    mgr: &wow_world::session::SharedCanonicalMapManager,
    entry: u32,
    low: i64,
    faction: u32,
    pos: Position,
    home: Position,
) -> ObjectGuid {
    let guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, entry, low);
    let mut c = Creature::new(false);
    {
        let u = c.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().object_mut().set_entry(entry);
        u.world_mut().set_map(0, 0).unwrap();
        u.world_mut().relocate(pos);
        u.set_faction(faction);
        u.set_max_health(2_000);
        u.set_health(500);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    c.set_ai_home_position(home);
    let mut g = mgr.lock().unwrap();
    g.find_map_mut(0, 0)
        .unwrap()
        .map_mut()
        .insert_map_object_record(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
    guid
}

fn drain_ops(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    let mut out = Vec::new();
    while let Ok(b) = rx.try_recv() {
        if b.len() >= 2 {
            out.push(u16::from_le_bytes([b[0], b[1]]));
        }
    }
    out
}

#[test]
fn flee_for_assist_nopath_and_open_world_leash_evade_end_to_end_p2_237() {
    let _guard = P237_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    reset_flee_assist_runtime_for_tests_like_cpp();

    let mgr = shared_map_manager();
    let reg = Arc::new(PlayerRegistry::new());
    reg.bind_canonical_map_manager(Arc::clone(&mgr));

    let (player_guid, rx_inst, rx_realm) =
        spawn_online_player(&mgr, &reg, 237_001, Position::new(0.0, 0.0, 0.0, 0.0));
    let runner_guid = spawn_creature(
        &mgr,
        40_001,
        237_101,
        14,
        Position::new(5.0, 0.0, 0.0, 0.0),
        Position::new(5.0, 0.0, 0.0, 0.0),
    );
    let ally_guid = spawn_creature(
        &mgr,
        40_002,
        237_102,
        14,
        Position::new(15.0, 0.0, 0.0, 0.0),
        Position::new(15.0, 0.0, 0.0, 0.0),
    );
    let nopath_guid = spawn_creature(
        &mgr,
        40_003,
        237_103,
        14,
        Position::new(8.0, 4.0, 0.0, 0.0),
        Position::new(8.0, 4.0, 0.0, 0.0),
    );
    let leashed_guid = spawn_creature(
        &mgr,
        40_004,
        237_104,
        14,
        Position::new(80.0, 0.0, 0.0, 0.0),
        Position::new(10.0, 0.0, 0.0, 0.0),
    );

    {
        let mut g = mgr.lock().unwrap();
        let map = g.find_map_mut(0, 0).unwrap().map_mut();
        for cg in [runner_guid, nopath_guid, leashed_guid] {
            let c = map.get_typed_creature_mut(cg).unwrap();
            c.enter_combat(player_guid);
            let cb = &mut c.unit_mut().subsystems_mut().combat;
            let _ = cb.set_in_combat_with(player_guid, false, false);
            cb.add_threat(player_guid, 50.0);
            let fl = c.unit().unit_flags_like_cpp() | UnitFlags::IN_COMBAT;
            c.unit_mut().set_unit_flags_like_cpp(fl);
        }
        map.get_typed_creature_mut(nopath_guid)
            .unwrap()
            .set_cannot_reach_target_like_cpp(true);
    }

    // 1. DoFleeToGetAssistance finds ally within 30y and launches SeekAssistance spline.
    let flee = execute_do_flee_to_get_assistance_on_map_like_cpp(
        &mgr,
        &reg,
        0,
        0,
        runner_guid,
        DEFAULT_CREATURE_FLEE_ASSISTANCE_RADIUS_LIKE_CPP,
    );
    assert!(flee.started);
    assert!(matches!(
        flee.mode,
        Some(CreatureFleeModeLikeCpp::SeekAssistance { ally_guid: a, .. }) if a == ally_guid
    ));
    assert!(drain_ops(&rx_inst).contains(&(ServerOpcodes::OnMonsterMove as u16)));

    // 2. Tick 5s -> runner arrives at ally (CallAssistance), nopath_guid hits 5000ms NoPath evade,
    //    leashed_guid (> 60y from home) hits open-world leash evade + ThreatClear + full HP reset.
    let summary = tick_creature_flee_and_evade_on_maps_like_cpp(
        &mgr,
        &reg,
        CREATURE_NOPATH_EVADE_TIME_MS_LIKE_CPP,
    );
    assert_eq!(summary.assistance_calls, 1);
    assert_eq!(summary.nopath_evades, 1);
    assert_eq!(summary.leash_evades, 1);
    assert!(drain_ops(&rx_realm).contains(&(ServerOpcodes::ThreatClear as u16)));

    {
        let g = mgr.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        let ally = map.get_typed_creature(ally_guid).unwrap();
        assert!(
            ally.unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::IN_COMBAT),
            "ally must be pulled into combat by CallAssistance"
        );
        let nopath = map.get_typed_creature(nopath_guid).unwrap();
        assert_eq!(
            nopath.unit().data().health,
            2_000,
            "NoPath evade must restore full HP"
        );
        assert!(
            !nopath
                .unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::IN_COMBAT)
        );
        let leashed = map.get_typed_creature(leashed_guid).unwrap();
        assert_eq!(
            leashed.unit().data().health,
            2_000,
            "leash evade must restore full HP"
        );
        assert!(
            !leashed
                .unit()
                .unit_flags_like_cpp()
                .contains(UnitFlags::IN_COMBAT)
        );
    }

    reset_flee_assist_runtime_for_tests_like_cpp();
}

#[test]
fn waypoint_polish_and_live_areatrigger_enter_exit_and_expiry_p2_237() {
    let _guard = P237_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    reset_area_trigger_runtime_for_tests_like_cpp();

    // 1. Waypoint polish: Walk/Run move_type, facing orientation, path-end wander & home update.
    let n0 = WaypointNode::from_parts_like_cpp(
        0,
        Position::xyz(10.0, 0.0, 0.0),
        Some(1.25),
        0,
        WaypointMoveType::Walk,
    );
    let n1 = WaypointNode::from_parts_like_cpp(
        1,
        Position::xyz(20.0, 0.0, 0.0),
        Some(2.5),
        0,
        WaypointMoveType::Run,
    );
    let path = WaypointPath::with_meta_like_cpp(99, vec![n0, n1], WaypointMoveType::Run, false);
    let mut wp = WaypointMovementGenerator::from_path(
        path,
        false,
        None,
        None,
        MovementWalkRunSpeedSelectionMode::Default,
        None,
        Some(8.0),
        false,
        false,
    );
    let first = wp.on_arrived_like_cpp(None);
    assert_eq!(first.facing_orientation, Some(1.25));
    let _ = wp.compute_next_node_like_cpp();
    let last = wp.on_arrived_like_cpp(None);
    assert_eq!(last.facing_orientation, Some(2.5));
    assert_eq!(last.wander_distance_at_path_ends, Some(8.0));
    assert!(last.update_home_position.is_some());

    // 2. Live server-side AreaTrigger runtime: Polygon containment, OnEnter AddAura, OnExit remove, expiry.
    let mgr = shared_map_manager();
    let reg = Arc::new(PlayerRegistry::new());
    reg.bind_canonical_map_manager(Arc::clone(&mgr));
    let (player_guid, _rx_inst, _rx_realm) =
        spawn_online_player(&mgr, &reg, 237_201, Position::new(102.0, 102.0, 0.0, 0.0));

    let at_guid =
        ObjectGuid::create_world_object(HighGuid::AreaTrigger, 0, 1, 0, 0, 77_001, 237_301);
    let mut at = AreaTrigger::new();
    at.world_mut().object_mut().create(at_guid);
    at.world_mut().object_mut().set_entry(77_001);
    at.world_mut().set_map(0, 0).unwrap();
    at.world_mut()
        .relocate(Position::new(100.0, 100.0, 0.0, 0.0));
    at.world_mut().object_mut().add_to_world();
    at.set_shape_info(AreaTriggerShapeInfo {
        shape_type: AreaTriggerShapeType::Polygon,
        data: [5.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        polygon_vertices: vec![
            AreaTriggerPosition2 { x: 0.0, y: 0.0 },
            AreaTriggerPosition2 { x: 6.0, y: 0.0 },
            AreaTriggerPosition2 { x: 6.0, y: 6.0 },
            AreaTriggerPosition2 { x: 0.0, y: 6.0 },
        ],
        polygon_vertices_target: Vec::new(),
    });
    at.set_duration(1_000);
    assert!(at.contains_point_like_cpp(&Position::new(102.0, 102.0, 0.0, 0.0)));
    assert!(!at.contains_point_like_cpp(&Position::new(120.0, 120.0, 0.0, 0.0)));

    let mut dirty = HashSet::new();
    let meta = AreaTriggerRuntimeMetadataLikeCpp {
        template_id: 77_001,
        actions: vec![AreaTriggerActionSpecLikeCpp {
            action_type: AREATRIGGER_ACTION_ADDAURA_LIKE_CPP,
            action_param: 55_237,
            target_type: 0,
        }],
        ..Default::default()
    };
    assert!(spawn_area_trigger_on_map_like_cpp(
        &mgr, 0, 0, at, meta, &mut dirty
    ));
    assert!(dirty.remove(&(0, 0)));

    let s1 = tick_area_triggers_on_maps_like_cpp(&mgr, &reg, 200, &mut dirty);
    assert_eq!(s1.units_entered, 1);
    assert_eq!(s1.actions_executed, 1);
    {
        let g = mgr.lock().unwrap();
        let p = g
            .find_map(0, 0)
            .unwrap()
            .map()
            .get_typed_player(player_guid)
            .unwrap();
        assert!(
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == 55_237)
        );
    }

    // Expire trigger after remaining 800ms -> OnExit auto-removes aura, removes trigger, marks dirty_maps!
    let s2 = tick_area_triggers_on_maps_like_cpp(&mgr, &reg, 900, &mut dirty);
    assert_eq!(s2.triggers_expired, 1);
    assert_eq!(s2.units_exited, 1);
    assert!(dirty.contains(&(0, 0)));
    {
        let g = mgr.lock().unwrap();
        let map = g.find_map(0, 0).unwrap().map();
        assert!(map.get_area_trigger(at_guid).is_none());
        let p = map.get_typed_player(player_guid).unwrap();
        assert!(
            !p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .any(|a| a.spell_id == 55_237)
        );
    }

    reset_area_trigger_runtime_for_tests_like_cpp();
}
