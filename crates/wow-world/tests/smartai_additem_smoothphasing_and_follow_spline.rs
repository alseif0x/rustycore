// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.138 (`L7` / `#48`) integration tests:
//! 1. `SMART_ACTION_ADD_ITEM` (`56`) end-to-end delivery through
//!    `boss_encounter_post_lifecycle_hook_like_cpp` (`Player::AddItem` full, merged-stack,
//!    partial-store, and cap-rejected paths routed on `CONNECTION_TYPE_REALM`).
//! 2. Non-creature `SmoothPhasing` visibility replacement suppression + bit-13 CREATE
//!    payload on canonical `GameObject` and `DynamicObject` entities.
//! 3. `SMART_ACTION_FOLLOW` (`29`) end-to-end `SMSG_ON_MONSTER_MOVE` launch/stop broadcast
//!    through `tick_creature_smart_scripts_like_cpp` + `deliver_creature_text_packets_like_cpp`.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_constants::{
    DeathState, InventoryResult, InventoryType, ItemBondingType, ItemClass, ServerOpcodes,
};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::{ItemRecord, ItemSparseTemplateEntry, ItemStatsStore, ItemStore};
use wow_entities::{
    Creature, DynamicObject, GameObject, GameObjectCreateLifecycleRecord,
    GameObjectTemplateLifecycleRecord, GoState, MAX_GAMEOBJECT_DATA, MapObjectRecord, Player,
    SmoothPhasingInfoLikeCpp,
};
use wow_map::MapManager;
use wow_packet::{ServerPacket, WorldPacket, packets::update::UpdateObject};
use wow_world::WorldSession;
use wow_world::session::registry::build_dispatch_table;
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
use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, SmartScriptPendingPlayerActionLikeCpp,
    deliver_creature_text_packets_like_cpp, run_admitted_creature_smart_scripts_like_cpp,
};

fn drain_packets(rx: &flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            let op = u16::from_le_bytes([bytes[0], bytes[1]]);
            out.push((op, bytes));
        }
    }
    out
}

fn spawn_player(
    manager: &Arc<Mutex<MapManager>>,
    registry: &PlayerRegistry,
    guid: ObjectGuid,
    name: &str,
    map_id: u16,
    instance_id: u32,
    pos: Position,
) -> (flume::Receiver<Vec<u8>>, flume::Receiver<Vec<u8>>) {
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
        p.set_inventory_slot_count(16);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(p).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (send_tx, send_rx) = flume::unbounded();
    let (realm_tx, realm_rx) = flume::unbounded();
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
    (send_rx, realm_rx)
}

fn sparse_entry(stackable: i32, max_count: i32) -> ItemSparseTemplateEntry {
    ItemSparseTemplateEntry {
        flags: [0; 4],
        bag_family: 0,
        start_quest_id: 0,
        stackable,
        max_count,
        lock_id: 0,
        required_reputation_rank: 0,
        sell_price: 0,
        buy_price: 0,
        vendor_stack_count: 1,
        price_variance: 1.0,
        price_random_value: 1.0,
        max_durability: 0,
        other_faction_item_id: 0,
        content_tuning_id: 0,
        player_level_to_item_level_curve_id: 0,
        limit_category: 0,
        instance_bound: 0,
        zone_bound: [0; 2],
        required_reputation_faction: 0,
        allowable_class: -1,
        required_expansion: 0,
        bonding: ItemBondingType::None as u8,
        container_slots: 0,
        inventory_type: InventoryType::NonEquip as i8,
    }
}

fn item_rec(id: u32) -> ItemRecord {
    ItemRecord {
        id,
        class_id: ItemClass::Miscellaneous as u8,
        subclass_id: 0,
        material: 0,
        inventory_type: InventoryType::NonEquip as i8,
        sheathe_type: 0,
        random_select: 0,
        random_suffix_group_id: 0,
        scaling_stat_distribution_id: 0,
        scaling_stat_value: 0,
    }
}

struct DecodedItemPushResult {
    slot_in_bag: i32,
    quantity: i32,
    quantity_in_inventory: i32,
    pushed: bool,
    created: bool,
    item_id: i32,
}

