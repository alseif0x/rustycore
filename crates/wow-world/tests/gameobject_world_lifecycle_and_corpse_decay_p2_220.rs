// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wave P2.220 integration tests:
//! 1. Canonical non-trap `GameObject::Update` world lifecycle (`GameObject.cpp:1215-1695`,
//!    `2296-2320`, `1766-1772`):
//!    - `GAMEOBJECT_TYPE_DOOR` / `BUTTON` activation + timed auto-reset (`UpdateObject` VALUES).
//!    - `GAMEOBJECT_TYPE_CHEST` non-consumable restock (full & partial loot) + consumable
//!      despawn (`CONNECTION_TYPE_REALM` `SMSG_GAME_OBJECT_DESPAWN` `0x25C5`, phase-filtered)
//!      and compatibility-mode respawn.
//!    - `GAMEOBJECT_TYPE_GOOBER` cooldown expiry, `GO_FLAG_IN_USE` clear, delayed
//!      `m_unique_users` spell cast (`SpellGo` + `AuraUpdate`), `GoState::Ready` reset,
//!      and `GO_FLAG_NODESPAWN` preservation.
//!    - `GAMEOBJECT_TYPE_FISHING_HOLE` `MaxOpens` roll on create & respawn, `SPELLCASTER`
//!      `GetCharges()` expiry, and `m_despawnDelay` countdown.
//! 2. `Map::RemoveOldCorpses` & 20-minute `WUPDATE_CORPSES` periodic maintenance sweep:
//!    - `> 3d` corpse -> `CorpseType::Bones` + async DB delete outside `MapManager` lock.
//!    - `> 60m` expired bones removal, fresh corpse/bones preservation, and `Death.Bones.*`
//!      world vs BG config gating.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use wow_constants::{DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::spell_effect_types as et;
use wow_data::{SpellDurationEntry, SpellDurationStore, SpellEffectInfo, SpellInfo};
use wow_entities::{
    CORPSE_BONES_EXPIRE_SECS, CORPSE_RESURRECTABLE_EXPIRE_SECS, Corpse, CorpseType,
    FishingHoleUseSource, GAMEOBJECT_DATA_CHEST_LOOT, GAMEOBJECT_DATA_FISHING_HOLE_MAX_RESTOCK,
    GAMEOBJECT_DATA_FISHING_HOLE_MIN_RESTOCK, GAMEOBJECT_TYPE_CHEST, GAMEOBJECT_TYPE_DOOR,
    GAMEOBJECT_TYPE_FISHING_HOLE, GAMEOBJECT_TYPE_GOOBER, GAMEOBJECT_TYPE_SPELLCASTER,
    GO_FLAG_IN_USE, GO_FLAG_NODESPAWN, GameObject, GameObjectCreateLifecycleRecord,
    GameObjectLootSource, GameObjectTemplateLifecycleRecord, GoState, GooberUseSource, LootState,
    MAX_GAMEOBJECT_DATA, MapObjectRecord, PhaseShift, Player,
};
use wow_map::{CORPSE_FLAG_BONES_LIKE_CPP, CORPSE_UPDATE_INTERVAL_SECS_LIKE_CPP, MapKey};
use wow_persistence::{
    CorpsePersistenceMutationOutcomeLikeCpp, CorpseSaveRequestLikeCpp, MapCorpseLoadOutcomeLikeCpp,
    MapCorpseLoadRequestLikeCpp, MapCorpsePersistencePortLikeCpp, PersistenceFutureLikeCpp,
};
use wow_world::{CorpseDecayScheduleLikeCpp, run_periodic_corpse_decay_across_maps_like_cpp};
use wow_world_core::loot_persistence::DurableLootMoneyPersistenceTrackerLikeCpp;
use wow_world_core::session::directory::{
    PlayerDirectoryIdentityLikeCpp, PlayerDirectoryPlacementLikeCpp, PlayerRegistry,
    PlayerSessionRegistrationLikeCpp, detached_session_phase_rail_like_cpp,
};
use wow_world_core::session::mailbox::DurableCreatureRuntimeCommandsLikeCpp;
use wow_world_creature::{
    CreatureTextCatalogsLikeCpp, tick_live_gameobjects_on_maps_at_clock_like_cpp,
};
use wow_world_test_support::map_objects::shared_map_manager;

