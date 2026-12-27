// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.131 integration tests:
//! 1. Remaining 3.4.3 `Map::ScriptsProcess` commands (`TeleportTo`, `KillCredit` solo & group,
//!    `RespawnGameObject` with door/min-delay guards, `CloseGossip`, and `Movement`).
//! 2. Canonical `TempSummonType` (`1..=8`) lifecycle on `Creature` via
//!    `summon_temporary_creature_with_type_like_cpp` and
//!    `tick_temporary_summons_on_maps_like_cpp`.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::object::TempSummonType;
use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::quest::{
    QUEST_ITEM_DROP_COUNT, QUEST_REWARD_CHOICES_COUNT, QUEST_REWARD_CURRENCY_COUNT,
    QUEST_REWARD_DISPLAY_SPELL_COUNT, QUEST_REWARD_ITEM_COUNT, QUEST_REWARD_REPUTATIONS_COUNT,
    QuestObjective, QuestStore, QuestTemplate,
};
use wow_data::{EventScriptStepLikeCpp, EventScriptStoreLikeCpp, ScriptCommandLikeCpp};
use wow_entities::{
    Creature, GAMEOBJECT_TYPE_CHEST, GAMEOBJECT_TYPE_DOOR, GameObject, LootState, MapObjectRecord,
    MovementGeneratorType, Player, PlayerQuestStatusRecord,
};
use wow_map::MapManager;
use wow_movement::{WaypointNode, WaypointPath};
use wow_packet::WorldPacket;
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
use wow_world_creature::{
    SmartScriptTriggeredGameEventLikeCpp, summon_temporary_creature_with_type_like_cpp,
    tick_temporary_summons_on_maps_like_cpp,
};

fn spawn_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    map_id: u16,
    instance_id: u32,
    pos: Position,
    quest_id: u32,
) {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut p = Player::new(Some(1), false);
        p.unit_mut().world_mut().object_mut().create(guid);
        p.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        p.unit_mut().world_mut().relocate(pos);
        p.unit_mut().set_death_state(DeathState::Alive);
        p.unit_mut().set_level(80);
        p.unit_mut().set_max_health(5_000);
        p.unit_mut().set_health(5_000);
        p.gameplay_state_mut().quests.insert_status_like_cpp(
            quest_id,
            PlayerQuestStatusRecord {
                quest_id,
                status: 3, // QUEST_STATUS_INCOMPLETE
                explored: false,
                accept_time_secs: 0,
                end_time_secs: 0,
                objective_counts: vec![0],
                slot: 0,
            },
        );
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (send_tx, _send_rx) = flume::unbounded();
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
            client_visible_guids_like_cpp: Default::default(),
            client_visible_transports_like_cpp: Default::default(),
            advanced_combat_logging_enabled_like_cpp: Arc::new(AtomicBool::new(false)),
            visibility_refresh_pending_like_cpp: Arc::new(AtomicBool::new(false)),
        },
        Arc::new(DurableLootMoneyPersistenceTrackerLikeCpp::default()),
    );
}

fn make_creature(
    guid: ObjectGuid,
    entry: u32,
    spawn_id: u64,
    map_id: u32,
    instance_id: u32,
    pos: Position,
) -> Creature {
    let mut c = Creature::new(false);
    c.unit_mut().world_mut().object_mut().create(guid);
    c.unit_mut().world_mut().object_mut().set_entry(entry);
    c.set_spawn_id(spawn_id);
    c.unit_mut()
        .world_mut()
        .set_map(map_id, instance_id)
        .unwrap();
    c.unit_mut().world_mut().relocate(pos);
    c.unit_mut().set_death_state(DeathState::Alive);
    c.unit_mut().set_level(80);
    c.unit_mut().set_max_health(10_000);
    c.unit_mut().set_health(10_000);
    c.set_ai_identity_runtime(entry, 14, 0, 0);
    c
}