fn decode_item_push_result(raw: &[u8]) -> DecodedItemPushResult {
    let mut pkt = WorldPacket::from_bytes(&raw[2..]);
    let _player_guid = pkt.read_packed_guid().unwrap();
    let _slot = pkt.read_uint8().unwrap();
    let slot_in_bag = pkt.read_int32().unwrap();
    let _quest_log_item_id = pkt.read_int32().unwrap();
    let quantity = pkt.read_int32().unwrap();
    let quantity_in_inventory = pkt.read_int32().unwrap();
    let _dungeon_encounter_id = pkt.read_int32().unwrap();
    let _species = pkt.read_int32().unwrap();
    let _breed = pkt.read_int32().unwrap();
    let _quality = pkt.read_uint32().unwrap();
    let _pet_level = pkt.read_int32().unwrap();
    let _item_guid = pkt.read_packed_guid().unwrap();
    let pushed = pkt.read_bit().unwrap();
    let created = pkt.read_bit().unwrap();
    let _display_text = pkt.read_bits(3).unwrap();
    let _is_bonus_roll = pkt.read_bit().unwrap();
    let _is_encounter_loot = pkt.read_bit().unwrap();
    pkt.reset_bits();
    let item_id = pkt.read_int32().unwrap();
    DecodedItemPushResult {
        slot_in_bag,
        quantity,
        quantity_in_inventory,
        pushed,
        created,
        item_id,
    }
}