const MAP_ID: u16 = 0;
const INSTANCE_ID: u32 = 0;
const BASE_UNIX: i64 = 1_770_000_000;
const BASE_MS: i64 = 100_000;
const GOOBER_BUFF_SPELL_ID: u32 = 45_678;

struct TestViewer {
    guid: ObjectGuid,
    instance_rx: flume::Receiver<Vec<u8>>,
    realm_rx: flume::Receiver<Vec<u8>>,
    _cmd_rx: flume::Receiver<wow_world_core::session::mailbox::SessionCommand>,
}

fn drain_opcodes(rx: &mut flume::Receiver<Vec<u8>>) -> Vec<(u16, Vec<u8>)> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            let opcode = u16::from_le_bytes([bytes[0], bytes[1]]);
            out.push((opcode, bytes));
        }
    }
    out
}

fn spawn_test_player(
    manager: &wow_world_core::session::SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    low: u64,
    pos: Position,
    phase: Option<u32>,
) -> TestViewer {
    let guid = ObjectGuid::create_player(1, low as i64);
    let (instance_tx, instance_rx) = flume::bounded(256);
    let (realm_tx, realm_rx) = flume::bounded(256);
    let (cmd_tx, cmd_rx) = flume::bounded(64);
    let mut player = Player::new(Some(low), false);
    {
        let u = player.unit_mut();
        u.world_mut().object_mut().create(guid);
        u.world_mut().set_name(format!("Tester{low}"));
        u.world_mut()
            .set_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap();
        u.world_mut().relocate(pos);
        u.set_race(1);
        u.set_class(1);
        u.set_level(80);
        u.set_faction(1);
        u.set_max_health(5_000);
        u.set_health(5_000);
        u.set_death_state(DeathState::Alive);
        u.world_mut().object_mut().add_to_world();
        if let Some(phase_id) = phase {
            u.world_mut().phase_shift_mut().add_phase_like_cpp(
                phase_id,
                wow_constants::phasing::PhaseFlags::empty(),
                1,
            );
        }
    }
    let handle = {
        let mut guard = manager.lock().unwrap();
        let h = guard
            .install_detached_player_like_cpp(Box::new(player))
            .unwrap();
        guard
            .attach_player_like_cpp(h, MapKey::new(u32::from(MAP_ID), INSTANCE_ID), pos)
            .unwrap();
        let managed = guard
            .find_map_mut(u32::from(MAP_ID), INSTANCE_ID)
            .expect("map created by attach");
        let cell = wow_map::Cell::from_world(pos.x, pos.y);
        managed.map_mut().ensure_grid_loaded(&cell);
        h
    };
    registry.register_or_replace(
        guid,
        PlayerSessionRegistrationLikeCpp {
            identity: PlayerDirectoryIdentityLikeCpp::new_with_bnet(
                &format!("Tester{low}"),
                low as u32,
                0,
                0,
                1,
                1,
                0,
                2,
                "enUS",
                Some(handle),
            ),
            placement: PlayerDirectoryPlacementLikeCpp {
                map_id: MAP_ID,
                instance_id: INSTANCE_ID,
                position: pos,
                is_in_world: true,
                level: 80,
                is_alive: true,
            },
            active_loot_rolls: Vec::new(),
            send_tx: instance_tx,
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
    TestViewer {
        guid,
        instance_rx,
        realm_rx,
        _cmd_rx: cmd_rx,
    }
}

fn make_go(
    low: u64,
    entry: u32,
    go_type: u32,
    data: [u32; MAX_GAMEOBJECT_DATA],
    pos: Position,
    go_state: GoState,
    flags: u32,
    respawn_compat: bool,
    respawn_delay_secs: u32,
) -> (ObjectGuid, GameObject) {
    let guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, MAP_ID, 0, entry, low as i64);
    let mut go = GameObject::try_create_from_lifecycle(GameObjectCreateLifecycleRecord {
        guid,
        spawn_id: low,
        map_id: u32::from(MAP_ID),
        instance_id: INSTANCE_ID,
        position: pos,
        rotation: [0.0, 0.0, 0.0, 1.0],
        go_state,
        art_kit: 0,
        anim_progress: 255,
        dynamic: !respawn_compat,
        template: GameObjectTemplateLifecycleRecord {
            entry,
            name: format!("TestGO-{entry}"),
            go_type,
            display_id: 100,
            scale: 1.0,
            faction: 0,
            flags,
            level: 0,
            percent_health: 100,
            custom_param: 0,
            world_effect_id: 0,
            anim_kit_id: 0,
            data,
        },
    })
    .unwrap();
    go.set_loot_state(LootState::Ready, None);
    go.set_respawn_delay_time(respawn_delay_secs);
    go.set_spawned_by_default(true);
    go.clear_game_object_data_changes();
    (guid, go)
}

fn add_go_to_map(manager: &wow_world_core::session::SharedCanonicalMapManager, go: GameObject) {
    let mut guard = manager.lock().unwrap();
    let managed = guard
        .find_map_mut(u32::from(MAP_ID), INSTANCE_ID)
        .expect("map exists");
    managed
        .map_mut()
        .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
        .unwrap();
}

fn build_catalogs_with_goober_spell() -> CreatureTextCatalogsLikeCpp {
    let mut base =
        wow_world_test_support::spell_catalog::canonical_spell_store([(GOOBER_BUFF_SPELL_ID, 0u8)]);
    base.insert(
        GOOBER_BUFF_SPELL_ID as i32,
        SpellInfo {
            spell_id: GOOBER_BUFF_SPELL_ID as i32,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: et::SPELL_EFFECT_APPLY_AURA,
            effect_base_points: 10,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(4),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![SpellEffectInfo {
                effect_index: 0,
                effect: et::SPELL_EFFECT_APPLY_AURA,
                effect_aura: 4,
                effect_base_points: 10,
                ..Default::default()
            }],
        },
    );
    let spell_store = Arc::new(base);
    let dur_store = Arc::new(SpellDurationStore::from_entries([SpellDurationEntry {
        id: 1,
        duration: 15_000,
        duration_per_level: 0,
        max_duration: 15_000,
    }]));
    let mut catalogs = CreatureTextCatalogsLikeCpp::default();
    catalogs.spell_store = Some(spell_store);
    catalogs.spell_duration_store = Some(dur_store);
    catalogs
}

/// Serialize tests in this binary that drain the process-global corpse-decay dirty map queue
/// (`wow_map::take_pending_corpse_decay_dirty_maps_like_cpp`) so parallel test execution
/// never steals dirty map keys queued by `periodic_remove_old_corpses_*`.
static CORPSE_DECAY_DIRTY_QUEUE_TEST_LOCK: tokio::sync::Mutex<()> =
    tokio::sync::Mutex::const_new(());

#[tokio::test]
async fn canonical_non_trap_gameobject_world_lifecycle_covers_door_chest_goober_fishing_hole_charges_and_despawn_delay()
 {
    let _queue_lock = CORPSE_DECAY_DIRTY_QUEUE_TEST_LOCK.lock().await;
    let manager = shared_map_manager();
    manager
        .lock()
        .unwrap()
        .create_world_map(u32::from(MAP_ID), INSTANCE_ID);
    let registry = PlayerRegistry::new();
    let origin = Position::new(100.0, 100.0, 10.0, 0.0);
    let mut viewer = spawn_test_player(&manager, &registry, 101, origin, None);
    let mut other_phase = spawn_test_player(&manager, &registry, 102, origin, Some(777));
    let catalogs = build_catalogs_with_goober_spell();

    // 1. DOOR: use_door_or_button -> stays active before cooldown -> auto-resets at cooldown + VALUES update.
    let mut door_data = [0u32; MAX_GAMEOBJECT_DATA];
    door_data[2] = 5_000; // autoClose = 5000ms
    let (door_guid, mut door) = make_go(
        1,
        50_001,
        GAMEOBJECT_TYPE_DOOR,
        door_data,
        origin,
        GoState::Ready,
        0,
        false,
        0,
    );
    assert!(door.use_door_or_button_like_cpp(5_000, false, Some(viewer.guid), BASE_MS));
    assert_eq!(door.data().state, GoState::Active as i8);
    assert_ne!(door.data().flags & GO_FLAG_IN_USE, 0);
    assert_eq!(door.loot_state(), LootState::Activated);
    door.clear_game_object_data_changes();
    add_go_to_map(&manager, door);

    let mut dirty = Vec::new();
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        1_000,
        Some(BASE_MS + 3_000),
        Some(BASE_UNIX),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let go = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map()
            .get_typed_game_object(door_guid)
            .unwrap();
        assert_eq!(
            go.data().state,
            GoState::Active as i8,
            "door must stay open before auto-close"
        );
        assert_eq!(go.loot_state(), LootState::Activated);
    }

    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        1_000,
        Some(BASE_MS + 5_000),
        Some(BASE_UNIX),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let go = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map()
            .get_typed_game_object(door_guid)
            .unwrap();
        assert_eq!(
            go.data().state,
            GoState::Ready as i8,
            "door must auto-close back to Ready"
        );
        assert_eq!(go.data().flags & GO_FLAG_IN_USE, 0);
        assert_eq!(go.loot_state(), LootState::JustDeactivated);
    }
    let inst_pkts = drain_opcodes(&mut viewer.instance_rx);
    assert!(
        inst_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16),
        "door reset must broadcast UpdateObject VALUES to nearby viewer"
    );
    assert!(
        drain_opcodes(&mut other_phase.instance_rx).is_empty(),
        "out-of-phase viewer must not receive door VALUES update"
    );

    // 2. Non-consumable CHEST: full loot restock (JustDeactivated -> NotReady -> Ready) & partial loot restock.
    let mut nc_chest_data = [0u32; MAX_GAMEOBJECT_DATA];
    nc_chest_data[GAMEOBJECT_DATA_CHEST_LOOT] = 9001;
    nc_chest_data[2] = 30; // chestRestockTime
    nc_chest_data[3] = 0; // consumable = false
    let (nc_chest_guid, mut nc_chest) = make_go(
        2,
        50_002,
        GAMEOBJECT_TYPE_CHEST,
        nc_chest_data,
        origin,
        GoState::Ready,
        0,
        false,
        300,
    );
    nc_chest.set_represented_chest_loot_source_like_cpp(Some(GameObjectLootSource {
        loot_id: 9001,
        chest_restock_time_secs: 30,
        chest_consumable: false,
        ..GameObjectLootSource::default()
    }));
    nc_chest.set_loot_state(LootState::JustDeactivated, None);
    add_go_to_map(&manager, nc_chest);

    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        500,
        Some(BASE_MS + 6_000),
        Some(BASE_UNIX),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let go = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map()
            .get_typed_game_object(nc_chest_guid)
            .unwrap();
        assert_eq!(go.loot_state(), LootState::NotReady);
        assert_eq!(go.restock_time(), BASE_UNIX + 30);
    }
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        500,
        Some(BASE_MS + 7_000),
        Some(BASE_UNIX + 15),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let go = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map()
            .get_typed_game_object(nc_chest_guid)
            .unwrap();
        assert_eq!(
            go.loot_state(),
            LootState::NotReady,
            "chest must stay NotReady before restock"
        );
    }
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        500,
        Some(BASE_MS + 8_000),
        Some(BASE_UNIX + 30),
        &mut dirty,
    );
    {
        let mut guard = manager.lock().unwrap();
        let go = guard
            .find_map_mut(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map_mut()
            .get_typed_game_object_mut(nc_chest_guid)
            .unwrap();
        assert_eq!(
            go.loot_state(),
            LootState::Ready,
            "chest must restock to Ready at deadline"
        );
        assert_eq!(go.restock_time(), 0);
        // Simulate partial loot (`GO_ACTIVATED` + `m_restockTime` armed).
        go.set_loot_state(LootState::Activated, Some(viewer.guid));
        go.set_restock_time_like_cpp(BASE_UNIX + 60);
    }
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        500,
        Some(BASE_MS + 9_000),
        Some(BASE_UNIX + 60),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let go = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map()
            .get_typed_game_object(nc_chest_guid)
            .unwrap();
        assert_eq!(
            go.loot_state(),
            LootState::Ready,
            "partially looted non-consumable chest must restock"
        );
        assert_eq!(go.restock_time(), 0);
    }

    // 3. Consumable CHEST (compatibility mode): despawn emits `SMSG_GAME_OBJECT_DESPAWN` on REALM,
    //    hides object until respawn_time, then respawns back in-world.
    let mut c_chest_data = [0u32; MAX_GAMEOBJECT_DATA];
    c_chest_data[GAMEOBJECT_DATA_CHEST_LOOT] = 9002;
    c_chest_data[3] = 1; // consumable = true
    let (c_chest_guid, mut c_chest) = make_go(
        3,
        50_003,
        GAMEOBJECT_TYPE_CHEST,
        c_chest_data,
        origin,
        GoState::Ready,
        0,
        true,
        60,
    );
    c_chest.set_loot_state(LootState::JustDeactivated, None);
    add_go_to_map(&manager, c_chest);
    let _ = drain_opcodes(&mut viewer.realm_rx);
    let _ = drain_opcodes(&mut other_phase.realm_rx);

    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        500,
        Some(BASE_MS + 10_000),
        Some(BASE_UNIX + 100),
        &mut dirty,
    );
    let realm_pkts = drain_opcodes(&mut viewer.realm_rx);
    assert!(
        realm_pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::GameObjectDespawn as u16),
        "consumable chest despawn must send SMSG_GAME_OBJECT_DESPAWN on REALM"
    );
    assert!(
        drain_opcodes(&mut other_phase.realm_rx).is_empty(),
        "out-of-phase viewer must not receive SMSG_GAME_OBJECT_DESPAWN"
    );
    {
        let guard = manager.lock().unwrap();
        let go = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map()
            .get_typed_game_object(c_chest_guid)
            .unwrap();
        assert!(
            !go.world().object().is_in_world(),
            "despawned compat GO must be hidden"
        );
        assert_eq!(go.respawn_time(), BASE_UNIX + 160);
    }
    // Tick at respawn deadline: compat GO transitions NotReady->Ready and respawns back in-world!
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        500,
        Some(BASE_MS + 11_000),
        Some(BASE_UNIX + 160),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let go = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map()
            .get_typed_game_object(c_chest_guid)
            .unwrap();
        assert!(
            go.world().object().is_in_world(),
            "compat GO must respawn at respawn_time"
        );
        assert_eq!(go.respawn_time(), 0);
        assert_eq!(go.loot_state(), LootState::Ready);
    }

    // 4. GOOBER: cooldown clears GO_FLAG_IN_USE -> JustDeactivated casts delayed unique_users spell
    //    and resets GoState::Ready; GO_FLAG_NODESPAWN prevents despawn even when consumable.
    let (goober_guid, mut goober) = make_go(
        4,
        50_004,
        GAMEOBJECT_TYPE_GOOBER,
        [0u32; MAX_GAMEOBJECT_DATA],
        origin,
        GoState::Ready,
        0,
        false,
        300,
    );
    let goober_src = GooberUseSource {
        auto_close_ms: 3_000,
        consumable: false,
        spell_id: GOOBER_BUFF_SPELL_ID,
        ..GooberUseSource::default()
    };
    goober.use_goober_like_cpp(viewer.guid, goober_src, BASE_MS + 20_000);
    goober.add_unique_use_like_cpp(viewer.guid);
    add_go_to_map(&manager, goober);

    let (nodespawn_goober_guid, mut nodespawn_goober) = make_go(
        5,
        50_005,
        GAMEOBJECT_TYPE_GOOBER,
        [0u32; MAX_GAMEOBJECT_DATA],
        origin,
        GoState::Ready,
        GO_FLAG_NODESPAWN,
        false,
        300,
    );
    nodespawn_goober.set_represented_goober_use_source_like_cpp(Some(GooberUseSource {
        consumable: true,
        ..GooberUseSource::default()
    }));
    nodespawn_goober.set_loot_state(LootState::JustDeactivated, None);
    add_go_to_map(&manager, nodespawn_goober);
    let _ = drain_opcodes(&mut viewer.instance_rx);

    // Tick 1: Activated cooldown expiry -> JustDeactivated + GO_FLAG_IN_USE cleared.
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        500,
        Some(BASE_MS + 23_000),
        Some(BASE_UNIX + 200),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let map = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map();
        let g = map.get_typed_game_object(goober_guid).unwrap();
        assert_eq!(g.data().flags & GO_FLAG_IN_USE, 0);
        assert_eq!(g.loot_state(), LootState::JustDeactivated);
        // GO_FLAG_NODESPAWN goober stayed in world!
        assert!(map.get_typed_game_object(nodespawn_goober_guid).is_some());
    }
    // Tick 2: JustDeactivated -> fires delayed unique_users spell, resets GoState::Ready, returns to Ready.
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        500,
        Some(BASE_MS + 23_500),
        Some(BASE_UNIX + 201),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let map = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map();
        let g = map.get_typed_game_object(goober_guid).unwrap();
        assert_eq!(g.data().state, GoState::Ready as i8);
        assert_eq!(g.loot_state(), LootState::Ready);
        assert_eq!(g.unique_user_count_like_cpp(), 0);
        let p = map.get_typed_player(viewer.guid).unwrap();
        assert!(
            p.unit()
                .subsystems()
                .auras
                .has_aura_spell_like_cpp(GOOBER_BUFF_SPELL_ID),
            "delayed GOOBER unique_users spell must apply aura to player"
        );
    }
    let goober_inst = drain_opcodes(&mut viewer.instance_rx);
    assert!(
        goober_inst
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::SpellGo as u16),
        "delayed GOOBER unique_users spell must emit SMSG_SPELL_GO"
    );

    // 5. FISHING_HOLE respawn MaxOpens re-roll, SPELLCASTER GetCharges() expiry, & m_despawnDelay.
    let mut hole_data = [0u32; MAX_GAMEOBJECT_DATA];
    hole_data[GAMEOBJECT_DATA_FISHING_HOLE_MIN_RESTOCK] = 2;
    hole_data[GAMEOBJECT_DATA_FISHING_HOLE_MAX_RESTOCK] = 5;
    let (hole_guid, mut hole) = make_go(
        6,
        50_006,
        GAMEOBJECT_TYPE_FISHING_HOLE,
        hole_data,
        origin,
        GoState::Ready,
        0,
        true,
        45,
    );
    assert!((2..=5).contains(&hole.fishing_hole_max_opens_like_cpp()));
    hole.set_fishing_hole_max_opens_like_cpp(0);
    hole.set_loot_state(LootState::Ready, None);
    hole.set_respawn_time(BASE_UNIX + 300);
    hole.world_mut().object_mut().remove_from_world();
    add_go_to_map(&manager, hole);

    let mut caster_data = [0u32; MAX_GAMEOBJECT_DATA];
    caster_data[1] = 2; // spellCaster.charges = 2
    let (caster_guid, mut caster) = make_go(
        7,
        50_007,
        GAMEOBJECT_TYPE_SPELLCASTER,
        caster_data,
        origin,
        GoState::Ready,
        0,
        false,
        30,
    );
    assert_eq!(caster.max_charges_like_cpp(), 2);
    caster.add_use_like_cpp();
    caster.add_use_like_cpp();
    add_go_to_map(&manager, caster);

    let (delayed_guid, mut delayed) = make_go(
        8,
        50_008,
        GAMEOBJECT_TYPE_DOOR,
        [0u32; MAX_GAMEOBJECT_DATA],
        origin,
        GoState::Ready,
        0,
        false,
        0,
    );
    assert!(delayed.schedule_despawn_or_unsummon_like_cpp(2_000, 0));
    add_go_to_map(&manager, delayed);

    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &catalogs,
        &manager,
        &registry,
        &|_| None,
        2_000,
        Some(BASE_MS + 30_000),
        Some(BASE_UNIX + 300),
        &mut dirty,
    );
    {
        let guard = manager.lock().unwrap();
        let map = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map();
        let h = map.get_typed_game_object(hole_guid).unwrap();
        assert!(
            h.world().object().is_in_world(),
            "fishing hole must respawn"
        );
        assert!(
            (2..=5).contains(&h.fishing_hole_max_opens_like_cpp()),
            "fishing hole respawn must re-roll MaxOpens in [minRestock, maxRestock]"
        );
        let c = map.get_typed_game_object(caster_guid).unwrap();
        assert_eq!(
            c.loot_state(),
            LootState::JustDeactivated,
            "spellcaster reaching GetCharges() must transition to JustDeactivated"
        );
        assert!(
            map.get_typed_game_object(delayed_guid).is_none(),
            "expired m_despawnDelay GO must be removed from map"
        );
    }

    // Also verify FishingHoleUseSource extraction.
    let mut fh_src = FishingHoleUseSource::default();
    fh_src.min_restock = 3;
    fh_src.max_restock = 3;
    let mut single_go = GameObject::new();
    single_go.set_fishing_hole_use_source_like_cpp(Some(fh_src));
    assert_eq!(single_go.roll_fishing_hole_max_opens_like_cpp(42), 3);
}

