// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.213 integration tests:
//! 1. Live `CreatureGroup` formations (`CreatureGroups.cpp`, `FormationMovementGenerator.cpp`).
//! 2. Live `GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING` & Siege Destruction (`GameObject.cpp:1063-1074,
//!    3540-3681`, `SpellEffects.cpp:4932-4967`, `GameObjectPackets.cpp:52-61`).

use std::f32::consts::PI;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, PowerType, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::progression_rewards::{FactionTemplateEntry, FactionTemplateStore};
use wow_data::spell::{SpellEffectInfo, SpellInfo, spell_effect_types};
use wow_data::{
    DestructibleModelDataEntry, DestructibleModelDataStore, EventScriptStepLikeCpp,
    EventScriptStoreLikeCpp, MapEntry, MapStore, ScriptCommandLikeCpp, SpellStore,
};
use wow_entities::{
    CharmType, Creature, CreatureAiState, CreatureFormationInfoLikeCpp,
    DEFAULT_DESTRUCTIBLE_BUILDING_MAX_HEALTH_LIKE_CPP, GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGE_EVENT,
    GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGED_EVENT, GAMEOBJECT_DATA_DESTRUCTIBLE_DESTROYED_EVENT,
    GAMEOBJECT_DATA_DESTRUCTIBLE_MODEL_REC, GAMEOBJECT_DATA_DESTRUCTIBLE_REBUILDING_EVENT,
    GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING, GO_FLAG_DAMAGED_LIKE_CPP, GO_FLAG_DESTROYED_LIKE_CPP,
    GameObject, GameObjectCreateLifecycleRecord, GameObjectDestructibleStateLikeCpp,
    GameObjectTemplateLifecycleRecord, GoState, MAX_GAMEOBJECT_DATA, MapObjectRecord, Player,
    SpellCastMetadata,
};
use wow_map::{
    FORMATION_FLAG_IDLE_IN_FORMATION_LIKE_CPP, FORMATION_FLAG_LEADER_ASSISTS_MEMBER_LIKE_CPP,
    FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP, ManagedMapKind, MapKey,
    clear_pending_destructible_gates_for_tests_like_cpp,
    clear_pending_game_object_game_events_for_tests_like_cpp,
};
use wow_movement::{
    MoveSplineInit, UNIT_STATE_FOLLOW_FORMATION_LIKE_CPP,
    UNIT_STATE_FOLLOW_FORMATION_MOVE_LIKE_CPP, WaypointCurrentInfo, WaypointMovementGenerator,
    WaypointNode, WaypointPath,
};
use wow_packet::WorldPacket;
use wow_packet::packets::spell::{SpellCastVisual, SpellTargetData};
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, BossEncounterPostLifecycleConfigLikeCpp,
    CreatureExecutionAdmissionLikeCpp, CreatureExecutionOwnerLikeCpp, CreatureTextCatalogsLikeCpp,
    SessionHandlerCatalogsLikeCpp, SessionState, SharedCanonicalMapManager, WorldSession,
    boss_encounter_post_lifecycle_hook_like_cpp,
    deliver_admitted_creature_lifecycle_talks_like_cpp,
};
use wow_world_core::creature_movement::CreatureMovementLikeCpp;
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::SessionHubHostLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::{
    CreatureAttackStartLikeCppCommand, CreatureAttackStopLikeCppCommand,
    DurableCreatureRuntimeCommandsLikeCpp,
};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_entities::charm_possess_runtime::set_charmed_by_on_map_like_cpp;
use wow_world_instances::{
    BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, WG_MAP_ID_LIKE_CPP,
    WgTowerLikeCpp, bg_runtime_destroy_destructible_go_like_cpp,
    global_outdoor_pvp_snapshot_like_cpp, reset_global_outdoor_pvp_for_tests_like_cpp,
    with_global_outdoor_pvp_mut_like_cpp,
};
use wow_world_spell::{
    clear_pending_destructible_building_events_for_tests_like_cpp,
    execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

static GLOBAL_DESTRUCTIBLE_TEST_LOCK: Mutex<()> = Mutex::new(());

const SPELL_SIEGE_DAMAGE_6000: i32 = 95_001;
const SPELL_DEMOLISHER_BOULDER_10000: i32 = 95_002;
const SPELL_SIEGE_REPAIR_20000: i32 = 95_003;
const SPELL_SET_REBUILDING_STATE: i32 = 95_004;
const SPELL_PLAYER_BOLT_50: i32 = 95_005;

const MODEL_REC_SOTA_GATE: u32 = 77;
const DISPLAY_BASE_INTACT: u32 = 7_000;
const DISPLAY_STATE1_DAMAGED: u32 = 7_001;
const DISPLAY_STATE2_DESTROYED: u32 = 7_002;
const DISPLAY_STATE3_REBUILDING: u32 = 7_003;

const EVENT_GATE_DAMAGE: u32 = 21_101;
const EVENT_GATE_DAMAGED: u32 = 21_102;
const EVENT_GATE_DESTROYED: u32 = 21_103;
const EVENT_GATE_REBUILDING: u32 = 21_104;
const GO_ENTRY_SOTA_GREEN_GATE: u32 = 190_722;

fn empty_phases(diff_ms: u32) -> AdmittedCreatureCombatPhasesOutcomeLikeCpp {
    AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: u64::from(diff_ms),
        admitted_diff_ms: diff_ms,
        admitted_creatures: Vec::new(),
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

fn build_test_map_store() -> Arc<MapStore> {
    let mk = |id: u32, instance_type: i8| MapEntry {
        id,
        instance_type,
        expansion_id: 2,
        parent_map_id: -1,
        cosmetic_parent_map_id: -1,
        flags1: 0,
        flags2: 0,
    };
    Arc::new(MapStore::from_entries([
        mk(0, 0),
        mk(u32::from(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP), 3),
        mk(u32::from(BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP), 3),
        mk(u32::from(WG_MAP_ID_LIKE_CPP), 0),
    ]))
}

fn build_faction_store() -> Arc<FactionTemplateStore> {
    Arc::new(FactionTemplateStore::from_entries([
        FactionTemplateEntry {
            id: 1,
            faction: 1,
            flags: 0,
            faction_group: 0x02,
            friend_group: 0x02,
            enemy_group: 0x04,
            enemies: [2, 14, 0, 0, 0, 0, 0, 0],
            friend: [1, 0, 0, 0, 0, 0, 0, 0],
        },
        FactionTemplateEntry {
            id: 2,
            faction: 2,
            flags: 0,
            faction_group: 0x04,
            friend_group: 0x04,
            enemy_group: 0x02,
            enemies: [1, 14, 0, 0, 0, 0, 0, 0],
            friend: [2, 0, 0, 0, 0, 0, 0, 0],
        },
        FactionTemplateEntry {
            id: 14,
            faction: 14,
            flags: 0,
            faction_group: 0x08,
            friend_group: 0x08,
            enemy_group: 0x06,
            enemies: [1, 2, 0, 0, 0, 0, 0, 0],
            friend: [14, 0, 0, 0, 0, 0, 0, 0],
        },
    ]))
}

fn make_spell_info(spell_id: i32, effect: u32, base_points: i32, misc1: i32) -> SpellInfo {
    let eff = SpellEffectInfo {
        effect_index: 0,
        effect,
        effect_base_points: base_points,
        effect_misc_value_1: misc1,
        ..Default::default()
    };
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: effect,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![eff],
    }
}

fn build_spell_store() -> Arc<SpellStore> {
    let mut store = SpellStore::new();
    for info in [
        make_spell_info(
            SPELL_SIEGE_DAMAGE_6000,
            spell_effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE,
            6_000,
            0,
        ),
        make_spell_info(
            SPELL_DEMOLISHER_BOULDER_10000,
            spell_effect_types::SPELL_EFFECT_GAMEOBJECT_DAMAGE,
            10_000,
            0,
        ),
        make_spell_info(
            SPELL_SIEGE_REPAIR_20000,
            spell_effect_types::SPELL_EFFECT_GAMEOBJECT_REPAIR,
            20_000,
            0,
        ),
        make_spell_info(
            SPELL_SET_REBUILDING_STATE,
            spell_effect_types::SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE,
            0,
            3,
        ),
        make_spell_info(
            SPELL_PLAYER_BOLT_50,
            spell_effect_types::SPELL_EFFECT_SCHOOL_DAMAGE,
            50,
            0,
        ),
    ] {
        store.insert(info.spell_id, info);
    }
    Arc::new(store)
}

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(Option<ServerOpcodes>, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(raw) = rx.try_recv() {
        out.push((WorldPacket::from_bytes(&raw).server_opcode(), raw));
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn spawn_test_player(
    canonical: &SharedCanonicalMapManager,
    registry: &Arc<PlayerRegistry>,
    spell_store: &Arc<SpellStore>,
    faction_store: &Arc<FactionTemplateStore>,
    map_id: u32,
    instance_id: u32,
    account_id: u32,
    guid_counter: i64,
    name: &str,
    faction: u32,
    pos: Position,
) -> (WorldSession, flume::Receiver<Vec<u8>>, ObjectGuid) {
    let guid = ObjectGuid::create_player(1, guid_counter);
    let mut player = Player::new(Some(guid_counter as u64), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(name);
        u.world_mut().set_map(map_id, instance_id).unwrap();
        u.world_mut().relocate(pos);
        u.set_race(if faction == 1 { 1 } else { 2 });
        u.set_class(1);
        u.set_level(80);
        u.set_faction(faction);
        u.set_max_health(20_000);
        u.set_health(20_000);
        u.set_power_index(PowerType::Mana, Some(0));
        u.set_max_power(PowerType::Mana, 10_000);
        u.set_power(PowerType::Mana, 10_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
    }
    let handle = {
        let mut g = canonical.lock().unwrap();
        let h = g
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        g.attach_player_like_cpp(h, MapKey::new(map_id, instance_id), pos)
            .unwrap();
        h
    };
    let (tx_inst, rx_inst) = flume::bounded(256);
    let (tx_realm, _rx_realm) = flume::bounded(256);
    let (cmd_tx, _cmd_rx) = flume::bounded(64);
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let mut session = WorldSession::new(
        account_id,
        name.to_string(),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".to_string(),
        pkt_rx,
        tx_inst.clone(),
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(canonical));
    session.set_player_registry(Arc::clone(registry));
    session.set_map_store(build_test_map_store());
    session.set_spell_store(Arc::clone(spell_store));
    session.set_faction_template_store(Arc::clone(faction_store));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id as u16;
        core.install_realm_send_channel_for_test(tx_realm.clone());
    }
    session.set_state(SessionState::LoggedIn);
    let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
    cat.spell_catalogs.serverside_spell_store =
        Some(Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()));
    cat.spell_catalogs.set_spell_class_options_store(Arc::new(
        wow_data::SpellClassOptionsStore::from_entries([]),
    ));

    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                name,
                account_id,
                0,
                0,
                if faction == 1 { 1 } else { 2 },
                1,
                0,
                0,
                "enUS",
                Some(handle),
            ),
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
    (session, rx_inst, guid)
}

#[allow(clippy::too_many_arguments)]
fn spawn_formation_creature(
    canonical: &SharedCanonicalMapManager,
    map_id: u32,
    instance_id: u32,
    entry: u32,
    counter: i64,
    spawn_id: u64,
    pos: Position,
    formation: CreatureFormationInfoLikeCpp,
) -> ObjectGuid {
    let guid = ObjectGuid::create_creature_like_cpp(1, map_id as u16, entry, counter);
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.set_ai_home_position(pos);
    c.set_spawn_id(spawn_id);
    c.set_formation_info_like_cpp(Some(formation));
    c.unit_mut().set_level(80);
    c.unit_mut().set_faction(14);
    c.unit_mut().set_max_health(5_000);
    c.unit_mut().set_health(5_000);
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().world_mut().object_mut().add_to_world();

    let mut guard = canonical.lock().unwrap();
    let managed = guard.find_map_mut(map_id, instance_id).unwrap();
    managed
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
        .unwrap();
    assert!(
        managed
            .map_mut()
            .register_creature_in_formation_group_like_cpp(guid)
    );
    guid
}

#[tokio::test]
async fn creature_formations_aggro_follow_mirror_and_reset_parity_p2_213() {
    let canonical = shared_map_manager();
    canonical
        .lock()
        .unwrap()
        .create_map_entry(0, 0, 0, ManagedMapKind::World);
    let registry = Arc::new(PlayerRegistry::new());
    let spell_store = build_spell_store();
    let faction_store = build_faction_store();

    let viewer_pos = Position::new(100.0, 100.0, 0.0, 0.0);
    let (mut player_sess, player_rx, player_guid) = spawn_test_player(
        &canonical,
        &registry,
        &spell_store,
        &faction_store,
        0,
        0,
        901,
        901,
        "FormationTester",
        1,
        viewer_pos,
    );

    let full_flags = FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP
        | FORMATION_FLAG_LEADER_ASSISTS_MEMBER_LIKE_CPP
        | FORMATION_FLAG_IDLE_IN_FORMATION_LIKE_CPP;
    let leader_spawn_id = 5_001;
    let leader_guid = spawn_formation_creature(
        &canonical,
        0,
        0,
        40_001,
        101,
        leader_spawn_id,
        Position::new(105.0, 100.0, 0.0, 0.0),
        CreatureFormationInfoLikeCpp {
            leader_spawn_id,
            follow_dist: 0.0,
            follow_angle_radians: 0.0,
            group_ai: full_flags,
            leader_waypoint_ids: [0, 0],
        },
    );
    let follower_a_guid = spawn_formation_creature(
        &canonical,
        0,
        0,
        40_002,
        102,
        5_002,
        Position::new(102.0, 103.0, 0.0, 0.0),
        CreatureFormationInfoLikeCpp {
            leader_spawn_id,
            follow_dist: 4.0,
            follow_angle_radians: 0.5,
            group_ai: full_flags,
            leader_waypoint_ids: [2, 5],
        },
    );
    let follower_b_guid = spawn_formation_creature(
        &canonical,
        0,
        0,
        40_003,
        103,
        5_003,
        Position::new(102.0, 97.0, 0.0, 0.0),
        CreatureFormationInfoLikeCpp {
            leader_spawn_id,
            follow_dist: 4.0,
            follow_angle_radians: -0.5,
            group_ai: full_flags,
            leader_waypoint_ids: [0, 0],
        },
    );

    // 1. Move leader along spline at waypoint 2 -> followers launch formation splines,
    // emit `SMSG_ON_MONSTER_MOVE` outside `MapManager`, and mirror angle (`2*PI - angle`)!
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        assert!(map.can_formation_leader_start_moving_like_cpp(leader_spawn_id));
        let leader = map.get_typed_creature_mut(leader_guid).unwrap();
        let wp_path = WaypointPath::new(
            77,
            vec![
                WaypointNode::new(0, 105.0, 100.0, 0.0),
                WaypointNode::new(1, 110.0, 100.0, 0.0),
                WaypointNode::new(2, 118.0, 100.0, 0.0),
            ],
        );
        let mut wp_gen = WaypointMovementGenerator::from_path(
            wp_path,
            true,
            None,
            None,
            Default::default(),
            None,
            None,
            false,
            false,
        );
        wp_gen.current_info_updates.push(WaypointCurrentInfo {
            node_id: 2,
            path_id: 77,
        });
        leader.runtime_like_cpp_mut().active_waypoint_generator = Some(wp_gen);
        let mut view = CreatureMovementLikeCpp::canonical_like_cpp(leader);
        let mut init = MoveSplineInit::new(10);
        let dst = Position::new(120.0, 100.0, 0.0, 0.0);
        init.move_to(dst);
        init.set_velocity(3.0);
        assert!(
            view.launch_move_spline_init_like_cpp(&mut init, dst)
                .is_some()
        );
    }

    let _ = drain_packets(&player_rx);
    let catalogs = CreatureTextCatalogsLikeCpp::default();
    let delivered = deliver_admitted_creature_lifecycle_talks_like_cpp(
        &empty_phases(1_200),
        &catalogs,
        &canonical,
        &registry,
        |_| None,
        |_| None,
        None,
    );
    assert!(delivered >= 2);
    let move_count = drain_packets(&player_rx)
        .iter()
        .filter(|(op, _)| *op == Some(ServerOpcodes::OnMonsterMove))
        .count();
    assert_eq!(
        move_count, 2,
        "both formation followers broadcast SMSG_ON_MONSTER_MOVE"
    );

    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let fa = map.get_typed_creature(follower_a_guid).unwrap();
        assert!(
            fa.unit()
                .has_unit_state(UNIT_STATE_FOLLOW_FORMATION_LIKE_CPP)
        );
        assert!(
            fa.unit()
                .has_unit_state(UNIT_STATE_FOLLOW_FORMATION_MOVE_LIKE_CPP)
        );
        let generator = fa.active_formation_generator_like_cpp().unwrap();
        let expected_mirrored = 2.0 * PI - (0.5 + PI);
        assert!((generator.angle() - expected_mirrored).abs() < 1e-4);
    }

    // 2. `FormationReset` on leader evade clears active formation follow on alive followers.
    let mut evade_phases = empty_phases(0);
    evade_phases
        .aggro_committed_stops
        .push(CreatureAttackStopLikeCppCommand {
            map_id: 0,
            instance_id: 0,
            attacker_guid: leader_guid,
            victim_guid: player_guid,
        });
    let _ = deliver_admitted_creature_lifecycle_talks_like_cpp(
        &evade_phases,
        &catalogs,
        &canonical,
        &registry,
        |_| None,
        |_| None,
        None,
    );
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        let fa = map.get_typed_creature(follower_a_guid).unwrap();
        assert!(fa.active_formation_generator_like_cpp().is_none());
        assert!(
            !fa.unit()
                .has_unit_state(UNIT_STATE_FOLLOW_FORMATION_LIKE_CPP)
        );
        assert_eq!(fa.ai_state(), CreatureAiState::Idle);
    }

    // 3. `CanLeaderStartMoving`: engaging follower A blocks leader movement until combat ends.
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        let fa = map.get_typed_creature_mut(follower_a_guid).unwrap();
        fa.unit_mut().set_attacking(Some(player_guid));
        fa.set_ai_state(CreatureAiState::InCombat);
        assert!(!map.can_formation_leader_start_moving_like_cpp(leader_spawn_id));
        let fa = map.get_typed_creature_mut(follower_a_guid).unwrap();
        fa.unit_mut().set_attacking(None);
        fa.ai_ownership_mut().combat_target = None;
        fa.set_ai_state(CreatureAiState::Idle);
        assert!(map.can_formation_leader_start_moving_like_cpp(leader_spawn_id));
    }

    // 4. Negative flag test: ONLY `FLAG_MEMBERS_ASSIST_LEADER` does NOT pull leader on member aggro.
    let no_assist_leader_spawn = 6_001;
    let no_assist_leader = spawn_formation_creature(
        &canonical,
        0,
        0,
        40_010,
        201,
        no_assist_leader_spawn,
        Position::new(150.0, 100.0, 0.0, 0.0),
        CreatureFormationInfoLikeCpp {
            leader_spawn_id: no_assist_leader_spawn,
            follow_dist: 0.0,
            follow_angle_radians: 0.0,
            group_ai: FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP,
            leader_waypoint_ids: [0, 0],
        },
    );
    let no_assist_member = spawn_formation_creature(
        &canonical,
        0,
        0,
        40_011,
        202,
        6_002,
        Position::new(152.0, 100.0, 0.0, 0.0),
        CreatureFormationInfoLikeCpp {
            leader_spawn_id: no_assist_leader_spawn,
            follow_dist: 3.0,
            follow_angle_radians: 0.0,
            group_ai: FORMATION_FLAG_MEMBERS_ASSIST_LEADER_LIKE_CPP,
            leader_waypoint_ids: [0, 0],
        },
    );
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        assert!(
            map.propagate_formation_aggro_like_cpp(no_assist_member, player_guid)
                .is_empty()
        );
        assert!(
            !map.get_typed_creature(no_assist_leader)
                .unwrap()
                .is_in_combat()
        );
    }

    // 5. Positive player-damage aggro propagation (`creature_damage.rs` -> `MemberEngagingTarget`).
    let item_guid_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    wow_world_application::apply_damage_from_caster_like_cpp(
        &mut player_sess,
        &item_guid_gen,
        Some(SPELL_PLAYER_BOLT_50),
        player_guid,
        leader_guid,
        50,
        ObjectGuid::EMPTY,
        0,
    )
    .await
    .expect("damage to formation leader succeeds");
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        for guid in [follower_a_guid, follower_b_guid] {
            let c = map.get_typed_creature(guid).unwrap();
            assert!(
                c.is_in_combat(),
                "follower {guid} must assist attacked leader"
            );
            assert_eq!(c.ai_ownership().combat_target, Some(player_guid));
            assert_eq!(c.ai_state(), CreatureAiState::InCombat);
        }
    }

    // 6. Reverse direction (`aggro_committed_starts` on follower pulls leader + sibling).
    {
        let mut guard = canonical.lock().unwrap();
        let map = guard.find_map_mut(0, 0).unwrap().map_mut();
        for guid in [leader_guid, follower_a_guid, follower_b_guid] {
            let c = map.get_typed_creature_mut(guid).unwrap();
            c.unit_mut().set_attacking(None);
            c.ai_ownership_mut().combat_target = None;
            c.set_ai_state(CreatureAiState::Idle);
        }
    }
    let _ = drain_packets(&player_rx);
    let mut aggro_phases = empty_phases(0);
    aggro_phases
        .aggro_committed_starts
        .push(CreatureAttackStartLikeCppCommand {
            map_id: 0,
            instance_id: 0,
            attacker_guid: follower_a_guid,
            victim_guid: player_guid,
            previous_victim_guid: None,
            packet_already_broadcast: false,
        });
    let ai_delivered = deliver_admitted_creature_lifecycle_talks_like_cpp(
        &aggro_phases,
        &catalogs,
        &canonical,
        &registry,
        |_| None,
        |_| None,
        None,
    );
    assert!(ai_delivered >= 2);
    {
        let guard = canonical.lock().unwrap();
        let map = guard.find_map(0, 0).unwrap().map();
        assert!(map.get_typed_creature(leader_guid).unwrap().is_in_combat());
        assert!(
            map.get_typed_creature(follower_b_guid)
                .unwrap()
                .is_in_combat()
        );
    }
    assert!(
        drain_packets(&player_rx)
            .iter()
            .filter(|(op, _)| *op == Some(ServerOpcodes::AiReaction))
            .count()
            >= 2
    );
}

