// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Production-linked integration tests for `#1474` compiled WITHOUT `cfg(test)`
//! or `test-fixtures`:
//! - Unified `GameObjectTemplate::raw.data` (`uint32[35]`) bit-pattern representation
//!   for negative SQL `INT` columns across query/use/visibility and lifecycle paths.
//! - `GAMEOBJECT_TYPE_TRAP` stealth (`STEALTH_TRAP = 1`, value 70) and invisibility
//!   (`INVISIBILITY_TRAP = 3`, value 300) visibility filtering (`GameObject.cpp:1091-1103`).
//! - `GAMEOBJECT_TYPE_TRAP` canonical proximity trigger, live spell execution,
//!   cooldown enforcement, and `charges == 0` vs `charges == 1` state transitions.
//! - `GAMEOBJECT_TYPE_SPELL_FOCUS` `isSpawned()` + `IsWithinDist` reach check
//!   (`GridNotifiers.h:696-711`) and `linkedTrap` spell execution (`GameObject.cpp:2273-2285`).

use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, ObjectGuidGenerator, Position};
use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
use wow_data::spell::{SpellEffectInfo, SpellInfo, SpellProcStoreLikeCpp};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellInterruptsStore,
    SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore, SpellPowerStore,
    SpellShapeshiftStore,
};
use wow_data::{
    CurrencyTypesStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp,
    GameObjectQueryCatalogLikeCpp, GameObjectQueryTemplateLikeCpp, MapEntry, MapStore,
    SpellCastCostStoreLikeCpp, SpellCategoryStore, SpellChainStoreLikeCpp, SpellClassOptionsStore,
    SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp, SpellXSpellVisualStore,
    WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP,
};
use wow_entities::{
    GAMEOBJECT_TYPE_SPELL_FOCUS, GAMEOBJECT_TYPE_TRAP, GameObject, GameObjectCreateLifecycleRecord,
    GameObjectTemplateLifecycleRecord, GoState, INVISIBILITY_TRAP_LIKE_CPP,
    INVISIBILITY_TRAP_VALUE_LIKE_CPP, LootState, MAX_GAMEOBJECT_DATA, MapObjectRecord, Player,
    STEALTH_TRAP_LIKE_CPP, STEALTH_TRAP_VALUE_LIKE_CPP,
};
use wow_map::{MapManager, PlayerHandle};
use wow_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::{ObjectMgrCatalogsLikeCpp, SessionHubHostLikeCpp, SessionState};
use wow_world_entities::CreatureSpawnCatalogsLikeCpp;
use wow_world_spell::SpellbookHostLikeCpp;

const MAP_ID: u32 = 0;
const TRAP_SPELL_ID: i32 = 92_001;
const LINKED_TRAP_SPELL_ID: i32 = 92_002;
const SPELL_FOCUS_ENTRY: u32 = 92_100;
const LINKED_TRAP_ENTRY: u32 = 92_101;
const SPELL_FOCUS_ID: u32 = 181;

fn test_go_guid(entry: u32, counter: i64) -> ObjectGuid {
    ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, MAP_ID as u16, 0, entry, counter)
}

fn game_obj_use_packet(guid: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint16(ClientOpcodes::GameObjUse as u16);
    pkt.write_packed_guid(&guid);
    pkt.reset_read();
    let _ = pkt.read_uint16();
    pkt
}

fn aura_spell_info(spell_id: i32) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: SPELL_EFFECT_APPLY_AURA,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(4), // SPELL_AURA_DUMMY
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: 4,
            ..Default::default()
        }],
    }
}