#[test]
fn smart_action_add_item_grants_merges_partial_stores_and_fails_on_realm_channel() {
    let map_id = 571u16;
    let instance_id = 138_001u32;
    let p_guid = ObjectGuid::create_player(1, 138_101);
    let item_stack = 60_100u32;
    let item_capped = 60_101u32;

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    let (inst_rx, realm_rx) = spawn_player(
        &manager,
        &registry,
        p_guid,
        "SmartAddItemTester",
        map_id,
        instance_id,
        Position::new(10.0, 10.0, 0.0, 0.0),
    );

    let item_store = Arc::new(ItemStore::from_records([
        item_rec(item_stack),
        item_rec(item_capped),
    ]));
    let item_stats_store = Arc::new(ItemStatsStore::from_sparse_templates([
        (item_stack, sparse_entry(10, 0)),
        (item_capped, sparse_entry(10, 3)),
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_item_stores_like_cpp(item_store, item_stats_store);
    let hook = boss_encounter_post_lifecycle_hook_like_cpp(
        BossEncounterPostLifecycleConfigLikeCpp::default(),
    );

    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    summary.pending_player_actions.extend([
        // 1. Fresh stack of 3 -> pushed=true, created=false, slot_in_bag >= 0.
        SmartScriptPendingPlayerActionLikeCpp::AddItem {
            player_guid: p_guid,
            item_id: item_stack,
            count: 3,
        },
        // 2. Merge +2 into existing stack -> quantity=2, total=5, slot_in_bag == -1.
        SmartScriptPendingPlayerActionLikeCpp::AddItem {
            player_guid: p_guid,
            item_id: item_stack,
            count: 2,
        },
        // 3. Seed 1 of capped item (max_count = 3).
        SmartScriptPendingPlayerActionLikeCpp::AddItem {
            player_guid: p_guid,
            item_id: item_capped,
            count: 1,
        },
        // 4. Request 5 of capped item -> Player::AddItem partial-stores 2 to hit cap 3!
        SmartScriptPendingPlayerActionLikeCpp::AddItem {
            player_guid: p_guid,
            item_id: item_capped,
            count: 5,
        },
        // 5. Request 1 more while at cap 3 -> SMSG_INVENTORY_CHANGE_FAILURE (ItemMaxCount).
        SmartScriptPendingPlayerActionLikeCpp::AddItem {
            player_guid: p_guid,
            item_id: item_capped,
            count: 1,
        },
    ]);

    let mut dirty = Vec::new();
    let deliveries = hook(
        &catalogs,
        &manager,
        &|| registry.creature_text_recipients(|_| None),
        &|_| None,
        None,
        0,
        Some(&summary),
        &mut dirty,
    );
    let _ = deliver_creature_text_packets_like_cpp(&deliveries, &registry);

    // Must never leak onto the instance channel.
    assert!(
        drain_packets(&inst_rx).is_empty(),
        "ItemPushResult and InventoryChangeFailure must route on CONNECTION_TYPE_REALM only"
    );

    let realm_pkts = drain_packets(&realm_rx);
    let pushes: Vec<DecodedItemPushResult> = realm_pkts
        .iter()
        .filter(|(op, _)| *op == ServerOpcodes::ItemPushResult as u16)
        .map(|(_, raw)| decode_item_push_result(raw))
        .collect();
    assert_eq!(pushes.len(), 4);

    assert_eq!(pushes[0].item_id, item_stack as i32);
    assert_eq!(pushes[0].quantity, 3);
    assert_eq!(pushes[0].quantity_in_inventory, 3);
    assert!(pushes[0].pushed && !pushes[0].created);
    assert!(pushes[0].slot_in_bag >= 0);

    assert_eq!(pushes[1].item_id, item_stack as i32);
    assert_eq!(pushes[1].quantity, 2);
    assert_eq!(pushes[1].quantity_in_inventory, 5);
    assert!(pushes[1].pushed && !pushes[1].created);
    assert_eq!(pushes[1].slot_in_bag, -1);

    assert_eq!(pushes[3].item_id, item_capped as i32);
    assert_eq!(
        pushes[3].quantity, 2,
        "partial store reports actual fitted count"
    );
    assert_eq!(pushes[3].quantity_in_inventory, 3);
    assert!(pushes[3].pushed && !pushes[3].created);
    assert_eq!(pushes[3].slot_in_bag, -1);

    let (_, fail_raw) = realm_pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::InventoryChangeFailure as u16)
        .expect("cap-reached AddItem emits SMSG_INVENTORY_CHANGE_FAILURE on realm");
    let bag_result = WorldPacket::from_bytes(&fail_raw[2..])
        .read_int32()
        .unwrap();
    assert_eq!(bag_result, InventoryResult::ItemMaxCount as i32);

    let mgr = manager.lock().unwrap();
    let player = mgr
        .find_map(u32::from(map_id), instance_id)
        .unwrap()
        .map()
        .get_typed_player(p_guid)
        .unwrap();
    let counts = player.inventory_item_counts_like_cpp();
    assert_eq!(counts.get(&item_stack).copied(), Some(5));
    assert_eq!(counts.get(&item_capped).copied(), Some(3));
}

fn make_session_for_viewer(
    manager: &Arc<Mutex<MapManager>>,
    guid: ObjectGuid,
    map_id: u16,
    pos: Position,
) -> WorldSession {
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let entry = mgr.create_world_map(u32::from(map_id), 0);
        let mut player = Player::new(Some(1), false);
        player.unit_mut().world_mut().object_mut().create(guid);
        player
            .unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), 0)
            .unwrap();
        player.unit_mut().world_mut().relocate(pos);
        player.unit_mut().world_mut().set_active(true);
        entry
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        mgr.adopt_active_player_like_cpp(guid).unwrap()
    };
    let (_pkt_tx, pkt_rx) = flume::bounded(8);
    let (send_tx, _send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        guid.counter() as u32,
        format!("Viewer{}", guid.counter()),
        0,
        2,
        2,
        54261,
        vec![],
        "enUS".into(),
        pkt_rx,
        send_tx,
        build_dispatch_table(),
    );
    session.set_canonical_map_manager(Arc::clone(manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = map_id;
    }
    session.set_state(SessionState::LoggedIn);
    session
}

