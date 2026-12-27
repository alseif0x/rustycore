// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end integration tests for `CMSG_GAME_OBJ_USE` (`0x34A0`) wired into
//! live spell execution and portal scripts (#13).

use std::sync::{Arc, Mutex};

use wow_constants::{ClientOpcodes, DeathState, ServerOpcodes};
use wow_core::guid::HighGuid;
use wow_core::{ObjectGuid, Position};
use wow_data::spell::implicit_targets::TARGET_DEST_DB;
use wow_data::spell::spell_effect_types::{SPELL_EFFECT_HEAL, SPELL_EFFECT_TELEPORT_UNITS};
use wow_data::spell::{SpellEffectInfo, SpellInfo};
use wow_data::spell_db2::{
    SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry, SpellCategoriesStore,
    SpellCooldownsEntry, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
    SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
    SpellPowerStore, SpellShapeshiftStore,
};
use wow_data::{
    CreatureQueryCatalogLikeCpp, CurrencyTypesStore, DifficultyStore,
    EffectiveCoreSpellDb2StoresLikeCpp, GameObjectQueryCatalogLikeCpp,
    GameObjectQueryTemplateLikeCpp, GameObjectQuestItemStoreLikeCpp, MapEntry, MapStore,
    PageTextCatalogLikeCpp, SpellCastCostStoreLikeCpp, SpellCategoryStore, SpellChainStoreLikeCpp,
    SpellClassOptionsStore, SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp,
    SpellTargetPositionRowLikeCpp, SpellTargetPositionStoreLikeCpp, SpellXSpellVisualStore,
    WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP,
};
use wow_entities::{
    GAMEOBJECT_TYPE_GOOBER, GAMEOBJECT_TYPE_SPELLCASTER, GAMEOBJECT_TYPE_TRAP, GameObject,
    LootState, MapObjectRecord, Player,
};
use wow_map::MapManager;
use wow_packet::WorldPacket;
use wow_world::session::registry::{build_dispatch_table, registered_handler_entries_like_cpp};
use wow_world::session::{CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession};
use wow_world_core::session::{ObjectMgrCatalogsLikeCpp, SessionHubHostLikeCpp, SessionState};

const DALARAN_PORTAL_TO_ORGRIMMAR_ENTRY: u32 = 191_009;
const TELEPORT_ORGRIMMAR_SPELL_ID: i32 = 17_609;
const DALARAN_CRYSTAL_ENTRY: u32 = 191_230;
const DALARAN_CRYSTAL_SPELL_ID: i32 = 54_620;
const QUEST_TELE_CRYSTAL_FLAG: u32 = 12_845;
const GOOBER_TELEPORT_ENTRY: u32 = 181_575;
const GOOBER_TELEPORT_SPELL_ID: i32 = 28_444;
const SPELLCASTER_HEAL_ENTRY: u32 = 190_501;
const SPELLCASTER_HEAL_SPELL_ID: i32 = 439;
const TRAP_HEAL_ENTRY: u32 = 190_502;
const TRAP_HEAL_SPELL_ID: i32 = 440;

struct GameObjectUseFixture {
    session: WorldSession,
    catalogs: SessionHandlerCatalogsLikeCpp,
    manager: Arc<Mutex<MapManager>>,
    send_rx: flume::Receiver<Vec<u8>>,
    player_guid: ObjectGuid,
}

fn make_spell_info(
    spell_id: i32,
    effect_type: u32,
    base_points: i32,
    implicit_target_1: u32,
) -> SpellInfo {
    SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type,
        effect_base_points: base_points,
        effect_bonus_coefficient: 0.0,
        aura_type: None,
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: effect_type,
            effect_base_points: base_points,
            implicit_target_1,
            ..Default::default()
        }],
    }
}