fn create_canonical_go(
    guid: ObjectGuid,
    entry: u32,
    go_type: u32,
    pos: Position,
    data: [u32; MAX_GAMEOBJECT_DATA],
) -> GameObject {
    let record = GameObjectCreateLifecycleRecord {
        guid,
        map_id: MAP_ID,
        instance_id: 0,
        position: pos,
        rotation: [0.0, 0.0, 0.0, 1.0],
        anim_progress: 255,
        go_state: GoState::Ready,
        art_kit: 0,
        dynamic: false,
        spawn_id: guid.counter() as u64,
        template: GameObjectTemplateLifecycleRecord {
            entry,
            name: format!("GO-{entry}"),
            go_type,
            display_id: 1234,
            scale: 1.0,
            faction: 0,
            flags: 0,
            data,
            world_effect_id: 0,
            anim_kit_id: 0,
            level: 0,
            percent_health: 100,
            custom_param: 0,
        },
    };
    GameObject::try_create_from_lifecycle(record).unwrap()
}

struct GoFixture {
    session: WorldSession,
    catalogs: SessionHandlerCatalogsLikeCpp,
    manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    _player_guid: ObjectGuid,
    player_handle: PlayerHandle,
}

impl GoFixture {
    fn new(start_pos: Position, player_level: u8) -> Self {
        let (_packet_tx, packet_rx) = flume::bounded(16);
        let (send_tx, send_rx) = flume::unbounded();
        let mut session = WorldSession::new(
            88,
            "GoTester".into(),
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

        let player_guid = ObjectGuid::create_player(1, 9201);
        let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
        let handle = {
            let mut mgr = manager.lock().unwrap();
            let map = mgr.create_world_map(MAP_ID, 0);
            let mut player = Player::new(Some(1), false);
            player
                .unit_mut()
                .world_mut()
                .object_mut()
                .create(player_guid);
            player.unit_mut().world_mut().set_map(MAP_ID, 0).unwrap();
            player.unit_mut().world_mut().relocate(start_pos);
            player.unit_mut().world_mut().object_mut().add_to_world();
            player.unit_mut().set_max_health(100);
            player.unit_mut().set_health(100);
            player.unit_mut().set_level(player_level);
            player.unit_mut().set_combat_reach(1.5);
            player.unit_mut().set_race(1);
            player.unit_mut().set_class(1);
            player.clear_data_changes();
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
                .unwrap();
            mgr.adopt_active_player_like_cpp(player_guid).unwrap()
        };

        session.set_canonical_map_manager(Arc::clone(&manager));
        {
            let core = SessionHubHostLikeCpp::core_mut(&mut session);
            core.player_guid = Some(player_guid);
            core.player_handle_like_cpp = Some(handle);
        }
        session.set_state(SessionState::LoggedIn);

        session.set_map_store(Arc::new(MapStore::from_entries([MapEntry {
            id: MAP_ID,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        }])));
        session.set_difficulty_store(Arc::new(DifficultyStore::from_entries([])));
        session.set_currency_types_store(Arc::new(CurrencyTypesStore::from_entries([])));
        session.set_spell_category_store(Arc::new(SpellCategoryStore::from_entries([])));
        session.set_spell_class_options_store(Arc::new(SpellClassOptionsStore::from_entries([])));
        wow_world::session::install_serverside_spell_catalog(
            &mut session,
            Arc::new(wow_data::ServersideSpellStoreLikeCpp::default()),
        );
        session.set_creature_aggro_config_like_cpp(CreatureAggroConfigLikeCpp {
            spell_x_spell_visual_store: Some(Arc::new(SpellXSpellVisualStore::from_entries([]))),
            ..Default::default()
        });

        let spell_ids = [(1u32, TRAP_SPELL_ID), (2u32, LINKED_TRAP_SPELL_ID)];
        let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store(
            spell_ids.iter().map(|(_, sid)| (*sid as u32, 0)),
        );
        let mut categories = Vec::new();
        let mut miscs = Vec::new();
        let mut effects = Vec::new();
        for (idx, sid) in spell_ids {
            spell_store.insert(sid, aura_spell_info(sid));
            categories.push(SpellCategoriesEntry {
                id: idx,
                difficulty_id: 0,
                category: 0,
                defense_type: 0,
                dispel_type: 0,
                mechanic: 0,
                prevention_type: 0,
                start_recovery_category: 0,
                charge_category: 0,
                spell_id: sid as u32,
            });
            miscs.push(SpellMiscEntry {
                id: idx,
                attributes: [0; 15],
                difficulty_id: 0,
                casting_time_index: 0,
                spell_id: sid as u32,
                ..Default::default()
            });
            effects.push(SpellEffectDb2Entry {
                id: idx,
                difficulty_id: 0,
                effect_index: 0,
                effect: SPELL_EFFECT_APPLY_AURA,
                effect_amplitude: 0.0,
                effect_attributes: 0,
                effect_aura: 4,
                effect_aura_period: 0,
                effect_base_points: 0,
                effect_bonus_coefficient: 0.0,
                effect_chain_amplitude: 0.0,
                effect_chain_targets: 0,
                effect_die_sides: 0,
                effect_item_type: 0,
                effect_mechanic: 0,
                effect_points_per_resource: 0.0,
                effect_pos_facing: 0.0,
                effect_real_points_per_level: 0.0,
                effect_trigger_spell: 0,
                bonus_coefficient_from_ap: 0.0,
                pvp_multiplier: 0.0,
                coefficient: 0.0,
                variance: 0.0,
                resource_coefficient: 0.0,
                group_size_base_points_coefficient: 0.0,
                effect_misc_value: [0; 2],
                effect_radius_index: [0; 2],
                effect_spell_class_mask: [0; 4],
                implicit_target: [1, 0], // TARGET_UNIT_CASTER
                spell_id: sid as u32,
            });
        }
        let effective = EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(miscs),
            SpellEffectDb2Store::from_entries(effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        );
        spell_store = spell_store.hydrate_effective_core_db2_like_cpp(effective);
        spell_store.install_effective_cast_costs_like_cpp(
            SpellCastCostStoreLikeCpp::from_effective_rows_like_cpp([], []),
        );
        session.set_spell_store(Arc::new(spell_store));
        session.set_spell_chain_store(Arc::new(SpellChainStoreLikeCpp::default()));
        session.set_spell_group_store(Arc::new(SpellGroupStoreLikeCpp::default()));
        session
            .set_spell_group_stack_rule_store(Arc::new(SpellGroupStackRuleStoreLikeCpp::default()));
        session.set_spell_proc_store(Arc::new(SpellProcStoreLikeCpp::default()));
        assert!(wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true));
        session
            .hub_mut()
            .set_player_moved_unit_guid_like_cpp(player_guid);

        let mut focus_data = [0_i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP];
        focus_data[0] = SPELL_FOCUS_ID as i32;
        focus_data[1] = 10; // radius
        focus_data[2] = LINKED_TRAP_ENTRY as i32;

        let mut linked_trap_data = [0_i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP];
        linked_trap_data[2] = 10;
        linked_trap_data[3] = LINKED_TRAP_SPELL_ID;
        linked_trap_data[4] = 1;

        let go_query_catalog = GameObjectQueryCatalogLikeCpp::from_rows_like_cpp(
            [
                GameObjectQueryTemplateLikeCpp {
                    entry: SPELL_FOCUS_ENTRY,
                    go_type: GAMEOBJECT_TYPE_SPELL_FOCUS as i32,
                    display_id: 1234,
                    name: "Anvil Focus".into(),
                    icon_name: String::new(),
                    cast_bar_caption: String::new(),
                    unk_string: String::new(),
                    size: 1.0,
                    data: focus_data,
                    content_tuning_id: 0,
                    min_money: 0,
                    max_money: 0,
                    script_name: String::new(),
                },
                GameObjectQueryTemplateLikeCpp {
                    entry: LINKED_TRAP_ENTRY,
                    go_type: GAMEOBJECT_TYPE_TRAP as i32,
                    display_id: 1235,
                    name: "Linked Trap".into(),
                    icon_name: String::new(),
                    cast_bar_caption: String::new(),
                    unk_string: String::new(),
                    size: 1.0,
                    data: linked_trap_data,
                    content_tuning_id: 0,
                    min_money: 0,
                    max_money: 0,
                    script_name: String::new(),
                },
            ],
            [],
        );

        let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
        catalogs.object_mgr = Arc::new(ObjectMgrCatalogsLikeCpp {
            gameobject: Arc::new(go_query_catalog),
            ..ObjectMgrCatalogsLikeCpp::default()
        });

        Self {
            session,
            catalogs,
            manager,
            send_rx,
            _player_guid: player_guid,
            player_handle: handle,
        }
    }