struct RecordingCorpsePort {
    deleted_owners: Mutex<Vec<u64>>,
}

impl RecordingCorpsePort {
    fn new() -> Self {
        Self {
            deleted_owners: Mutex::new(Vec::new()),
        }
    }
}

impl MapCorpsePersistencePortLikeCpp for RecordingCorpsePort {
    fn load_map_corpses_like_cpp<'a>(
        &'a self,
        _request: MapCorpseLoadRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, MapCorpseLoadOutcomeLikeCpp> {
        Box::pin(async {
            MapCorpseLoadOutcomeLikeCpp::Loaded {
                corpses: Vec::new(),
                phases: wow_persistence::MapCorpseAuxiliaryLoadOutcomeLikeCpp::Loaded(Vec::new()),
                customizations: wow_persistence::MapCorpseAuxiliaryLoadOutcomeLikeCpp::Loaded(
                    Vec::new(),
                ),
            }
        })
    }

    fn save_corpse_like_cpp<'a>(
        &'a self,
        _request: CorpseSaveRequestLikeCpp,
    ) -> PersistenceFutureLikeCpp<'a, CorpsePersistenceMutationOutcomeLikeCpp> {
        Box::pin(async { CorpsePersistenceMutationOutcomeLikeCpp::Committed })
    }

    fn delete_corpse_like_cpp<'a>(
        &'a self,
        owner_guid: u64,
    ) -> PersistenceFutureLikeCpp<'a, CorpsePersistenceMutationOutcomeLikeCpp> {
        Box::pin(async move {
            self.deleted_owners.lock().unwrap().push(owner_guid);
            CorpsePersistenceMutationOutcomeLikeCpp::Committed
        })
    }
}