fn build_fixture(
    go_templates: Vec<GameObjectQueryTemplateLikeCpp>,
    spawns: Vec<(ObjectGuid, u32, u8, Position)>,
) -> GameObjectUseFixture {
    let (_pkt_tx, pkt_rx) = flume::bounded(16);
    let (send_tx, send_rx) = flume::unbounded();
    let mut session = WorldSession::new(
        1,
        "PortalTester".into(),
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

    let player_guid = ObjectGuid::create_player(1, 501);
    let start_pos = Position::new(5807.75, 588.35, 661.51, 0.5);
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let handle = {
        let mut mgr = manager.lock().unwrap();
        let _ = mgr.create_world_map(1, 0);
        let map = mgr.create_world_map(571, 0);
        let mut player = Player::new(Some(1), false);
        player
            .unit_mut()
            .world_mut()
            .object_mut()
            .create(player_guid);
        player.unit_mut().world_mut().set_map(571, 0).unwrap();
        player.unit_mut().world_mut().relocate(start_pos);
        player.unit_mut().world_mut().object_mut().add_to_world();
        player.unit_mut().set_death_state(DeathState::Alive);
        player.unit_mut().set_max_health(500);
        player.unit_mut().set_health(200);
        player.unit_mut().set_level(80);
        player.unit_mut().set_race(1);
        player.unit_mut().set_class(1);
        player.set_inventory_slot_count(16);
        player
            .inventory_runtime_mut_like_cpp()
            .set_equipment_inventory_authority_complete_like_cpp(true);
        player.set_currencies_loaded_like_cpp(true);
        player
            .unit_mut()
            .subsystems_mut()
            .spells
            .history
            .cooldowns_loaded = true;
        player
            .unit_mut()
            .subsystems_mut()
            .spells
            .history
            .charges_loaded = true;
        player.unit_mut().subsystems_mut().control.unit_moved_by_me = Some(player_guid);
        map.map_mut()
            .insert_map_object_record(MapObjectRecord::new_player(player).unwrap())
            .unwrap();
        for (idx, (go_guid, entry, go_type, pos)) in spawns.iter().enumerate() {
            let mut go = GameObject::new();
            go.world_mut().object_mut().create(*go_guid);
            go.world_mut().set_map(571, 0).unwrap();
            go.world_mut().relocate(*pos);
            go.world_mut().object_mut().add_to_world();
            go.set_go_type(*go_type);
            go.world_mut().object_mut().set_entry(*entry);
            go.set_spawn_id(700_000 + idx as u64);
            go.set_represented_gameobject_data_present_like_cpp(true);
            go.set_loot_state(LootState::Ready, None);
            map.map_mut()
                .insert_map_object_record(MapObjectRecord::new_game_object(go).unwrap())
                .unwrap();
        }
        mgr.adopt_active_player_like_cpp(player_guid).unwrap()
    };

    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(player_guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 571;
        for (go_guid, _, _, _) in &spawns {
            core.client_visible_guids_like_cpp.insert(*go_guid);
        }
    }
    session.set_state(SessionState::LoggedIn);

    session.set_map_store(Arc::new(MapStore::from_entries([
        MapEntry {
            id: 571,
            instance_type: 0,
            expansion_id: 2,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
        MapEntry {
            id: 1,
            instance_type: 0,
            expansion_id: 0,
            parent_map_id: -1,
            cosmetic_parent_map_id: -1,
            flags1: 0,
            flags2: 0,
        },
    ])));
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

    let specs = [
        (
            1u32,
            TELEPORT_ORGRIMMAR_SPELL_ID,
            SPELL_EFFECT_TELEPORT_UNITS,
            0i32,
            TARGET_DEST_DB,
        ),
        (
            2,
            DALARAN_CRYSTAL_SPELL_ID,
            SPELL_EFFECT_TELEPORT_UNITS,
            0,
            TARGET_DEST_DB,
        ),
        (
            3,
            GOOBER_TELEPORT_SPELL_ID,
            SPELL_EFFECT_TELEPORT_UNITS,
            0,
            TARGET_DEST_DB,
        ),
        (4, SPELLCASTER_HEAL_SPELL_ID, SPELL_EFFECT_HEAL, 120, 1),
        (5, TRAP_HEAL_SPELL_ID, SPELL_EFFECT_HEAL, 75, 1),
    ];

    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|(_, sid, ..)| (*sid as u32, 0)),
    );
    let mut categories = Vec::new();
    let mut miscs = Vec::new();
    let mut effects = Vec::new();
    let mut cooldowns = Vec::new();
    for (idx, sid, eff, bp, target1) in specs {
        spell_store.insert(sid, make_spell_info(sid, eff, bp, target1));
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
            effect: eff,
            effect_amplitude: 0.0,
            effect_attributes: 0,
            effect_aura: 0,
            effect_aura_period: 0,
            effect_base_points: bp,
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
            implicit_target: [target1 as i16, 0],
            spell_id: sid as u32,
        });
        cooldowns.push(SpellCooldownsEntry {
            id: idx,
            difficulty_id: 0,
            category_recovery_time: 0,
            recovery_time: 0,
            spell_id: sid as u32,
            ..Default::default()
        });
    }
    let effective = EffectiveCoreSpellDb2StoresLikeCpp::new(
        SpellCategoriesStore::from_entries(categories),
        SpellMiscStore::from_entries(miscs),
        SpellEffectDb2Store::from_entries(effects),
        SpellShapeshiftStore::from_entries([]),
        SpellInterruptsStore::from_entries([]),
        SpellCastTimesStore::from_entries([]),
        SpellCooldownsStore::from_entries(cooldowns),
        SpellCastingRequirementsStore::from_entries([]),
        SpellPowerStore::from_entries([]),
        SpellPowerDifficultyStore::from_entries([]),
    );
    spell_store = spell_store.hydrate_effective_core_db2_like_cpp(effective);
    spell_store.install_effective_cast_costs_like_cpp(
        SpellCastCostStoreLikeCpp::from_effective_rows_like_cpp([], []),
    );

    let target_positions = SpellTargetPositionStoreLikeCpp::from_rows_like_cpp(
        [
            SpellTargetPositionRowLikeCpp {
                spell_id: TELEPORT_ORGRIMMAR_SPELL_ID as u32,
                effect_index: 0,
                target_map_id: 1,
                x: 1776.5,
                y: -4338.8,
                z: -7.48,
                orientation: Some(1.0),
            },
            SpellTargetPositionRowLikeCpp {
                spell_id: DALARAN_CRYSTAL_SPELL_ID as u32,
                effect_index: 0,
                target_map_id: 571,
                x: 5808.0,
                y: 590.0,
                z: 662.0,
                orientation: Some(2.0),
            },
            SpellTargetPositionRowLikeCpp {
                spell_id: GOOBER_TELEPORT_SPELL_ID as u32,
                effect_index: 0,
                target_map_id: 571,
                x: 5900.0,
                y: 650.0,
                z: 665.0,
                orientation: Some(1.5),
            },
        ],
        &spell_store,
        |_| true,
    );

    session.set_spell_store(Arc::new(spell_store));
    session.set_spell_chain_store(Arc::new(SpellChainStoreLikeCpp::default()));
    session.set_spell_group_store(Arc::new(SpellGroupStoreLikeCpp::default()));
    session.set_spell_group_stack_rule_store(Arc::new(SpellGroupStackRuleStoreLikeCpp::default()));
    session.set_spell_target_position_store(Arc::new(target_positions));
    assert!(wow_world_spell::set_player_aura_authority_complete_like_cpp(&mut session, true));

    let mut catalogs = SessionHandlerCatalogsLikeCpp::default();
    catalogs.object_mgr = Arc::new(ObjectMgrCatalogsLikeCpp {
        creature: Arc::new(CreatureQueryCatalogLikeCpp::default()),
        gameobject: Arc::new(GameObjectQueryCatalogLikeCpp::from_rows_like_cpp(
            go_templates,
            [],
        )),
        gameobject_quest_items: Arc::new(GameObjectQuestItemStoreLikeCpp::default()),
        page_text: Arc::new(PageTextCatalogLikeCpp::default()),
    });

    GameObjectUseFixture {
        session,
        catalogs,
        manager,
        send_rx,
        player_guid,
    }
}