    fn insert_go(&self, go: GameObject) {
        let mut mgr = self.manager.lock().unwrap();
        mgr.find_map_mut(MAP_ID, 0)
            .unwrap()
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_game_object(go).unwrap())
            .unwrap();
    }

    fn active_aura_spells(&self) -> Vec<i32> {
        let mgr = self.manager.lock().unwrap();
        mgr.with_player_like_cpp(self.player_handle, |p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .map(|a| a.spell_id)
                .collect()
        })
        .unwrap()
    }

    fn drain_opcodes(&self) -> Vec<u16> {
        let mut out = Vec::new();
        while let Ok(raw) = self.send_rx.try_recv() {
            if raw.len() >= 2 {
                out.push(u16::from_le_bytes([raw[0], raw[1]]));
            }
        }
        out
    }
}

#[test]
fn negative_data_representation_matches_cpp_raw_uint32_across_query_and_lifecycle() {
    let mut query_data = [0_i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP];
    query_data[0] = 36;
    query_data[1] = -1;
    query_data[2] = -42;
    query_data[3] = i32::MIN;
    let query_row = GameObjectQueryTemplateLikeCpp {
        entry: 180_001,
        go_type: 10,
        display_id: 500,
        name: "Negative Data Template".into(),
        icon_name: String::new(),
        cast_bar_caption: String::new(),
        unk_string: String::new(),
        size: 1.0,
        data: query_data,
        content_tuning_id: 0,
        min_money: 0,
        max_money: 0,
        script_name: String::new(),
    };

    let raw = query_row.raw_data_like_cpp();
    assert_eq!(raw[0], 36);
    assert_eq!(raw[1], u32::MAX, "-1 must map to 0xFFFF_FFFF (GetUInt32)");
    assert_eq!(raw[2], (-42_i32).cast_unsigned());
    assert_eq!(raw[3], 0x8000_0000);
    // Round-trip back to wire int32 preserves original SQL signed values.
    assert_eq!(raw.map(u32::cast_signed), query_data);
}