fn spawn_corpse_on_map(
    manager: &wow_world_core::session::SharedCanonicalMapManager,
    corpse_low: u64,
    owner_low: u64,
    corpse_type: CorpseType,
    ghost_time: i64,
    pos: Position,
) -> (ObjectGuid, ObjectGuid) {
    let owner_guid = ObjectGuid::create_player(1, owner_low as i64);
    let corpse_guid =
        ObjectGuid::create_world_object(HighGuid::Corpse, 0, 1, MAP_ID, 0, 0, corpse_low as i64);
    let mut corpse = Corpse::new_at(corpse_type, ghost_time);
    corpse.world_mut().object_mut().create(corpse_guid);
    corpse
        .world_mut()
        .set_map(u32::from(MAP_ID), INSTANCE_ID)
        .unwrap();
    corpse.set_owner_guid(owner_guid);
    corpse.world_mut().relocate(pos);
    *corpse.world_mut().phase_shift_mut() = PhaseShift::default();
    let mut guard = manager.lock().unwrap();
    let managed = guard
        .find_map_mut(u32::from(MAP_ID), INSTANCE_ID)
        .expect("map exists");
    let map = managed.map_mut();
    let cell = wow_map::Cell::from_world(pos.x, pos.y);
    map.ensure_grid_loaded(&cell);
    map.add_corpse_to_map_like_cpp(corpse).unwrap();
    (corpse_guid, owner_guid)
}