fn game_obj_use_packet(guid: ObjectGuid) -> WorldPacket {
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&guid);
    pkt
}

async fn dispatch_game_obj_use(fixture: &mut GameObjectUseFixture, guid: ObjectGuid) {
    let entry = registered_handler_entries_like_cpp()
        .find(|entry| entry.opcode == ClientOpcodes::GameObjUse)
        .expect("GameObjUse must be registered in the production dispatch table");
    let pkt = game_obj_use_packet(guid);
    (entry.handler)(&mut fixture.session, &fixture.catalogs, pkt).await;
}

fn drain_opcodes(rx: &flume::Receiver<Vec<u8>>) -> Vec<u16> {
    let mut out = Vec::new();
    while let Ok(bytes) = rx.try_recv() {
        if bytes.len() >= 2 {
            out.push(u16::from_le_bytes([bytes[0], bytes[1]]));
        }
    }
    out
}

fn player_health(fixture: &GameObjectUseFixture) -> u64 {
    let guard = fixture.manager.lock().unwrap();
    let map = guard.find_map(571, 0).unwrap().map();
    map.get_typed_player(fixture.player_guid)
        .unwrap()
        .unit()
        .data()
        .health
}

fn make_go_template(
    entry: u32,
    go_type: u32,
    name: &str,
    data: [i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP],
    script_name: &str,
) -> GameObjectQueryTemplateLikeCpp {
    GameObjectQueryTemplateLikeCpp {
        entry,
        go_type: go_type as i32,
        display_id: 4395,
        name: name.to_string(),
        icon_name: String::new(),
        cast_bar_caption: String::new(),
        unk_string: String::new(),
        size: 1.0,
        data,
        content_tuning_id: 0,
        min_money: 0,
        max_money: 0,
        script_name: script_name.to_string(),
    }
}