#[test]
fn trap_stealth_and_invisibility_gate_canonical_gameobject_visibility() {
    // Player at (10, 20, 30) facing +X (orientation = 0.0), level 10.
    // For level 10: detection_value = 30 + (10-1)*5 - 70 = 5 -> range = 5 * 0.3 + 1.5 = 3.0 yd.
    let viewer_pos = Position::new(10.0, 20.0, 30.0, 0.0);
    let fx = GoFixture::new(viewer_pos, 10);

    let stealthed_far = test_go_guid(92_201, 1);
    let stealthed_behind = test_go_guid(92_202, 2);
    let stealthed_close = test_go_guid(92_203, 3);
    let invis_trap = test_go_guid(92_204, 4);

    let mut stealth_data = [0_u32; MAX_GAMEOBJECT_DATA];
    stealth_data[9] = 1; // trap.stealthed
    let mut invis_data = [0_u32; MAX_GAMEOBJECT_DATA];
    invis_data[11] = 1; // trap.stealthAffected

    let go_far = create_canonical_go(
        stealthed_far,
        92_201,
        GAMEOBJECT_TYPE_TRAP,
        Position::new(22.0, 20.0, 30.0, 0.0), // 12 yd ahead (> 3.0 yd detect range)
        stealth_data,
    );
    assert_eq!(
        go_far.stealth_flags_like_cpp(),
        1_u64 << STEALTH_TRAP_LIKE_CPP
    );
    assert_eq!(
        go_far.stealth_trap_value_like_cpp(),
        STEALTH_TRAP_VALUE_LIKE_CPP
    );

    let go_behind = create_canonical_go(
        stealthed_behind,
        92_202,
        GAMEOBJECT_TYPE_TRAP,
        Position::new(8.0, 20.0, 30.0, 0.0), // 2 yd behind (> combat_reach 1.5)
        stealth_data,
    );
    let go_close = create_canonical_go(
        stealthed_close,
        92_203,
        GAMEOBJECT_TYPE_TRAP,
        Position::new(12.0, 20.0, 30.0, 0.0), // 2 yd ahead (<= 3.0 yd detect range)
        stealth_data,
    );
    let go_invis = create_canonical_go(
        invis_trap,
        92_204,
        GAMEOBJECT_TYPE_TRAP,
        Position::new(11.0, 20.0, 30.0, 0.0),
        invis_data,
    );
    assert_eq!(
        go_invis.invisibility_flags_like_cpp(),
        1_u64 << INVISIBILITY_TRAP_LIKE_CPP
    );
    assert_eq!(
        go_invis.invisibility_trap_value_like_cpp(),
        INVISIBILITY_TRAP_VALUE_LIKE_CPP
    );

    fx.insert_go(go_far);
    fx.insert_go(go_behind);
    fx.insert_go(go_close);
    fx.insert_go(go_invis);

    let visible_guids = |fx: &GoFixture| -> Vec<ObjectGuid> {
        wow_world_entities::visible_gameobjects_from_canonical_map_like_cpp(
            &fx.session,
            MAP_ID as u16,
            &viewer_pos,
            90.0,
        )
        .unwrap()
        .into_iter()
        .map(|g| g.guid)
        .collect()
    };

    let before = visible_guids(&fx);
    assert!(
        !before.contains(&stealthed_far),
        "far stealthed trap must be hidden"
    );
    assert!(
        !before.contains(&stealthed_behind),
        "stealthed trap behind player outside combat reach must be hidden"
    );
    assert!(
        before.contains(&stealthed_close),
        "stealthed trap within front-arc detection range must be visible"
    );
    assert!(
        !before.contains(&invis_trap),
        "stealthAffected trap (INVISIBILITY_TRAP 300) must be hidden without detection"
    );

    // Grant INVISIBILITY_TRAP detection >= 300 and verify the invisible trap becomes visible.
    {
        let mut mgr = fx.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fx.player_handle, |p| {
            p.unit_mut()
                .set_invisibility_detect_like_cpp(INVISIBILITY_TRAP_LIKE_CPP, 300);
        })
        .unwrap();
    }
    let after = visible_guids(&fx);
    assert!(
        after.contains(&invis_trap),
        "stealthAffected trap must become visible with INVISIBILITY_TRAP detect >= 300"
    );
}