#[test]
fn non_creature_smooth_phasing_hides_replaced_object_and_populates_bit13_payload() {
    let map_id = 0u16;
    let viewer_pos = Position::new(100.0, 100.0, 10.0, 0.0);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let viewer_a = ObjectGuid::create_player(1, 138_201);
    let viewer_b = ObjectGuid::create_player(1, 138_202);
    let session_a = make_session_for_viewer(&manager, viewer_a, map_id, viewer_pos);
    let session_b = make_session_for_viewer(&manager, viewer_b, map_id, viewer_pos);

    let go_orig = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 190_001, 1);
    let go_repl = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 190_002, 2);
    let dyn_orig = ObjectGuid::create_world_object(HighGuid::DynamicObject, 0, 1, 0, 0, 190_003, 3);
    let dyn_repl = ObjectGuid::create_world_object(HighGuid::DynamicObject, 0, 1, 0, 0, 190_004, 4);

    let make_go = |guid: ObjectGuid, entry: u32| {
        GameObject::try_create_from_lifecycle(GameObjectCreateLifecycleRecord {
            guid,
            map_id: u32::from(map_id),
            instance_id: 0,
            position: Position::new(105.0, 100.0, 10.0, 0.0),
            rotation: [0.0, 0.0, 0.0, 1.0],
            anim_progress: 255,
            go_state: GoState::Ready,
            art_kit: 0,
            dynamic: false,
            spawn_id: guid.counter() as u64,
            template: GameObjectTemplateLifecycleRecord {
                entry,
                name: format!("GO-{entry}"),
                go_type: 5,
                display_id: 500,
                scale: 1.0,
                faction: 0,
                flags: 0,
                data: [0; MAX_GAMEOBJECT_DATA],
                world_effect_id: 0,
                anim_kit_id: 0,
                level: 0,
                percent_health: 100,
                custom_param: 0,
            },
        })
        .unwrap()
    };

    let mut orig_go = make_go(go_orig, 190_001);
    orig_go
        .world_mut()
        .get_or_create_smooth_phasing_like_cpp()
        .set_viewer_dependent_info_like_cpp(
            viewer_a,
            SmoothPhasingInfoLikeCpp {
                replace_object: Some(go_repl),
                replace_active: true,
                stop_anim_kits: false,
                disabled: false,
            },
        );
    let mut repl_go = make_go(go_repl, 190_002);
    repl_go
        .world_mut()
        .get_or_create_smooth_phasing_like_cpp()
        .set_single_info_like_cpp(SmoothPhasingInfoLikeCpp {
            replace_object: Some(go_orig),
            replace_active: true,
            stop_anim_kits: false,
            disabled: false,
        });

    let make_dyn = |guid: ObjectGuid, entry: u32| {
        let mut d = DynamicObject::new(false);
        d.world_mut().object_mut().create(guid);
        d.world_mut().object_mut().set_entry(entry);
        d.world_mut().set_map(u32::from(map_id), 0).unwrap();
        d.world_mut()
            .relocate(Position::new(106.0, 100.0, 10.0, 0.0));
        d
    };
    let mut orig_dyn = make_dyn(dyn_orig, 190_003);
    orig_dyn
        .world_mut()
        .get_or_create_smooth_phasing_like_cpp()
        .set_viewer_dependent_info_like_cpp(
            viewer_a,
            SmoothPhasingInfoLikeCpp {
                replace_object: Some(dyn_repl),
                replace_active: true,
                stop_anim_kits: false,
                disabled: false,
            },
        );
    let mut repl_dyn = make_dyn(dyn_repl, 190_004);
    repl_dyn
        .world_mut()
        .get_or_create_smooth_phasing_like_cpp()
        .set_single_info_like_cpp(SmoothPhasingInfoLikeCpp {
            replace_object: Some(dyn_orig),
            replace_active: true,
            stop_anim_kits: false,
            disabled: false,
        });

    {
        let mut mgr = manager.lock().unwrap();
        let m = mgr.find_map_mut(u32::from(map_id), 0).unwrap().map_mut();
        m.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(orig_go).unwrap())
            .unwrap();
        m.add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(repl_go).unwrap())
            .unwrap();
        m.add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_dynamic_object(orig_dyn).unwrap(),
        )
        .unwrap();
        m.add_map_object_record_to_map_like_cpp(
            MapObjectRecord::new_dynamic_object(repl_dyn).unwrap(),
        )
        .unwrap();
    }

    // Viewer A sees repl_go (with SmoothPhasing pointing to go_orig) and NOT go_orig.
    let gos_a = wow_world_entities::visible_gameobjects_from_canonical_map_like_cpp(
        &session_a,
        map_id,
        &viewer_pos,
        90.0,
    )
    .unwrap();
    assert!(
        !gos_a.iter().any(|g| g.guid == go_orig),
        "replaced GO hidden for seer A"
    );
    let repl_go_a = gos_a
        .iter()
        .find(|g| g.guid == go_repl)
        .expect("replacing GO visible for seer A");
    assert_eq!(
        repl_go_a.smooth_phasing.and_then(|s| s.replace_object),
        Some(go_orig)
    );

    // Encoded UpdateObject carries go_orig's packed GUID inside the SmoothPhasing payload.
    let mut expected_guid = WorldPacket::new_empty();
    expected_guid.write_packed_guid(&go_orig);
    let wire_a = UpdateObject::create_world_objects(
        vec![UpdateObject::create_gameobject_block(repl_go_a.clone())],
        map_id,
    )
    .to_bytes();
    assert!(
        wire_a
            .windows(expected_guid.data().len())
            .any(|w| w == expected_guid.data()),
        "serialized GameObject create block must carry SmoothPhasing ReplaceObject GUID"
    );

    // Viewer B is NOT replaced on go_orig, so go_orig remains visible without SmoothPhasing.
    let gos_b = wow_world_entities::visible_gameobjects_from_canonical_map_like_cpp(
        &session_b,
        map_id,
        &viewer_pos,
        90.0,
    )
    .unwrap();
    let orig_go_b = gos_b
        .iter()
        .find(|g| g.guid == go_orig)
        .expect("orig GO visible for seer B");
    assert!(orig_go_b.smooth_phasing.is_none());

    // DynamicObject follows the exact same replacement + SmoothPhasing propagation.
    let dyns_a = wow_world_entities::visible_dynamic_objects_from_canonical_map_like_cpp(
        &session_a,
        map_id,
        &viewer_pos,
        90.0,
    )
    .unwrap();
    assert!(!dyns_a.iter().any(|d| d.guid == dyn_orig));
    let repl_dyn_a = dyns_a.iter().find(|d| d.guid == dyn_repl).unwrap();
    assert_eq!(
        repl_dyn_a.smooth_phasing.and_then(|s| s.replace_object),
        Some(dyn_orig)
    );

    // Disabling replacement for seer A unhides go_orig (`Object.cpp:1530-1532`).
    {
        let mut mgr = manager.lock().unwrap();
        let m = mgr.find_map_mut(u32::from(map_id), 0).unwrap().map_mut();
        m.get_typed_game_object_mut(go_orig)
            .unwrap()
            .world_mut()
            .smooth_phasing_mut_like_cpp()
            .unwrap()
            .disable_replacement_for_seer_like_cpp(viewer_a);
    }
    let gos_a_after = wow_world_entities::visible_gameobjects_from_canonical_map_like_cpp(
        &session_a,
        map_id,
        &viewer_pos,
        90.0,
    )
    .unwrap();
    assert!(gos_a_after.iter().any(|g| g.guid == go_orig));
}