#[tokio::test]
async fn dalaran_to_orgrimmar_go_generic_portal_teleports_player_across_maps_like_cpp() {
    let portal_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        571,
        0,
        DALARAN_PORTAL_TO_ORGRIMMAR_ENTRY,
        1,
    );
    let mut data = [0_i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP];
    // Exact TDB 343.24081 row for 191009 (Dalaran Portal to Orgrimmar):
    // type = 10 (GOOBER), Data10 = 0, Data19 = 1, Data20 = 17609, ScriptName = go_generic_portal.
    data[19] = 1;
    data[20] = TELEPORT_ORGRIMMAR_SPELL_ID;
    let template = make_go_template(
        DALARAN_PORTAL_TO_ORGRIMMAR_ENTRY,
        GAMEOBJECT_TYPE_GOOBER,
        "Dalaran Portal to Orgrimmar",
        data,
        "go_generic_portal",
    );
    let mut fixture = build_fixture(
        vec![template],
        vec![(
            portal_guid,
            DALARAN_PORTAL_TO_ORGRIMMAR_ENTRY,
            GAMEOBJECT_TYPE_GOOBER as u8,
            Position::new(5808.5, 588.35, 661.51, 0.0),
        )],
    );

    dispatch_game_obj_use(&mut fixture, portal_guid).await;

    let opcodes = drain_opcodes(&fixture.send_rx);
    assert!(
        opcodes.contains(&(ServerOpcodes::SpellGo as u16)),
        "Dalaran portal must execute its teleport spell and emit SMSG_SPELL_GO, got {opcodes:#x?}"
    );
    assert!(
        opcodes.contains(&(ServerOpcodes::TransferPending as u16)),
        "Cross-map Dalaran -> Orgrimmar portal must initiate SMSG_TRANSFER_PENDING (map 1), got {opcodes:#x?}"
    );
    assert!(
        !opcodes.contains(&(ServerOpcodes::GossipMessage as u16)),
        "go_generic_portal must not open an empty gossip menu for Data19 = 1"
    );
}