#[tokio::test]
async fn trap_proximity_trigger_executes_spell_and_enforces_cooldown_and_charges() {
    let mut fx = GoFixture::new(Position::new(25.0, 20.0, 30.0, 0.0), 80);
    let item_gen = ObjectGuidGenerator::new(HighGuid::Item, 1);
    let spawns = CreatureSpawnCatalogsLikeCpp::empty_like_cpp();

    let trap_guid = test_go_guid(92_301, 10);
    let mut repeatable_data = [0_u32; MAX_GAMEOBJECT_DATA];
    repeatable_data[2] = 10; // radius = 10 -> activation radius 5.0 yd
    repeatable_data[3] = TRAP_SPELL_ID as u32;
    repeatable_data[4] = 0; // charges = 0 -> repeatable (returns to Ready on cooldown)
    repeatable_data[5] = 60; // cooldown = 60s
    let trap_go = create_canonical_go(
        trap_guid,
        92_301,
        GAMEOBJECT_TYPE_TRAP,
        Position::new(12.0, 20.0, 30.0, 0.0),
        repeatable_data,
    );
    fx.insert_go(trap_go);

    // 1. Player is 13 yd away (> 5.0 yd): trap arms to Ready, does not trigger.
    wow_world_spell::tick_represented_gameobjects_and_trap_spells_with_generator_like_cpp(
        &mut fx.session,
        &item_gen,
        &spawns,
    )
    .await;
    assert!(
        !fx.active_aura_spells().contains(&TRAP_SPELL_ID),
        "trap outside activation radius must not fire"
    );
    let state_after_arm = {
        let mgr = fx.manager.lock().unwrap();
        mgr.find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_game_object(trap_guid)
            .unwrap()
            .loot_state()
    };
    assert_eq!(state_after_arm, LootState::Ready);

    // 2. Player steps inside 5.0 yd radius -> trap triggers, casts TRAP_SPELL_ID, enters 60s cooldown.
    {
        let mut mgr = fx.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fx.player_handle, |p| {
            p.unit_mut()
                .world_mut()
                .relocate(Position::new(13.0, 20.0, 30.0, 0.0));
        })
        .unwrap();
    }
    let _ = fx.drain_opcodes();
    wow_world_spell::tick_represented_gameobjects_and_trap_spells_with_generator_like_cpp(
        &mut fx.session,
        &item_gen,
        &spawns,
    )
    .await;

    assert!(
        fx.active_aura_spells().contains(&TRAP_SPELL_ID),
        "proximity-triggered trap must execute trap.spell onto player in production"
    );
    let ops = fx.drain_opcodes();
    assert!(
        ops.contains(&(ServerOpcodes::SpellGo as u16)),
        "trap spell execution must emit SMSG_SPELL_GO; got {ops:#x?}"
    );
    let (state_after_fire, cooldown_after_fire) = {
        let mgr = fx.manager.lock().unwrap();
        let go = mgr
            .find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_game_object(trap_guid)
            .unwrap();
        (go.loot_state(), go.cooldown_time())
    };
    assert_eq!(
        state_after_fire,
        LootState::Ready,
        "charges == 0 trap returns to Ready after firing"
    );
    assert!(cooldown_after_fire > 0, "trap must set cooldown timestamp");

    // 3. Immediate second tick while on cooldown must NOT re-emit SMSG_SPELL_GO.
    wow_world_spell::tick_represented_gameobjects_and_trap_spells_with_generator_like_cpp(
        &mut fx.session,
        &item_gen,
        &spawns,
    )
    .await;
    assert!(
        !fx.drain_opcodes()
            .contains(&(ServerOpcodes::SpellGo as u16)),
        "trap on cooldown must not re-trigger"
    );

    // 4. Single-charge trap (charges = 1) transitions to JustDeactivated after firing.
    let one_shot_guid = test_go_guid(92_302, 11);
    let mut one_shot_data = repeatable_data;
    one_shot_data[4] = 1;
    let one_shot_go = create_canonical_go(
        one_shot_guid,
        92_302,
        GAMEOBJECT_TYPE_TRAP,
        Position::new(13.0, 20.0, 30.0, 0.0),
        one_shot_data,
    );
    fx.insert_go(one_shot_go);
    wow_world_spell::tick_represented_gameobjects_and_trap_spells_with_generator_like_cpp(
        &mut fx.session,
        &item_gen,
        &spawns,
    )
    .await;
    let one_shot_state = {
        let mgr = fx.manager.lock().unwrap();
        mgr.find_map(MAP_ID, 0)
            .unwrap()
            .map()
            .get_typed_game_object(one_shot_guid)
            .unwrap()
            .loot_state()
    };
    assert_eq!(
        one_shot_state,
        LootState::JustDeactivated,
        "charges == 1 trap must transition to JustDeactivated after firing"
    );
}