fn make_go(
    guid: ObjectGuid,
    entry: u32,
    spawn_id: u64,
    go_type: u32,
    map_id: u32,
    instance_id: u32,
    pos: Position,
) -> GameObject {
    let mut go = GameObject::new();
    go.world_mut().object_mut().create(guid);
    go.world_mut().object_mut().set_entry(entry);
    go.set_spawn_id(spawn_id);
    go.world_mut().set_map(map_id, instance_id).unwrap();
    go.world_mut().relocate(pos);
    go.set_go_type(go_type as u8);
    go.set_spawned_by_default(false);
    go.set_respawn_delay_time(60);
    go.set_loot_state(LootState::JustDeactivated, None);
    go.set_respawn_time(0);
    assert!(!go.is_spawned_like_cpp());
    go
}

fn step(
    event_id: u32,
    command: ScriptCommandLikeCpp,
    datalong: u32,
    datalong2: u32,
    dataint: i32,
    pos: (f32, f32, f32, f32),
) -> EventScriptStepLikeCpp {
    EventScriptStepLikeCpp {
        event_id,
        delay_secs: 0,
        command,
        datalong,
        datalong2,
        dataint,
        x: pos.0,
        y: pos.1,
        z: pos.2,
        o: pos.3,
    }
}

#[test]
fn map_scripts_execute_teleport_kill_credit_respawn_go_close_gossip_and_movement() {
    clear_scheduled_event_scripts_for_tests_like_cpp();

    const MAP_ID: u16 = 571;
    const INSTANCE_ID: u32 = 131;
    const EVENT_CREATURE_OPS: u32 = 131_001;
    const EVENT_PLAYER_OPS: u32 = 131_002;
    const EVENT_MOVEMENT_WP: u32 = 131_003;
    const QUEST_ID: u32 = 131_500;
    const KILL_CREDIT_ENTRY: u32 = 131_600;
    const CHEST_SPAWN_ID: u32 = 131_701;
    const DOOR_SPAWN_ID: u32 = 131_702;
    const WP_PATH_ID: u32 = 131_801;

    let group_guid = ObjectGuid::create_global(HighGuid::Party, 0, 131);
    let p_primary = ObjectGuid::create_player(1, 131_001);
    let p_near_ally = ObjectGuid::create_player(1, 131_002);
    let p_far_ally = ObjectGuid::create_player(1, 131_003);
    let creature_guid = ObjectGuid::create_creature_like_cpp(1, MAP_ID, 131_10, 131_101);
    let chest_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, MAP_ID, 0, 5001, 131_701);
    let door_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, MAP_ID, 0, 5002, 131_702);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));

    spawn_player(
        &manager,
        &registry,
        p_primary,
        "Primary",
        MAP_ID,
        INSTANCE_ID,
        Position::new(10.0, 10.0, 0.0, 0.0),
        QUEST_ID,
    );
    spawn_player(
        &manager,
        &registry,
        p_near_ally,
        "NearAlly",
        MAP_ID,
        INSTANCE_ID,
        Position::new(30.0, 10.0, 0.0, 0.0), // 20y <= 74y
        QUEST_ID,
    );
    spawn_player(
        &manager,
        &registry,
        p_far_ally,
        "FarAlly",
        MAP_ID,
        INSTANCE_ID,
        Position::new(200.0, 10.0, 0.0, 0.0), // 190y > 74y
        QUEST_ID,
    );

    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.find_map_mut(u32::from(MAP_ID), INSTANCE_ID).unwrap();

        let creature = make_creature(
            creature_guid,
            131_10,
            131_901,
            u32::from(MAP_ID),
            INSTANCE_ID,
            Position::new(5.0, 5.0, 0.0, 0.0),
        );
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(creature).unwrap())
            .unwrap();

        let chest = make_go(
            chest_guid,
            5001,
            u64::from(CHEST_SPAWN_ID),
            GAMEOBJECT_TYPE_CHEST,
            u32::from(MAP_ID),
            INSTANCE_ID,
            Position::new(8.0, 8.0, 0.0, 0.0),
        );
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(chest).unwrap())
            .unwrap();

        let door = make_go(
            door_guid,
            5002,
            u64::from(DOOR_SPAWN_ID),
            GAMEOBJECT_TYPE_DOOR,
            u32::from(MAP_ID),
            INSTANCE_ID,
            Position::new(9.0, 9.0, 0.0, 0.0),
        );
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(door).unwrap())
            .unwrap();
    }

    let qt = QuestTemplate {
        id: QUEST_ID,
        quest_type: 2,
        quest_level: 80,
        quest_max_scaling_level: 80,
        quest_package_id: 0,
        min_level: 1,
        quest_sort_id: 0,
        quest_info_id: 0,
        suggested_group_num: 0,
        reward_next_quest: 0,
        reward_xp_difficulty: 0,
        reward_xp_multiplier: 1.0,
        reward_money_difficulty: 0,
        reward_money_multiplier: 1.0,
        reward_bonus_money: 0,
        reward_display_spell: [0; QUEST_REWARD_DISPLAY_SPELL_COUNT],
        reward_spell: 0,
        reward_honor: 0,
        reward_title_id: 0,
        reward_skill_line_id: 0,
        reward_skill_points: 0,
        reward_mail_template_id: 0,
        reward_mail_delay_secs: 0,
        reward_mail_sender_entry: 0,
        reward_faction_ids: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_values: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_overrides: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_cap_in: [0; QUEST_REWARD_REPUTATIONS_COUNT],
        reward_faction_flags: 0,
        source_item_id: 0,
        source_item_count: 0,
        source_spell_id: 0,
        limit_time_secs: 0,
        expansion: 2,
        flags: 0,
        flags_ex: 0,
        flags_ex2: 0,
        special_flags: 0,
        event_id_for_quest: 0,
        reward_items: [0; QUEST_REWARD_ITEM_COUNT],
        reward_amounts: [0; QUEST_REWARD_ITEM_COUNT],
        reward_currencies: [0; QUEST_REWARD_CURRENCY_COUNT],
        reward_currency_amounts: [0; QUEST_REWARD_CURRENCY_COUNT],
        item_drop: [0; QUEST_ITEM_DROP_COUNT],
        item_drop_quantity: [0; QUEST_ITEM_DROP_COUNT],
        log_title: "MapScript KillCredit".to_string(),
        log_description: String::new(),
        quest_description: String::new(),
        area_description: String::new(),
        quest_completion_log: String::new(),
        objectives: vec![QuestObjective {
            id: 1,
            quest_id: QUEST_ID,
            obj_type: 0, // QUEST_OBJECTIVE_MONSTER
            order: 0,
            storage_index: 0,
            object_id: KILL_CREDIT_ENTRY as i32,
            amount: 3,
            flags: 0,
            flags2: 0,
            progress_bar_weight: 0.0,
            description: String::new(),
            completion_effect: None,
        }],
        allowable_races: 0,
        allowable_classes: 0,
        max_level: 80,
        prev_quest_id: 0,
        next_quest_id: 0,
        exclusive_group: 0,
        breadcrumb_for_quest_id: 0,
        dependent_previous_quests: Vec::new(),
        dependent_breadcrumb_quests: Vec::new(),
        required_min_rep_faction: 0,
        required_min_rep_value: 0,
        required_max_rep_faction: 0,
        required_max_rep_value: 0,
        required_skill_id: 0,
        required_skill_points: 0,
        reward_choice_items: [(0, 0); QUEST_REWARD_CHOICES_COUNT],
        reward_choice_item_types: [0; QUEST_REWARD_CHOICES_COUNT],
    };
    let quest_store = QuestStore::from_template_rows_like_cpp(vec![qt]);

    let mut wp_paths = BTreeMap::new();
    wp_paths.insert(
        WP_PATH_ID,
        WaypointPath::new(WP_PATH_ID, vec![WaypointNode::new(1, 25.0, 25.0, 0.0)]),
    );

    let event_scripts = Arc::new(EventScriptStoreLikeCpp::from_rows_like_cpp(
        vec![
            // Creature TeleportTo (SF_TELEPORT_USE_CREATURE = 1) -> (42, 43, 4, 2.5).
            step(
                EVENT_CREATURE_OPS,
                ScriptCommandLikeCpp::TeleportTo,
                u32::from(MAP_ID),
                1,
                0,
                (42.0, 43.0, 4.0, 2.5),
            ),
            // KillCredit with SF_KILLCREDIT_REWARD_GROUP = 1 -> credits primary + near ally, NOT far ally.
            step(
                EVENT_CREATURE_OPS,
                ScriptCommandLikeCpp::KillCredit,
                KILL_CREDIT_ENTRY,
                1,
                0,
                (0.0, 0.0, 0.0, 0.0),
            ),
            // RespawnGameObject: chest with datalong2=2 clamps to min 5s; door must be rejected!
            step(
                EVENT_CREATURE_OPS,
                ScriptCommandLikeCpp::RespawnGameObject,
                CHEST_SPAWN_ID,
                2,
                0,
                (0.0, 0.0, 0.0, 0.0),
            ),
            step(
                EVENT_CREATURE_OPS,
                ScriptCommandLikeCpp::RespawnGameObject,
                DOOR_SPAWN_ID,
                30,
                0,
                (0.0, 0.0, 0.0, 0.0),
            ),
            // Movement: RANDOM_MOTION_TYPE (1) with radius 12 on source creature.
            step(
                EVENT_CREATURE_OPS,
                ScriptCommandLikeCpp::Movement,
                1,
                12,
                0,
                (0.0, 0.0, 0.0, 0.0),
            ),
            // Player TeleportTo (same map) + CloseGossip (source must be player).
            step(
                EVENT_PLAYER_OPS,
                ScriptCommandLikeCpp::TeleportTo,
                u32::from(MAP_ID),
                0,
                0,
                (77.0, 88.0, 3.0, 1.5),
            ),
            step(
                EVENT_PLAYER_OPS,
                ScriptCommandLikeCpp::CloseGossip,
                0,
                0,
                0,
                (0.0, 0.0, 0.0, 0.0),
            ),
            // Movement: WAYPOINT_MOTION_TYPE (2) loading WP_PATH_ID.
            step(
                EVENT_MOVEMENT_WP,
                ScriptCommandLikeCpp::Movement,
                2,
                0,
                WP_PATH_ID as i32,
                (0.0, 0.0, 0.0, 0.0),
            ),
        ],
        BTreeMap::new(),
    ));

    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_event_scripts_like_cpp(event_scripts)
        .with_quest_store_like_cpp(Arc::new(quest_store))
        .with_waypoint_paths_like_cpp(Arc::new(wp_paths));

    let recipients = registry.creature_text_recipients(&|_| Some(group_guid));
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(Default::default());
    let mut dirty_maps = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    summary
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id: MAP_ID,
            instance_id: INSTANCE_ID,
            event_id: EVENT_CREATURE_OPS,
            source_guid: Some(creature_guid),
            target_guid: Some(p_primary),
        });
    summary
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id: MAP_ID,
            instance_id: INSTANCE_ID,
            event_id: EVENT_PLAYER_OPS,
            source_guid: Some(p_primary),
            target_guid: None,
        });

    let deliveries = hook(
        &catalogs,
        &manager,
        &|| recipients.clone(),
        &|_| None,
        None,
        0,
        Some(&summary),
        &mut dirty_maps,
    );

    assert!(dirty_maps.contains(&(MAP_ID, INSTANCE_ID)));

    let mut credited_guids = Vec::new();
    let mut gossip_closed_guids = Vec::new();
    for d in &deliveries {
        let opcode = u16::from_le_bytes([d.packet_bytes[0], d.packet_bytes[1]]);
        if opcode == ServerOpcodes::QuestUpdateAddCredit as u16 {
            let mut pkt = WorldPacket::from_bytes(&d.packet_bytes[2..]);
            let _victim = pkt.read_packed_guid().unwrap();
            let qid = pkt.read_uint32().unwrap();
            let oid = pkt.read_int32().unwrap();
            let cnt = pkt.read_uint16().unwrap();
            let req = pkt.read_uint16().unwrap();
            assert_eq!(
                (qid, oid, cnt, req),
                (QUEST_ID, KILL_CREDIT_ENTRY as i32, 1, 3)
            );
            credited_guids.push(d.recipient_guid);
        } else if opcode == ServerOpcodes::GossipComplete as u16 {
            gossip_closed_guids.push(d.recipient_guid);
        }
    }
    assert_eq!(credited_guids, vec![p_primary, p_near_ally]);
    assert_eq!(gossip_closed_guids, vec![p_primary]);

    {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(u32::from(MAP_ID), INSTANCE_ID).unwrap().map();

        let c = map.get_typed_creature(creature_guid).unwrap();
        assert!((c.position().x - 42.0).abs() < 1e-4 && (c.position().y - 43.0).abs() < 1e-4);
        assert!((c.position().orientation - 2.5).abs() < 1e-4);
        assert_eq!(c.default_movement_type(), MovementGeneratorType::Random);
        assert!((c.ai_ownership().wander_radius - 12.0).abs() < 1e-4);

        let p1 = map.get_typed_player(p_primary).unwrap();
        let p1_pos = p1.unit().world().position();
        assert!((p1_pos.x - 77.0).abs() < 1e-4 && (p1_pos.y - 88.0).abs() < 1e-4);
        assert_eq!(
            p1.gameplay_state()
                .quests
                .objective_counts_by_quest_like_cpp()
                .iter()
                .find(|(q, _)| *q == QUEST_ID)
                .map(|(_, v)| v.as_slice()),
            Some([1].as_slice())
        );
        let p2 = map.get_typed_player(p_near_ally).unwrap();
        assert_eq!(
            p2.gameplay_state()
                .quests
                .objective_counts_by_quest_like_cpp()
                .iter()
                .find(|(q, _)| *q == QUEST_ID)
                .map(|(_, v)| v.as_slice()),
            Some([1].as_slice())
        );
        let p3 = map.get_typed_player(p_far_ally).unwrap();
        assert_eq!(
            p3.gameplay_state()
                .quests
                .status_like_cpp(QUEST_ID)
                .map(|r| r.objective_counts.as_slice()),
            Some([0].as_slice())
        );

        let chest = map.get_typed_game_object(chest_guid).unwrap();
        assert_eq!(chest.loot_state(), LootState::Ready);
        assert_eq!(chest.respawn_delay_time(), 5);
        assert!(chest.is_spawned_like_cpp());

        let door = map.get_typed_game_object(door_guid).unwrap();
        assert!(
            !door.is_spawned_like_cpp(),
            "DOOR must be rejected by RespawnGameObject"
        );
    }

    // Trigger Movement(WAYPOINT_MOTION_TYPE = 2) -> switches creature onto WP_PATH_ID.
    let mut wp_summary = SmartScriptTickSummaryLikeCpp::default();
    wp_summary
        .triggered_game_events
        .push(SmartScriptTriggeredGameEventLikeCpp {
            map_id: MAP_ID,
            instance_id: INSTANCE_ID,
            event_id: EVENT_MOVEMENT_WP,
            source_guid: Some(creature_guid),
            target_guid: None,
        });
    let _ = hook(
        &catalogs,
        &manager,
        &|| recipients.clone(),
        &|_| None,
        None,
        0,
        Some(&wp_summary),
        &mut dirty_maps,
    );
    {
        let mgr = manager.lock().unwrap();
        let map = mgr.find_map(u32::from(MAP_ID), INSTANCE_ID).unwrap().map();
        let c = map.get_typed_creature(creature_guid).unwrap();
        assert_eq!(c.default_movement_type(), MovementGeneratorType::Waypoint);
        assert_eq!(c.waypoint_path_id_like_cpp(), WP_PATH_ID);
    }
}