#[tokio::test]
async fn spellcaster_executes_live_spell_and_blocks_reuse_after_charges_deplete_like_cpp() {
    let caster_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        571,
        0,
        SPELLCASTER_HEAL_ENTRY,
        2,
    );
    let mut data = [0_i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP];
    data[0] = SPELLCASTER_HEAL_SPELL_ID; // spellCaster.spell
    data[1] = 1; // spellCaster.charges = 1
    data[2] = 0; // spellCaster.partyOnly = false
    let template = make_go_template(
        SPELLCASTER_HEAL_ENTRY,
        GAMEOBJECT_TYPE_SPELLCASTER,
        "Healing Shrine",
        data,
        "",
    );
    let mut fixture = build_fixture(
        vec![template],
        vec![(
            caster_guid,
            SPELLCASTER_HEAL_ENTRY,
            GAMEOBJECT_TYPE_SPELLCASTER as u8,
            Position::new(5808.0, 589.0, 661.51, 0.0),
        )],
    );

    assert_eq!(player_health(&fixture), 200);
    dispatch_game_obj_use(&mut fixture, caster_guid).await;
    let first_opcodes = drain_opcodes(&fixture.send_rx);
    assert!(
        first_opcodes.contains(&(ServerOpcodes::SpellGo as u16)),
        "SPELLCASTER GO must execute its spell via SMSG_SPELL_GO, got {first_opcodes:#x?}"
    );
    assert_eq!(
        player_health(&fixture),
        320,
        "SPELLCASTER healing spell must increase canonical player HP from 200 to 320"
    );

    // Tick GameObject update so max_charges = 1 transitions to GO_JUST_DEACTIVATED.
    wow_world_entities::tick_represented_gameobject_update_like_cpp(&mut fixture.session);
    let _ = drain_opcodes(&fixture.send_rx);

    // Reusing the depleted SPELLCASTER GO must be rejected.
    dispatch_game_obj_use(&mut fixture, caster_guid).await;
    let second_opcodes = drain_opcodes(&fixture.send_rx);
    assert!(
        !second_opcodes.contains(&(ServerOpcodes::SpellGo as u16)),
        "Depleted SPELLCASTER GO must not fire a second SpellGo, got {second_opcodes:#x?}"
    );
    assert_eq!(
        player_health(&fixture),
        320,
        "Depleted SPELLCASTER GO must not heal again"
    );
}