#[tokio::test]
async fn periodic_remove_old_corpses_converts_expired_corpses_to_bones_deletes_db_and_removes_old_bones()
 {
    let _queue_lock = CORPSE_DECAY_DIRTY_QUEUE_TEST_LOCK.lock().await;
    // 1. Verify 20-minute WUPDATE_CORPSES cadence helper.
    let mut sched = CorpseDecayScheduleLikeCpp::init_for_now_like_cpp(BASE_UNIX);
    assert!(
        !sched.is_due_and_advance_like_cpp(BASE_UNIX + CORPSE_UPDATE_INTERVAL_SECS_LIKE_CPP - 1)
    );
    assert!(sched.is_due_and_advance_like_cpp(BASE_UNIX + CORPSE_UPDATE_INTERVAL_SECS_LIKE_CPP));
    assert!(
        !sched
            .is_due_and_advance_like_cpp(BASE_UNIX + 2 * CORPSE_UPDATE_INTERVAL_SECS_LIKE_CPP - 1)
    );

    let manager = shared_map_manager();
    manager
        .lock()
        .unwrap()
        .create_world_map(u32::from(MAP_ID), INSTANCE_ID);
    let registry = PlayerRegistry::new();
    let pos = Position::new(200.0, 200.0, 10.0, 0.0);
    let _viewer = spawn_test_player(&manager, &registry, 201, pos, None);

    // Expired resurrectable corpse (> 3 days old)
    let (old_corpse_guid, old_owner) = spawn_corpse_on_map(
        &manager,
        501,
        9_001,
        CorpseType::ResurrectablePve,
        BASE_UNIX - CORPSE_RESURRECTABLE_EXPIRE_SECS - 10,
        pos,
    );
    // Fresh resurrectable corpse (1 day old)
    let (fresh_corpse_guid, fresh_owner) = spawn_corpse_on_map(
        &manager,
        502,
        9_002,
        CorpseType::ResurrectablePve,
        BASE_UNIX - 86_400,
        pos,
    );
    // Expired bones (> 60 minutes old)
    let (old_bones_guid, _) = spawn_corpse_on_map(
        &manager,
        503,
        9_003,
        CorpseType::Bones,
        BASE_UNIX - CORPSE_BONES_EXPIRE_SECS - 10,
        pos,
    );
    // Fresh bones (30 minutes old)
    let (fresh_bones_guid, _) = spawn_corpse_on_map(
        &manager,
        504,
        9_004,
        CorpseType::Bones,
        BASE_UNIX - 1_800,
        pos,
    );

    let _ = wow_map::take_pending_corpse_decay_dirty_maps_like_cpp();
    let corpse_port = RecordingCorpsePort::new();
    let summary = run_periodic_corpse_decay_across_maps_like_cpp(
        &manager,
        Some(&corpse_port),
        BASE_UNIX,
        true,
        true,
    )
    .await;

    assert_eq!(summary.converted_corpses, 1);
    assert_eq!(summary.created_bones, 1);
    assert_eq!(summary.removed_bones, 1);
    assert_eq!(summary.db_deletes_committed, 1);
    assert_eq!(summary.db_deletes_failed, 0);
    assert_eq!(summary.dirty_maps, vec![(MAP_ID, INSTANCE_ID)]);
    assert_eq!(
        *corpse_port.deleted_owners.lock().unwrap(),
        vec![old_owner.counter() as u64]
    );

    {
        let guard = manager.lock().unwrap();
        let map = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map();
        // Old corpse replaced with CorpseType::Bones carrying CORPSE_FLAG_BONES_LIKE_CPP.
        assert_eq!(map.corpse_guid_by_player_like_cpp(old_owner), None);
        let converted = map
            .get_typed_corpse(old_corpse_guid)
            .expect("bones spawned with same counter");
        assert_eq!(converted.corpse_type(), CorpseType::Bones);
        assert_ne!(converted.data().flags & CORPSE_FLAG_BONES_LIKE_CPP, 0);
        // Fresh corpse & fresh bones untouched; expired bones removed.
        assert_eq!(
            map.corpse_guid_by_player_like_cpp(fresh_owner),
            Some(fresh_corpse_guid)
        );
        assert!(map.get_typed_corpse(old_bones_guid).is_none());
        assert!(map.get_typed_corpse(fresh_bones_guid).is_some());
    }

    // Map tick drains queued corpse-decay dirty map keys for visibility refresh.
    let mut drained_dirty = Vec::new();
    let _ = tick_live_gameobjects_on_maps_at_clock_like_cpp(
        &CreatureTextCatalogsLikeCpp::default(),
        &manager,
        &registry,
        &|_| None,
        50,
        Some(BASE_MS),
        Some(BASE_UNIX),
        &mut drained_dirty,
    );
    assert!(
        drained_dirty.contains(&(MAP_ID, INSTANCE_ID)),
        "world tick must drain corpse-decay dirty map key for visibility refresh"
    );

    // Verify `bones_world_enabled = false` deletes corpse & DB row without spawning bones.
    let (no_bones_corpse_guid, no_bones_owner) = spawn_corpse_on_map(
        &manager,
        505,
        9_005,
        CorpseType::ResurrectablePve,
        BASE_UNIX - CORPSE_RESURRECTABLE_EXPIRE_SECS - 10,
        pos,
    );
    let summary_no_bones = run_periodic_corpse_decay_across_maps_like_cpp(
        &manager,
        Some(&corpse_port),
        BASE_UNIX,
        false,
        false,
    )
    .await;
    assert_eq!(summary_no_bones.converted_corpses, 1);
    assert_eq!(summary_no_bones.created_bones, 0);
    assert_eq!(summary_no_bones.db_deletes_committed, 1);
    {
        let guard = manager.lock().unwrap();
        let map = guard
            .find_map(u32::from(MAP_ID), INSTANCE_ID)
            .unwrap()
            .map();
        assert!(map.get_typed_corpse(no_bones_corpse_guid).is_none());
        assert_eq!(map.corpse_guid_by_player_like_cpp(no_bones_owner), None);
    }
}