#[test]
fn temp_summon_types_1_through_8_despawn_matching_cpp_update_rules() {
    const MAP_ID: u16 = 0;
    const INSTANCE_ID: u32 = 131_9;

    let summoner_guid = ObjectGuid::create_creature_like_cpp(1, MAP_ID, 131_90, 131_900);
    let victim_guid = ObjectGuid::create_player(1, 131_999);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let guids: [ObjectGuid; 8] = {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(MAP_ID), INSTANCE_ID);
        let summoner = make_creature(
            summoner_guid,
            131_90,
            131_990,
            u32::from(MAP_ID),
            INSTANCE_ID,
            Position::new(0.0, 0.0, 0.0, 0.0),
        );
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(summoner).unwrap())
            .unwrap();

        let types = [
            (TempSummonType::TimedOrDeadDespawn, 2_000, true), // 1: resets in combat
            (TempSummonType::TimedOrCorpseDespawn, 5_000, false), // 2: immediate on corpse
            (TempSummonType::TimedDespawn, 2_000, true),       // 3: despawns even in combat
            (TempSummonType::TimedDespawnOutOfCombat, 2_000, true), // 4: resets in combat, OOC despawn
            (TempSummonType::CorpseDespawn, 0, false),              // 5: immediate on corpse
            (TempSummonType::CorpseTimedDespawn, 2_000, false),     // 6: ticks only while corpse
            (TempSummonType::DeadDespawn, 0, false), // 7: survives corpse, despawns Dead
            (TempSummonType::ManualDespawn, 2_000, false), // 8: ignores timer, despawns Dead
        ];
        let mut out = [ObjectGuid::EMPTY; 8];
        for (i, (st, dur, in_combat)) in types.into_iter().enumerate() {
            let g = summon_temporary_creature_with_type_like_cpp(
                &mut mgr,
                MAP_ID,
                INSTANCE_ID,
                summoner_guid,
                131_91 + i as u32,
                None,
                st,
                dur,
                in_combat,
                in_combat.then_some(victim_guid),
                None,
            )
            .expect("summon must succeed");
            out[i] = g;
        }
        out
    };

    let exists = |guid: ObjectGuid| {
        let mgr = manager.lock().unwrap();
        mgr.find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map()
            .get_typed_creature(guid)
            .is_some()
    };

    // Tick 1: 2_500ms while types 1, 3, 4 are in combat -> ONLY type 3 despawns.
    let mut dirty = Vec::new();
    let removed_1 = tick_temporary_summons_on_maps_like_cpp(&manager, 2_500, &mut dirty);
    assert_eq!(removed_1.len(), 1);
    assert_eq!(removed_1[0].2, guids[2]);
    assert!(dirty.contains(&(MAP_ID, INSTANCE_ID)));
    assert!(!exists(guids[2]));
    for idx in [0, 1, 3, 4, 5, 6, 7] {
        assert!(exists(guids[idx]), "type {} should survive tick 1", idx + 1);
    }

    // Drop combat on types 1 & 4; set types 2, 5, 6, 7 to `DeathState::Corpse`.
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr
            .find_map_mut(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map_mut();
        for idx in [0, 3] {
            let _ = map.with_creature_mut_like_cpp(guids[idx], |c| c.combat_stop());
        }
        for idx in [1, 4, 5, 6] {
            let _ = map.with_creature_mut_like_cpp(guids[idx], |c| {
                c.unit_mut().set_health(0);
                c.unit_mut().set_death_state(DeathState::Corpse);
            });
        }
    }

    // Tick 2: 1_000ms -> types 2 and 5 despawn immediately; types 1, 4, 6 have 1_000ms left.
    let removed_2 = tick_temporary_summons_on_maps_like_cpp(&manager, 1_000, &mut dirty);
    let removed_2_guids: Vec<ObjectGuid> = removed_2.iter().map(|r| r.2).collect();
    assert_eq!(removed_2_guids.len(), 2);
    assert!(removed_2_guids.contains(&guids[1]) && removed_2_guids.contains(&guids[4]));
    assert!(
        exists(guids[0])
            && exists(guids[3])
            && exists(guids[5])
            && exists(guids[6])
            && exists(guids[7])
    );

    // Tick 3: 1_500ms -> types 1, 4, and 6 despawn; types 7 and 8 survive.
    let removed_3 = tick_temporary_summons_on_maps_like_cpp(&manager, 1_500, &mut dirty);
    let removed_3_guids: Vec<ObjectGuid> = removed_3.iter().map(|r| r.2).collect();
    assert_eq!(removed_3_guids.len(), 3);
    assert!(
        removed_3_guids.contains(&guids[0])
            && removed_3_guids.contains(&guids[3])
            && removed_3_guids.contains(&guids[5])
    );
    assert!(!exists(guids[0]) && !exists(guids[3]) && !exists(guids[5]));
    assert!(exists(guids[6]), "type 7 DeadDespawn must survive Corpse");
    assert!(
        exists(guids[7]),
        "type 8 ManualDespawn must survive elapsed timer"
    );

    // Tick 4: transition types 7 & 8 to `DeathState::Dead` -> C++ top guard unsummons both.
    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr
            .find_map_mut(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map_mut();
        for idx in [6, 7] {
            let _ = map.with_creature_mut_like_cpp(guids[idx], |c| {
                c.unit_mut().set_death_state(DeathState::Dead);
            });
        }
    }
    let removed_4 = tick_temporary_summons_on_maps_like_cpp(&manager, 50, &mut dirty);
    assert_eq!(removed_4.len(), 2);
    assert!(!exists(guids[6]) && !exists(guids[7]));
}