#[test]
fn smart_action_follow_end_to_end_delivers_monster_move_and_stop_on_instance_channel() {
    let map_id = 0u16;
    let instance_id = 0u32;
    let npc_entry = 138_901u32;
    let npc_guid = ObjectGuid::create_creature_like_cpp(0, 0, npc_entry, 1);
    let near_guid = ObjectGuid::create_player(1, 138_301);
    let far_guid = ObjectGuid::create_player(1, 138_302);

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    let (near_inst_rx, near_realm_rx) = spawn_player(
        &manager,
        &registry,
        near_guid,
        "FollowLeader",
        map_id,
        instance_id,
        Position::new(30.0, 0.0, 0.0, 0.5),
    );
    let (far_inst_rx, _far_realm_rx) = spawn_player(
        &manager,
        &registry,
        far_guid,
        "FarBystander",
        map_id,
        instance_id,
        Position::new(500.0, 500.0, 0.0, 0.0),
    );

    {
        let mut mgr = manager.lock().unwrap();
        let map = mgr.create_world_map(u32::from(map_id), instance_id);
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(npc_guid);
        c.unit_mut().world_mut().object_mut().set_entry(npc_entry);
        c.unit_mut()
            .world_mut()
            .set_map(u32::from(map_id), instance_id)
            .unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(0.0, 0.0, 0.0, 0.0));
        c.unit_mut().set_max_health(1_000);
        c.unit_mut().set_health(1_000);
        map.map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }

    // Event 0 (UpdateOoc): start following closest player within 40 yd.
    // Event 1 (UpdateOoc after 2000ms): cancel follow via SMART_TARGET_NONE.
    let store = Arc::new(SmartScriptStore::from_rows(vec![
        SmartScriptHolder {
            entry_or_guid: i64::from(npc_entry),
            source_type: SmartScriptType::Creature,
            event_id: 0,
            link: 0,
            difficulties: Vec::new(),
            event_type: SmartEventType::UpdateOoc as u8,
            event_phase_mask: 0,
            event_chance: 100,
            event_flags: 1, // NOT_REPEATABLE
            event_params: [0, 0, 0, 0, 0],
            event_param_string: String::new(),
            action_type: SmartActionType::Follow as u8,
            action_params: [2, 0, 0, 0, 0, 0, 0],
            target_type: SmartTargetType::ClosestPlayer as u8,
            target_params: [40, 0, 0, 0],
            target_x: 0.0,
            target_y: 0.0,
            target_z: 0.0,
            target_o: 0.0,
        },
        SmartScriptHolder {
            entry_or_guid: i64::from(npc_entry),
            source_type: SmartScriptType::Creature,
            event_id: 1,
            link: 0,
            difficulties: Vec::new(),
            event_type: SmartEventType::UpdateOoc as u8,
            event_phase_mask: 0,
            event_chance: 100,
            event_flags: 1, // NOT_REPEATABLE
            event_params: [2_000, 2_000, 0, 0, 0],
            event_param_string: String::new(),
            action_type: SmartActionType::Follow as u8,
            action_params: [0; 7],
            target_type: SmartTargetType::None as u8,
            target_params: [0; 4],
            target_x: 0.0,
            target_y: 0.0,
            target_z: 0.0,
            target_o: 0.0,
        },
    ]));
    let catalogs = CreatureTextCatalogsLikeCpp::default().with_smart_scripts_like_cpp(store);
    let make_outcome = |diff_ms: u32, spawned: bool| {
        let mut out = AdmittedCreatureCombatPhasesOutcomeLikeCpp {
            admission: CreatureExecutionAdmissionLikeCpp::Admitted,
            owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
            clock_advanced_ms: 0,
            admitted_diff_ms: diff_ms,
            admitted_creatures: vec![(map_id, instance_id, npc_guid)],
            player_melee: Default::default(),
            lifecycle: Default::default(),
            movement: Default::default(),
            aggro: Default::default(),
            aggro_committed_starts: Vec::new(),
            aggro_committed_stops: Vec::new(),
            spell_phase_executed: false,
            spell: Default::default(),
            melee: Default::default(),
        };
        if spawned {
            out.lifecycle
                .spawned_guids_like_cpp
                .push((map_id, instance_id, npc_guid));
        }
        out
    };

    // Tick 1 (500ms): spawns + fires Event 0 (Follow) + launches follow spline -> MonsterMove on instance_rx.
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &make_outcome(500, true),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    let near_pkts1 = drain_packets(&near_inst_rx);
    assert_eq!(
        near_pkts1
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16)
            .count(),
        1,
        "follow launch must broadcast one SMSG_ON_MONSTER_MOVE to nearby viewer"
    );
    assert!(
        drain_packets(&near_realm_rx).is_empty(),
        "MonsterMove belongs on instance channel"
    );
    assert!(
        drain_packets(&far_inst_rx).is_empty(),
        "out-of-range bystander must not receive MonsterMove"
    );

    // Tick 2 (500ms): smoothly continues along active follow spline without re-broadcasting.
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &make_outcome(500, false),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert!(drain_packets(&near_inst_rx).is_empty());

    // Tick 3 (1500ms -> crosses 2000ms timer): Event 1 cancels follow mid-flight -> MonsterMoveStop!
    let _ = run_admitted_creature_smart_scripts_like_cpp(
        &make_outcome(1_500, false),
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    let near_pkts3 = drain_packets(&near_inst_rx);
    assert_eq!(
        near_pkts3
            .iter()
            .filter(|(op, _)| *op == ServerOpcodes::OnMonsterMove as u16)
            .count(),
        1,
        "canceling an active follow spline must broadcast MonsterMoveStop"
    );
}