#[tokio::test]
async fn goober_gameobject_caster_and_dalaran_crystal_script_gate_work_like_cpp() {
    let goober_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        571,
        0,
        GOOBER_TELEPORT_ENTRY,
        3,
    );
    let crystal_guid = ObjectGuid::create_world_object(
        HighGuid::GameObject,
        0,
        1,
        571,
        0,
        DALARAN_CRYSTAL_ENTRY,
        4,
    );

    let mut goober_data = [0_i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP];
    goober_data[10] = GOOBER_TELEPORT_SPELL_ID; // goober.spell
    goober_data[23] = 0; // playerCast = false -> caster == GameObject
    let goober_tpl = make_go_template(
        GOOBER_TELEPORT_ENTRY,
        GAMEOBJECT_TYPE_GOOBER,
        "Naxxramas Portal",
        goober_data,
        "",
    );

    let mut crystal_data = [0_i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP];
    crystal_data[10] = DALARAN_CRYSTAL_SPELL_ID;
    crystal_data[23] = 0;
    let crystal_tpl = make_go_template(
        DALARAN_CRYSTAL_ENTRY,
        GAMEOBJECT_TYPE_GOOBER,
        "Teleport to Dalaran Crystal",
        crystal_data,
        "go_tele_to_dalaran_crystal",
    );

    let mut fixture = build_fixture(
        vec![goober_tpl, crystal_tpl],
        vec![
            (
                goober_guid,
                GOOBER_TELEPORT_ENTRY,
                GAMEOBJECT_TYPE_GOOBER as u8,
                Position::new(5808.2, 588.35, 661.51, 0.0),
            ),
            (
                crystal_guid,
                DALARAN_CRYSTAL_ENTRY,
                GAMEOBJECT_TYPE_GOOBER as u8,
                Position::new(5808.5, 588.35, 661.51, 0.0),
            ),
        ],
    );

    // 1. Without rewarded quest 12845, go_tele_to_dalaran_crystal blocks teleport.
    dispatch_game_obj_use(&mut fixture, crystal_guid).await;
    let blocked_opcodes = drain_opcodes(&fixture.send_rx);
    assert!(
        !blocked_opcodes.contains(&(ServerOpcodes::SpellGo as u16)),
        "go_tele_to_dalaran_crystal must block players without quest 12845, got {blocked_opcodes:#x?}"
    );

    // 2. Grant quest 12845 reward and retry -> GOOBER casts 54620 as GameObject caster.
    {
        let mut guard = fixture.manager.lock().unwrap();
        let map = guard.find_map_mut(571, 0).unwrap().map_mut();
        map.get_typed_player_mut(fixture.player_guid)
            .unwrap()
            .gameplay_state_mut()
            .quests
            .set_rewarded_like_cpp(QUEST_TELE_CRYSTAL_FLAG, true);
    }
    dispatch_game_obj_use(&mut fixture, crystal_guid).await;
    let allowed_opcodes = drain_opcodes(&fixture.send_rx);
    assert!(
        allowed_opcodes.contains(&(ServerOpcodes::SpellGo as u16)),
        "go_tele_to_dalaran_crystal must cast spell 54620 after quest 12845 is rewarded, got {allowed_opcodes:#x?}"
    );
    assert!(
        allowed_opcodes.contains(&(ServerOpcodes::MoveTeleport as u16)),
        "Same-map GOOBER GameObject-caster teleport must send SMSG_MOVE_TELEPORT, got {allowed_opcodes:#x?}"
    );

    // 3. Standard GOOBER with playerCast=false resolves TARGET_DEST_DB with GameObject caster and teleports.
    dispatch_game_obj_use(&mut fixture, goober_guid).await;
    let goober_opcodes = drain_opcodes(&fixture.send_rx);
    assert!(
        goober_opcodes.contains(&(ServerOpcodes::SpellGo as u16)),
        "Standard GOOBER spell must fire SMSG_SPELL_GO, got {goober_opcodes:#x?}"
    );
    assert!(
        goober_opcodes.contains(&(ServerOpcodes::MoveTeleport as u16)),
        "Standard GOOBER same-map teleport must send SMSG_MOVE_TELEPORT, got {goober_opcodes:#x?}"
    );
}

#[tokio::test]
async fn trap_gameobject_use_executes_spell_with_gameobject_caster_like_cpp() {
    let trap_guid =
        ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 571, 0, TRAP_HEAL_ENTRY, 5);
    let mut data = [0_i32; WORLD_QUERY_GAMEOBJECT_DATA_COUNT_LIKE_CPP];
    data[2] = 5; // trap.radius
    data[3] = TRAP_HEAL_SPELL_ID; // trap.spell
    data[4] = 1; // trap.charges
    data[5] = 4; // trap.cooldown
    let template = make_go_template(
        TRAP_HEAL_ENTRY,
        GAMEOBJECT_TYPE_TRAP,
        "Restorative Trap",
        data,
        "",
    );
    let mut fixture = build_fixture(
        vec![template],
        vec![(
            trap_guid,
            TRAP_HEAL_ENTRY,
            GAMEOBJECT_TYPE_TRAP as u8,
            Position::new(5808.0, 588.5, 661.51, 0.0),
        )],
    );

    assert_eq!(player_health(&fixture), 200);
    dispatch_game_obj_use(&mut fixture, trap_guid).await;
    let opcodes = drain_opcodes(&fixture.send_rx);
    assert!(
        opcodes.contains(&(ServerOpcodes::SpellGo as u16)),
        "GAMEOBJECT_TYPE_TRAP must execute its spell via SMSG_SPELL_GO, got {opcodes:#x?}"
    );
    assert_eq!(
        player_health(&fixture),
        275,
        "Trap heal spell must update canonical player HP from 200 to 275"
    );
}