#[tokio::test]
async fn destructible_building_siege_wmo_events_and_bg_gates_parity_p2_213() {
    let _guard = GLOBAL_DESTRUCTIBLE_TEST_LOCK.lock().unwrap();
    clear_pending_destructible_building_events_for_tests_like_cpp();
    clear_pending_game_object_game_events_for_tests_like_cpp();
    clear_pending_destructible_gates_for_tests_like_cpp();
    reset_global_outdoor_pvp_for_tests_like_cpp();

    let model_store = Arc::new(DestructibleModelDataStore::from_entries([
        DestructibleModelDataEntry {
            id: MODEL_REC_SOTA_GATE,
            state0_impact_effect_doodad_set: 0,
            state0_ambient_doodad_set: 0,
            state1_wmo: DISPLAY_STATE1_DAMAGED,
            state1_destruction_doodad_set: 0,
            state1_impact_effect_doodad_set: 0,
            state1_ambient_doodad_set: 0,
            state2_wmo: DISPLAY_STATE2_DESTROYED,
            state2_destruction_doodad_set: 0,
            state2_impact_effect_doodad_set: 0,
            state2_ambient_doodad_set: 0,
            state3_wmo: DISPLAY_STATE3_REBUILDING,
            state3_init_doodad_set: 0,
            state3_ambient_doodad_set: 0,
            eject_direction: 0,
            do_not_highlight: 0,
            state0_wmo: DISPLAY_BASE_INTACT,
            heal_effect: 0,
            heal_effect_speed: 0,
            state0_name_set: 0,
            state1_name_set: 0,
            state2_name_set: 0,
            state3_name_set: 0,
        },
    ]));
    DestructibleModelDataStore::install_global_live_store_like_cpp(Some(model_store));

    let sota_map = u32::from(BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP);
    let sota_inst = 777u32;
    let canonical = shared_map_manager();
    canonical.lock().unwrap().create_map_entry(
        sota_map,
        sota_inst,
        0,
        ManagedMapKind::Battleground,
    );
    let registry = Arc::new(PlayerRegistry::new());
    let spell_store = build_spell_store();
    let faction_store = build_faction_store();
    let handler_catalogs = SessionHandlerCatalogsLikeCpp::default();
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::default();

    let gate_pos = Position::new(1410.0, 106.0, 41.0, 0.0);
    let (mut ally_sess, ally_rx, _ally_guid) = spawn_test_player(
        &canonical,
        &registry,
        &spell_store,
        &faction_store,
        sota_map,
        sota_inst,
        801,
        801,
        "AllyDefender",
        1,
        gate_pos,
    );
    let (mut horde_sess, horde_rx, horde_guid) = spawn_test_player(
        &canonical,
        &registry,
        &spell_store,
        &faction_store,
        sota_map,
        sota_inst,
        802,
        802,
        "HordeSieger",
        2,
        gate_pos,
    );

    let gate_guid = ObjectGuid::create_gameobject_like_cpp(
        1,
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
        GO_ENTRY_SOTA_GREEN_GATE,
        55,
    );
    let mut tpl_data = [0u32; MAX_GAMEOBJECT_DATA];
    tpl_data[GAMEOBJECT_DATA_DESTRUCTIBLE_MODEL_REC] = MODEL_REC_SOTA_GATE;
    tpl_data[GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGE_EVENT] = EVENT_GATE_DAMAGE;
    tpl_data[GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGED_EVENT] = EVENT_GATE_DAMAGED;
    tpl_data[GAMEOBJECT_DATA_DESTRUCTIBLE_DESTROYED_EVENT] = EVENT_GATE_DESTROYED;
    tpl_data[GAMEOBJECT_DATA_DESTRUCTIBLE_REBUILDING_EVENT] = EVENT_GATE_REBUILDING;

    let mut gate = GameObject::try_create_from_lifecycle(GameObjectCreateLifecycleRecord {
        guid: gate_guid,
        spawn_id: 55,
        map_id: sota_map,
        instance_id: sota_inst,
        position: gate_pos,
        rotation: [0.0, 0.0, 0.0, 1.0],
        anim_progress: 0,
        go_state: GoState::Ready,
        art_kit: 0,
        dynamic: false,
        template: GameObjectTemplateLifecycleRecord {
            entry: GO_ENTRY_SOTA_GREEN_GATE,
            go_type: GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING,
            display_id: DISPLAY_BASE_INTACT,
            name: "Gate of the Green Emerald".to_string(),
            faction: 1,
            flags: 0,
            scale: 1.0,
            level: 0,
            percent_health: 0,
            custom_param: 0,
            world_effect_id: 0,
            anim_kit_id: 0,
            data: tpl_data,
        },
    })
    .expect("create destructible gate");

    assert_eq!(
        gate.destructible_health_like_cpp(),
        Some((
            DEFAULT_DESTRUCTIBLE_BUILDING_MAX_HEALTH_LIKE_CPP,
            DEFAULT_DESTRUCTIBLE_BUILDING_MAX_HEALTH_LIKE_CPP
        ))
    );
    assert_eq!(gate.go_anim_progress_like_cpp(), 255);
    assert_eq!(gate.data().percent_health, 255);
    assert_eq!(gate.parent_rotation()[0].to_bits(), MODEL_REC_SOTA_GATE);
    assert_eq!(
        gate.destructible_state_like_cpp(),
        GameObjectDestructibleStateLikeCpp::Intact
    );
    gate.set_represented_gameobject_model_like_cpp(true);
    let _ = gate.enable_represented_gameobject_collision_like_cpp(true);
    gate.clear_game_object_data_changes();

    let demo_guid =
        ObjectGuid::create_creature_like_cpp(1, BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP, 28_781, 88);
    let mut demo = Creature::new(false);
    demo.unit_mut().world_mut().object_mut().create(demo_guid);
    demo.unit_mut().world_mut().object_mut().set_entry(28_781);
    demo.unit_mut()
        .world_mut()
        .set_map(sota_map, sota_inst)
        .unwrap();
    demo.unit_mut().world_mut().relocate(gate_pos);
    demo.unit_mut().set_level(80);
    demo.unit_mut().set_faction(2);
    demo.unit_mut().set_max_health(50_000);
    demo.unit_mut().set_health(50_000);
    demo.unit_mut().set_death_state(DeathState::Alive);
    demo.set_spell(0, SPELL_DEMOLISHER_BOULDER_10000 as u32);
    demo.unit_mut().world_mut().object_mut().add_to_world();

    {
        let mut g = canonical.lock().unwrap();
        let map = g.find_map_mut(sota_map, sota_inst).unwrap().map_mut();
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(gate).unwrap())
            .unwrap();
        map.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(demo).unwrap())
            .unwrap();
        assert!(
            set_charmed_by_on_map_like_cpp(
                map,
                demo_guid,
                horde_guid,
                CharmType::Possess,
                Some(spell_store.as_ref())
            )
            .is_some()
        );
    }

    async fn cast_on_gate(
        sess: &mut WorldSession,
        item_gen: &ObjectGuidGenerator,
        spawns: &CreatureSpawnCatalogsLikeCpp,
        gate_guid: ObjectGuid,
        spell_id: i32,
    ) {
        let td = SpellTargetData {
            flags: 0x0800,
            unit: gate_guid,
            ..Default::default()
        };
        let _ = execute_spell_with_visual_and_target_data_with_metadata_and_generator_like_cpp(
            sess,
            item_gen,
            spawns,
            spell_id,
            gate_guid,
            ObjectGuid::EMPTY,
            SpellCastVisual::default(),
            td,
            SpellCastMetadata::default(),
        )
        .await;
        wow_world_application::drain_outer_post_cast_signals_like_cpp(sess).await;
    }

    // 1. Friendly Alliance player cannot damage the Alliance gate (`SpellEffects.cpp:4940-4944`).
    let _ = drain_packets(&ally_rx);
    let _ = drain_packets(&horde_rx);
    cast_on_gate(
        &mut ally_sess,
        &item_gen,
        &spawns,
        gate_guid,
        SPELL_SIEGE_DAMAGE_6000,
    )
    .await;
    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(sota_map, sota_inst)
            .unwrap()
            .map()
            .get_typed_game_object(gate_guid)
            .unwrap();
        assert_eq!(go.destructible_health_like_cpp(), Some((20_000, 20_000)));
    }
    assert!(
        !drain_packets(&ally_rx)
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::DestructibleBuildingDamage))
    );

    // 2. Hostile Horde player hits twice for 6,000 dmg -> 8,000 HP (Damaged, State1Wmo).
    cast_on_gate(
        &mut horde_sess,
        &item_gen,
        &spawns,
        gate_guid,
        SPELL_SIEGE_DAMAGE_6000,
    )
    .await;
    cast_on_gate(
        &mut horde_sess,
        &item_gen,
        &spawns,
        gate_guid,
        SPELL_SIEGE_DAMAGE_6000,
    )
    .await;
    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(sota_map, sota_inst)
            .unwrap()
            .map()
            .get_typed_game_object(gate_guid)
            .unwrap();
        assert_eq!(go.destructible_health_like_cpp(), Some((8_000, 20_000)));
        assert_eq!(go.go_anim_progress_like_cpp(), 102);
        assert_eq!(
            go.destructible_state_like_cpp(),
            GameObjectDestructibleStateLikeCpp::Damaged
        );
        assert_ne!(go.data().flags & GO_FLAG_DAMAGED_LIKE_CPP, 0);
        assert_eq!(go.data().display_id as u32, DISPLAY_STATE1_DAMAGED);
        assert_eq!(
            go.represented_gameobject_model_collision_enabled_like_cpp(),
            Some(true)
        );
    }
    let horde_pkts = drain_packets(&horde_rx);
    let dmg_pkts: Vec<&Vec<u8>> = horde_pkts
        .iter()
        .filter_map(|(op, raw)| {
            (*op == Some(ServerOpcodes::DestructibleBuildingDamage)).then_some(raw)
        })
        .collect();
    assert_eq!(dmg_pkts.len(), 2);
    {
        let mut r = WorldPacket::from_bytes(dmg_pkts[0]);
        assert_eq!(r.read_uint16().unwrap(), 0x26f9);
        assert_eq!(r.read_packed_guid().unwrap(), gate_guid);
        assert_eq!(r.read_packed_guid().unwrap(), horde_guid);
        assert_eq!(r.read_packed_guid().unwrap(), horde_guid);
        assert_eq!(r.read_int32().unwrap(), 6_000);
        assert_eq!(r.read_int32().unwrap(), SPELL_SIEGE_DAMAGE_6000);
    }
    assert!(
        drain_packets(&ally_rx)
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::UpdateObject))
    );

    // 3. Controlled Demolisher fires `CMSG_PET_CAST_SPELL` -> 0 HP (Destroyed, State2Wmo,
    // collision disabled, Owner = horde_guid, Caster = demo_guid, sEventScripts + SotA DestroyGate!).
    let mut pet_cast_pkt = WorldPacket::new_empty();
    pet_cast_pkt.write_packed_guid(&demo_guid);
    pet_cast_pkt.write_packed_guid(&ObjectGuid::EMPTY); // cast_id
    pet_cast_pkt.write_int32(0); // misc0
    pet_cast_pkt.write_int32(0); // misc1
    pet_cast_pkt.write_int32(SPELL_DEMOLISHER_BOULDER_10000);
    pet_cast_pkt.write_uint32(0); // SpellCastVisual
    pet_cast_pkt.write_float(0.0); // pitch
    pet_cast_pkt.write_float(0.0); // speed
    pet_cast_pkt.write_packed_guid(&ObjectGuid::EMPTY); // crafting_npc
    pet_cast_pkt.write_uint32(0); // currencies
    pet_cast_pkt.write_uint32(0); // reagents
    pet_cast_pkt.write_uint32(0); // removed_mods
    pet_cast_pkt.write_bits(0, 5); // send_cast_flags
    pet_cast_pkt.write_bit(false); // has_move_update
    pet_cast_pkt.write_bits(0, 2); // weight_count
    pet_cast_pkt.write_bit(false); // has_crafting_order
    pet_cast_pkt.flush_bits();
    pet_cast_pkt.write_bits(0x0800u32, 28); // TARGET_FLAG_GAMEOBJECT
    pet_cast_pkt.write_bit(false); // has_src
    pet_cast_pkt.write_bit(false); // has_dst
    pet_cast_pkt.write_bit(false); // has_orient
    pet_cast_pkt.write_bit(false); // has_mapid
    pet_cast_pkt.write_bits(0, 7); // name_len
    pet_cast_pkt.flush_bits();
    pet_cast_pkt.write_packed_guid(&gate_guid);
    pet_cast_pkt.write_packed_guid(&ObjectGuid::EMPTY);
    let pet_pkt = WorldPacket::from_bytes(pet_cast_pkt.data());
    let pet_cast_entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::PetCastSpell)
        .expect("PetCastSpell registered");
    (pet_cast_entry.handler)(&mut horde_sess, &handler_catalogs, pet_pkt).await;

    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(sota_map, sota_inst)
            .unwrap()
            .map()
            .get_typed_game_object(gate_guid)
            .unwrap();
        assert_eq!(go.destructible_health_like_cpp(), Some((0, 20_000)));
        assert_eq!(go.go_anim_progress_like_cpp(), 0);
        assert_eq!(
            go.destructible_state_like_cpp(),
            GameObjectDestructibleStateLikeCpp::Destroyed
        );
        assert_ne!(go.data().flags & GO_FLAG_DESTROYED_LIKE_CPP, 0);
        assert_eq!(go.data().state, GoState::Destroyed as i8);
        assert_eq!(go.data().display_id as u32, DISPLAY_STATE2_DESTROYED);
        assert_eq!(
            go.represented_gameobject_model_collision_enabled_like_cpp(),
            Some(false)
        );
    }
    let demo_pkts = drain_packets(&horde_rx);
    let demo_dmg = demo_pkts
        .iter()
        .find_map(|(op, raw)| {
            (*op == Some(ServerOpcodes::DestructibleBuildingDamage)).then_some(raw)
        })
        .expect("demolisher hit emits SMSG_DESTRUCTIBLE_BUILDING_DAMAGE");
    {
        let mut r = WorldPacket::from_bytes(demo_dmg);
        assert_eq!(r.read_uint16().unwrap(), 0x26f9);
        assert_eq!(r.read_packed_guid().unwrap(), gate_guid);
        assert_eq!(r.read_packed_guid().unwrap(), horde_guid);
        assert_eq!(r.read_packed_guid().unwrap(), demo_guid);
        assert_eq!(r.read_int32().unwrap(), 10_000);
        assert_eq!(r.read_int32().unwrap(), SPELL_DEMOLISHER_BOULDER_10000);
    }

    // `boss_encounter_dispatch` drains both `sEventScripts` (`PlaySound`) AND SotA `DestroyGate`!
    let event_scripts = Arc::new(EventScriptStoreLikeCpp::from_rows_like_cpp(
        vec![EventScriptStepLikeCpp {
            event_id: EVENT_GATE_DESTROYED,
            delay_secs: 0,
            command: ScriptCommandLikeCpp::PlaySound,
            datalong: 8_455,
            datalong2: 0,
            dataint: 0,
            x: 0.0,
            y: 0.0,
            z: 0.0,
            o: 0.0,
        }],
        std::iter::empty::<(u32, String)>(),
    ));
    let mut tick_catalogs = CreatureTextCatalogsLikeCpp::default();
    tick_catalogs.event_scripts = Some(event_scripts);
    tick_catalogs.post_lifecycle_hook = Some(boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    ));
    let _ = drain_packets(&horde_rx);
    let _ = deliver_admitted_creature_lifecycle_talks_like_cpp(
        &empty_phases(0),
        &tick_catalogs,
        &canonical,
        &registry,
        |_| None,
        |_| None,
        None,
    );
    assert!(
        drain_packets(&horde_rx)
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::PlaySound))
    );
    assert!(!bg_runtime_destroy_destructible_go_like_cpp(
        BG_MAP_STRAND_OF_THE_ANCIENTS_LIKE_CPP,
        sota_inst,
        GO_ENTRY_SOTA_GREEN_GATE,
        horde_guid,
    ));

    // 4. Repair (`+20_000`) restores full HP, base display, collision, and negative Damage.
    let _ = drain_packets(&horde_rx);
    cast_on_gate(
        &mut horde_sess,
        &item_gen,
        &spawns,
        gate_guid,
        SPELL_SIEGE_REPAIR_20000,
    )
    .await;
    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(sota_map, sota_inst)
            .unwrap()
            .map()
            .get_typed_game_object(gate_guid)
            .unwrap();
        assert_eq!(go.destructible_health_like_cpp(), Some((20_000, 20_000)));
        assert_eq!(go.go_anim_progress_like_cpp(), 255);
        assert_eq!(
            go.destructible_state_like_cpp(),
            GameObjectDestructibleStateLikeCpp::Intact
        );
        assert_eq!(go.data().display_id as u32, DISPLAY_BASE_INTACT);
        assert_eq!(
            go.represented_gameobject_model_collision_enabled_like_cpp(),
            Some(true)
        );
    }
    let repair_pkts = drain_packets(&horde_rx);
    let repair_dmg = repair_pkts
        .iter()
        .find_map(|(op, raw)| {
            (*op == Some(ServerOpcodes::DestructibleBuildingDamage)).then_some(raw)
        })
        .expect("repair emits SMSG_DESTRUCTIBLE_BUILDING_DAMAGE");
    {
        let mut r = WorldPacket::from_bytes(repair_dmg);
        assert_eq!(r.read_uint16().unwrap(), 0x26f9);
        let _ = r.read_packed_guid().unwrap();
        let _ = r.read_packed_guid().unwrap();
        let _ = r.read_packed_guid().unwrap();
        assert_eq!(r.read_int32().unwrap(), -20_000);
        assert_eq!(r.read_int32().unwrap(), 0);
    }

    // 5. `SPELL_EFFECT_GAMEOBJECT_SET_DESTRUCTION_STATE` (`Rebuilding = 3`) swaps to `State3Wmo`.
    let _ = drain_packets(&horde_rx);
    cast_on_gate(
        &mut horde_sess,
        &item_gen,
        &spawns,
        gate_guid,
        SPELL_SET_REBUILDING_STATE,
    )
    .await;
    {
        let g = canonical.lock().unwrap();
        let go = g
            .find_map(sota_map, sota_inst)
            .unwrap()
            .map()
            .get_typed_game_object(gate_guid)
            .unwrap();
        assert_eq!(go.data().display_id as u32, DISPLAY_STATE3_REBUILDING);
        assert_eq!(go.go_anim_progress_like_cpp(), 255);
    }
    assert!(
        !drain_packets(&horde_rx)
            .iter()
            .any(|(op, _)| *op == Some(ServerOpcodes::DestructibleBuildingDamage))
    );

    // 6. IoC Keep Gate (`195699`) and Wintergrasp Tower (`190356`) + Vault Gate (`191810`).
    assert!(bg_runtime_destroy_destructible_go_like_cpp(
        BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP,
        888,
        195_699,
        horde_guid
    ));
    assert!(!bg_runtime_destroy_destructible_go_like_cpp(
        BG_MAP_ISLE_OF_CONQUEST_LIKE_CPP,
        888,
        195_699,
        horde_guid
    ));
    with_global_outdoor_pvp_mut_like_cpp(|s| s.wintergrasp.start_battle_like_cpp());
    assert!(bg_runtime_destroy_destructible_go_like_cpp(
        WG_MAP_ID_LIKE_CPP,
        0,
        190_356,
        horde_guid
    ));
    assert!(bg_runtime_destroy_destructible_go_like_cpp(
        WG_MAP_ID_LIKE_CPP,
        0,
        191_810,
        horde_guid
    ));
    let wg_snap = global_outdoor_pvp_snapshot_like_cpp().unwrap().wintergrasp;
    assert!(wg_snap.towers_destroyed[WgTowerLikeCpp::SouthWest as usize]);
    assert!(wg_snap.vault_gate_destroyed);

    DestructibleModelDataStore::install_global_live_store_like_cpp(None);
}