#[tokio::test]
async fn spell_focus_requires_is_spawned_respects_reach_and_triggers_linked_trap() {
    let player_pos = Position::new(10.0, 20.0, 30.0, 0.0);
    let mut fx = GoFixture::new(player_pos, 80);

    let focus_guid = test_go_guid(SPELL_FOCUS_ENTRY, 20);
    let mut focus_data = [0_u32; MAX_GAMEOBJECT_DATA];
    focus_data[0] = SPELL_FOCUS_ID;
    focus_data[1] = 10; // radius = 10; player combat_reach = 1.5 -> max_dist = 11.5
    focus_data[2] = LINKED_TRAP_ENTRY;

    // Place at 10.5 yd: beyond raw 10.0, within 10.0 + 1.5 combat_reach (IsWithinDist).
    let mut focus_go = create_canonical_go(
        focus_guid,
        SPELL_FOCUS_ENTRY,
        GAMEOBJECT_TYPE_SPELL_FOCUS,
        Position::new(20.5, 20.0, 30.0, 0.0),
        focus_data,
    );
    // Start despawned: respawn_time > 0 while spawned_by_default == true -> !isSpawned().
    focus_go.set_respawn_delay_time(60);
    focus_go.set_respawn_time(999_999);
    assert!(!focus_go.is_spawned_like_cpp());
    fx.insert_go(focus_go);

    // 1. Despawned spell focus must NOT satisfy SearchSpellFocus (GridNotifiers.h:706).
    {
        let (spell_state, hub) = fx.session.split_spell_state_ref();
        assert!(
            spell_state
                .search_spell_focus_like_cpp(hub, SPELL_FOCUS_ID)
                .is_none(),
            "despawned GAMEOBJECT_TYPE_SPELL_FOCUS must not satisfy SearchSpellFocus"
        );
    }

    // 2. Respawn it: now satisfies SearchSpellFocus at 10.5 yd via combat_reach inclusion.
    {
        let mut mgr = fx.manager.lock().unwrap();
        let go = mgr
            .find_map_mut(MAP_ID, 0)
            .unwrap()
            .map_mut()
            .get_typed_game_object_mut(focus_guid)
            .unwrap();
        go.set_respawn_time(0);
        assert!(go.is_spawned_like_cpp());
    }
    {
        let (spell_state, hub) = fx.session.split_spell_state_ref();
        let found = spell_state
            .search_spell_focus_like_cpp(hub, SPELL_FOCUS_ID)
            .expect("spawned spell focus within radius + combat_reach must match");
        assert_eq!(found.guid, focus_guid);
        assert_eq!(found.source.linked_trap_entry, LINKED_TRAP_ENTRY);
    }

    // 3. Move player next to focus and dispatch CMSG_GAME_OBJ_USE -> triggers linkedTrap spell.
    {
        let mut mgr = fx.manager.lock().unwrap();
        mgr.with_player_mut_like_cpp(fx.player_handle, |p| {
            p.unit_mut()
                .world_mut()
                .relocate(Position::new(19.5, 20.0, 30.0, 0.0));
        })
        .unwrap();
    }
    SessionHubHostLikeCpp::core(&fx.session)
        .client_visible_guids_like_cpp
        .insert(focus_guid);
    let entry = registered_handler_entries_like_cpp()
        .find(|e| e.opcode == ClientOpcodes::GameObjUse)
        .expect("CMSG_GAME_OBJ_USE must be registered");
    (entry.handler)(
        &mut fx.session,
        &fx.catalogs,
        game_obj_use_packet(focus_guid),
    )
    .await;

    assert!(
        fx.active_aura_spells().contains(&LINKED_TRAP_SPELL_ID),
        "using SPELL_FOCUS with linkedTrap must execute linked trap spell in production; active: {:?}",
        fx.active_aura_spells()
    );
}
