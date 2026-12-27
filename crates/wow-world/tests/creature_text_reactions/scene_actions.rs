// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! End-to-end delivery tests for `SMART_ACTION_SCENE_PLAY` (`129`) and
//! `SMART_ACTION_SCENE_CANCEL` (`130`) (`L7` / `#48`).

use wow_ai::{
    SmartActionType, SmartEventType, SmartScriptHolder, SmartScriptStore, SmartScriptType,
    SmartTargetType,
};
use wow_data::{
    Db2IdStore, SceneTemplateRowLikeCpp, SceneTemplateStoreLikeCpp, ScriptNameInternerLikeCpp,
};
use wow_world_core::session::mailbox::CreatureAttackStartLikeCppCommand;
use wow_world_creature::{
    AdmittedCreatureCombatPhasesOutcomeLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionOwnerLikeCpp, run_admitted_creature_smart_scripts_like_cpp,
};

use super::*;

#[test]
fn smart_scene_play_and_cancel_deliver_instance_packets_and_validate_package() {
    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let registry = PlayerRegistry::new();
    registry.bind_canonical_map_manager(Arc::clone(&manager));
    let p1 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9501),
        "Viewer",
        "enUS",
        1,
        0,
        Position::new(4.0, 5.0, 6.0, 1.5),
        0,
        0,
        false,
    );
    let p2 = register_player(
        &manager,
        &registry,
        ObjectGuid::create_player(1, 9502),
        "Other",
        "enUS",
        1,
        0,
        Position::new(2.0, 0.0, 0.0, 0.0),
        0,
        0,
        false,
    );
    let c_guid = ObjectGuid::create_creature_like_cpp(0, 0, 99_501, 99_501);
    {
        let mut mgr = manager.lock().unwrap();
        let mut c = Creature::new(false);
        c.unit_mut().world_mut().object_mut().create(c_guid);
        c.unit_mut().world_mut().object_mut().set_entry(99_501);
        c.unit_mut().world_mut().set_map(0, 0).unwrap();
        c.unit_mut()
            .world_mut()
            .relocate(Position::new(1.0, 0.0, 0.0, 0.0));
        mgr.create_world_map(0, 0)
            .map_mut()
            .add_map_object_record_to_map_like_cpp(MapObjectRecord::new_creature(c).unwrap())
            .unwrap();
    }
    let row = |id: u32, act: SmartActionType, scene_id: u32| SmartScriptHolder {
        entry_or_guid: 99_501,
        source_type: SmartScriptType::Creature,
        event_id: id,
        link: 0,
        difficulties: Vec::new(),
        event_type: SmartEventType::Aggro as u8,
        event_phase_mask: 0,
        event_chance: 100,
        event_flags: 0,
        event_params: [0; 5],
        event_param_string: String::new(),
        action_type: act as u8,
        action_params: [scene_id, 0, 0, 0, 0, 0, 0],
        target_type: SmartTargetType::ActionInvoker as u8,
        target_params: [0; 4],
        target_x: 0.0,
        target_y: 0.0,
        target_z: 0.0,
        target_o: 0.0,
    };
    let scripts = Arc::new(SmartScriptStore::from_rows(vec![
        row(1, SmartActionType::ScenePlay, 77),  // valid -> instance 1
        row(2, SmartActionType::ScenePlay, 78),  // missing SceneScriptPackage -> ignored
        row(3, SmartActionType::ScenePlay, 999), // missing template -> ignored
        row(4, SmartActionType::ScenePlay, 77),  // valid -> instance 2
        row(5, SmartActionType::SceneCancel, 77), // cancels 1 and 2
    ]));
    let mut interner = ScriptNameInternerLikeCpp::default();
    let templates = Arc::new(
        SceneTemplateStoreLikeCpp::from_rows_like_cpp(
            [
                SceneTemplateRowLikeCpp {
                    scene_id: 77,
                    flags: 0x0A,
                    script_package_id: 500,
                    encrypted: 1,
                    script_name: String::new(),
                },
                SceneTemplateRowLikeCpp {
                    scene_id: 78,
                    flags: 0,
                    script_package_id: 501,
                    encrypted: 0,
                    script_name: String::new(),
                },
            ],
            &mut interner,
        )
        .store,
    );
    let packages = Arc::new(Db2IdStore::from_ids("SceneScriptPackage", [500]));
    let catalogs = CreatureTextCatalogsLikeCpp::default()
        .with_smart_scripts_like_cpp(scripts)
        .with_scene_stores_like_cpp(templates, packages);

    let out = AdmittedCreatureCombatPhasesOutcomeLikeCpp {
        admission: CreatureExecutionAdmissionLikeCpp::Admitted,
        owner: CreatureExecutionOwnerLikeCpp::CanonicalAdmitted,
        clock_advanced_ms: 0,
        admitted_diff_ms: 0,
        admitted_creatures: vec![(0, 0, c_guid)],
        player_melee: Default::default(),
        lifecycle: Default::default(),
        movement: Default::default(),
        aggro: Default::default(),
        aggro_committed_starts: vec![CreatureAttackStartLikeCppCommand {
            attacker_guid: c_guid,
            victim_guid: p1.guid,
            previous_victim_guid: None,
            map_id: 0,
            instance_id: 0,
            packet_already_broadcast: false,
        }],
        aggro_committed_stops: Vec::new(),
        spell_phase_executed: false,
        spell: Default::default(),
        melee: Default::default(),
    };
    let summary = run_admitted_creature_smart_scripts_like_cpp(
        &out,
        &catalogs,
        &manager,
        &registry,
        |_| None,
        None,
    );
    assert_eq!(summary.packets_delivered, 4);
    assert!(drain_packets(&p2.send_rx).is_empty());

    let pkts = drain_packets(&p1.send_rx);
    assert_eq!(pkts.len(), 4);
    assert_eq!(pkts[0].0, ServerOpcodes::PlayScene as u16);
    assert_eq!(pkts[1].0, ServerOpcodes::PlayScene as u16);
    assert_eq!(pkts[2].0, ServerOpcodes::CancelScene as u16);
    assert_eq!(pkts[3].0, ServerOpcodes::CancelScene as u16);

    let mut p_play = WorldPacket::from_bytes(&pkts[0].1);
    assert_eq!(p_play.read_int32().unwrap(), 77);
    assert_eq!(p_play.read_uint32().unwrap(), 0x0A);
    assert_eq!(p_play.read_uint32().unwrap(), 1);
    assert_eq!(p_play.read_int32().unwrap(), 500);
    let _transport = p_play.read_packed_guid().unwrap();
    assert_eq!(p_play.read_float().unwrap(), 4.0);
    assert_eq!(p_play.read_float().unwrap(), 5.0);
    assert_eq!(p_play.read_float().unwrap(), 6.0);
    assert_eq!(p_play.read_float().unwrap(), 1.5);
    assert!(p_play.read_bit().unwrap());

    let mut p_play2 = WorldPacket::from_bytes(&pkts[1].1);
    let _ = (p_play2.read_int32(), p_play2.read_uint32());
    assert_eq!(p_play2.read_uint32().unwrap(), 2);

    assert_eq!(WorldPacket::from_bytes(&pkts[2].1).read_int32().unwrap(), 1);
    assert_eq!(WorldPacket::from_bytes(&pkts[3].1).read_int32().unwrap(), 2);
    let active_after = manager
        .lock()
        .unwrap()
        .find_map(0, 0)
        .unwrap()
        .map()
        .get_typed_player(ObjectGuid::create_player(1, 9501))
        .unwrap()
        .gameplay_state()
        .scenes
        .active_count_like_cpp();
    assert_eq!(active_after, 0);
}

#[test]
fn p2_105_handle_play_scene_aura_apply_refresh_missing_remove_and_client_complete() {
    use wow_data::spell::aura_types::SPELL_AURA_PLAY_SCENE;
    use wow_data::spell_db2::{
        SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry,
        SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
        SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
        SpellPowerStore, SpellShapeshiftStore,
    };
    use wow_data::{
        DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellEffectInfo, SpellInfo,
    };
    use wow_map::MapKey;
    use wow_session::SessionConnection;
    use wow_world::session::{WorldSession, registry::build_dispatch_table};
    use wow_world_application::player_aura_application_cx_like_cpp;
    use wow_world_core::session::state::SessionFixtures;
    use wow_world_core::session::{
        HubMut, SessionCatalogs, SessionCore, SessionState, SessionWorldConfig,
    };
    use wow_world_inventory::InventoryState;
    use wow_world_loot::LootState;
    use wow_world_quest::{QuestItemStorageHostLikeCpp, SessionQuestState};
    use wow_world_spell::SessionSpellState;

    let mut scripts = ScriptNameInternerLikeCpp::default();
    let templates = Arc::new(
        SceneTemplateStoreLikeCpp::from_rows_like_cpp(
            [
                SceneTemplateRowLikeCpp {
                    scene_id: 77,
                    flags: 0x0A,
                    script_package_id: 500,
                    encrypted: 1,
                    script_name: String::new(),
                },
                SceneTemplateRowLikeCpp {
                    scene_id: 78,
                    flags: 0,
                    script_package_id: 999, // missing from SceneScriptPackage.db2
                    encrypted: 0,
                    script_name: String::new(),
                },
            ],
            &mut scripts,
        )
        .store,
    );
    let packages = Arc::new(Db2IdStore::from_ids("SceneScriptPackage.db2", [500]));

    // Verify `wow_world::install_scene_stores_like_cpp` installs both stores onto `WorldSession`.
    {
        let (_ptx, prx) = flume::bounded(4);
        let (stx, _srx) = flume::unbounded();
        let mut session = WorldSession::new(
            1,
            "SceneInstall".into(),
            0,
            2,
            2,
            54261,
            vec![],
            "enUS".into(),
            prx,
            stx,
            build_dispatch_table(),
        );
        wow_world::install_scene_stores_like_cpp(
            &mut session,
            Arc::clone(&templates),
            Arc::clone(&packages),
        );
        assert!(session.catalogs_mut().scene_template_store.is_some());
        assert!(session.catalogs_mut().scene_script_package_store.is_some());
    }

    let mk_spell = |spell_id: i32, scene_id: i32| SpellInfo {
        spell_id,
        cast_time_ms: 0,
        cooldown_ms: 0,
        recovery_time_ms: 0,
        effect_type: 6,
        effect_base_points: 0,
        effect_bonus_coefficient: 0.0,
        aura_type: Some(SPELL_AURA_PLAY_SCENE),
        display_flags: 0,
        requires_spell_focus: 0,
        power_costs: Vec::new(),
        effects: vec![SpellEffectInfo {
            effect_index: 0,
            effect: 6,
            effect_aura: SPELL_AURA_PLAY_SCENE,
            effect_misc_value_1: scene_id,
            ..Default::default()
        }],
    };
    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (105_001, 0),
        (105_002, 0),
        (105_003, 0),
    ]);
    let mut categories = Vec::new();
    let mut misc = Vec::new();
    let mut db2_effects = Vec::new();
    for (idx, (spell_id, scene_id)) in [(105_001, 77), (105_002, 78), (105_003, 999)]
        .into_iter()
        .enumerate()
    {
        let row_id = (idx + 1) as u32;
        spell_store.insert(spell_id, mk_spell(spell_id, scene_id));
        categories.push(SpellCategoriesEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        misc.push(SpellMiscEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            attributes: [0; 15],
            casting_time_index: 0,
            duration_index: 0,
            range_index: 1,
            school_mask: 1,
            ..Default::default()
        });
        db2_effects.push(SpellEffectDb2Entry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: 0,
            effect: 6,
            effect_aura: SPELL_AURA_PLAY_SCENE as i16,
            effect_amplitude: 0.0,
            effect_attributes: 0,
            effect_aura_period: 0,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 0.0,
            effect_chain_targets: 0,
            effect_item_type: 0,
            effect_mechanic: 0,
            effect_points_per_resource: 0.0,
            effect_pos_facing: 0.0,
            effect_real_points_per_level: 0.0,
            effect_trigger_spell: 0,
            bonus_coefficient_from_ap: 0.0,
            pvp_multiplier: 1.0,
            coefficient: 0.0,
            variance: 0.0,
            resource_coefficient: 0.0,
            group_size_base_points_coefficient: 0.0,
            effect_base_points: 0,
            effect_die_sides: 0,
            effect_misc_value: [scene_id, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [1, 0],
        });
    }
    let spell_store = Arc::new(spell_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(misc),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let guid = ObjectGuid::create_player(1, 10_501);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(1.0, 2.0, 3.0, 0.5))
            .unwrap();
        h
    };
    let (_input, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::bounded(8);
    let mut core = SessionCore::new_for_world_session_like_cpp(
        1,
        "SceneAura".into(),
        0,
        2,
        2,
        54261,
        "enUS".into(),
        command_tx,
        command_rx,
        SessionConnection::new(send_tx, packet_rx),
        Vec::new(),
    );
    core.player_guid = Some(guid);
    core.player_handle_like_cpp = Some(handle);
    core.current_map_id = 0;
    core.state = SessionState::LoggedIn;
    core.canonical_map_manager = Some(Arc::clone(&manager));

    let mut catalogs = SessionCatalogs::default();
    catalogs.spell_catalogs.spell_store = Some(spell_store);
    catalogs.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    catalogs.scene_template_store = Some(templates);
    catalogs.scene_script_package_store = Some(packages);
    let config = SessionWorldConfig::default();
    let mut fixtures = SessionFixtures::default();
    let mut spell_state = SessionSpellState::new_like_cpp();
    let mut inventory = InventoryState::new_like_cpp();
    let loot = LootState::new_like_cpp();
    let quest_state = SessionQuestState::new();

    let active_scenes = |mgr: &Arc<Mutex<MapManager>>| {
        mgr.lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| {
                p.gameplay_state().scenes.active_count_like_cpp()
            })
            .unwrap()
    };

    macro_rules! with_cx {
        ($cx:ident => $body:expr) => {{
            let hub = HubMut {
                core: &mut core,
                catalogs: &catalogs,
                config: &config,
                fixtures: &mut fixtures,
            };
            let mut $cx = player_aura_application_cx_like_cpp(
                hub,
                &mut spell_state,
                &mut inventory,
                &loot,
                &quest_state,
                false,
            );
            $body
        }};
    }

    // 1. Missing template & missing package apply aura with NO PlayScene.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_002, guid, 10_000, 1, 1).unwrap());
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_003, guid, 10_000, 1, 1).unwrap());
    let pkts = drain_packets(&send_rx);
    assert!(
        !pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PlayScene as u16)
    );
    assert_eq!(active_scenes(&manager), 0);

    // 2. Valid apply sends AuraUpdate + PlayScene (instance 1) and records active scene.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_001, guid, 10_000, 1, 1).unwrap());
    let pkts = drain_packets(&send_rx);
    assert_eq!(
        pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::AuraUpdate as u16,
            ServerOpcodes::PlayScene as u16
        ]
    );
    let mut r = WorldPacket::from_bytes(&pkts[1].1);
    assert_eq!(r.read_int32().unwrap(), 77);
    assert_eq!(r.read_uint32().unwrap(), 0x0A);
    assert_eq!(r.read_uint32().unwrap(), 1);
    assert_eq!(r.read_int32().unwrap(), 500);
    assert_eq!(r.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
    assert_eq!(
        (
            r.read_float().unwrap(),
            r.read_float().unwrap(),
            r.read_float().unwrap(),
            r.read_float().unwrap()
        ),
        (1.0, 2.0, 3.0, 0.5)
    );
    assert!(r.read_bit().unwrap());
    assert_eq!(active_scenes(&manager), 1);

    // 3. Refresh is a no-op for PlayScene (no duplicate PlayScene or allocation).
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_001, guid, 10_000, 1, 1).unwrap());
    let pkts = drain_packets(&send_rx);
    assert_eq!(
        pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![ServerOpcodes::AuraUpdate as u16]
    );
    assert_eq!(active_scenes(&manager), 1);

    // 4. Remove emits AuraUpdate BEFORE CancelScene(1) and clears active scene.
    let slot_valid = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .iter()
                .find(|(_, a)| a.spell_id == 105_001)
                .map(|(&s, _)| s)
                .unwrap()
        })
        .unwrap();
    with_cx!(cx => cx.remove_aura_like_cpp(slot_valid).unwrap());
    let pkts = drain_packets(&send_rx);
    let aura_pos = pkts
        .iter()
        .position(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16)
        .unwrap();
    let cancel_pos = pkts
        .iter()
        .position(|(op, _)| *op == ServerOpcodes::CancelScene as u16)
        .unwrap();
    assert!(aura_pos < cancel_pos);
    assert_eq!(
        WorldPacket::from_bytes(&pkts[cancel_pos].1)
            .read_int32()
            .unwrap(),
        1
    );
    assert_eq!(active_scenes(&manager), 0);

    // 5. Re-apply (instance 2), complete client-side first, then remove aura -> no double CancelScene.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_001, guid, 10_000, 1, 1).unwrap());
    let _ = drain_packets(&send_rx);
    assert_eq!(active_scenes(&manager), 1);
    let done = manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.gameplay_state_mut().scenes.complete_like_cpp(2)
        })
        .unwrap();
    assert!(done.is_some());
    assert_eq!(active_scenes(&manager), 0);
    let slot_valid2 = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .iter()
                .find(|(_, a)| a.spell_id == 105_001)
                .map(|(&s, _)| s)
                .unwrap()
        })
        .unwrap();
    with_cx!(cx => cx.remove_aura_like_cpp(slot_valid2).unwrap());
    let pkts = drain_packets(&send_rx);
    assert!(
        pkts.iter()
            .any(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16)
    );
    assert!(
        !pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CancelScene as u16)
    );

    // 6. Non-vehicle transport GUID is forwarded; vehicle flag suppresses it (`SceneMgr.cpp:66-67`).
    let boat_guid = ObjectGuid::create_world_object(HighGuid::GameObject, 0, 1, 0, 0, 176_231, 9);
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.gameplay_state_mut().transport = Some(wow_entities::PlayerTransportState {
                guid: boat_guid,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                orientation: 0.0,
                seat: 0,
                time: 0,
                prev_time: None,
                vehicle_id: None,
            });
        })
        .unwrap();
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_001, guid, 10_000, 1, 1).unwrap());
    let pkts = drain_packets(&send_rx);
    let play_boat = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PlayScene as u16)
        .unwrap();
    let mut rb = WorldPacket::from_bytes(&play_boat.1);
    let _ = (
        rb.read_int32(),
        rb.read_uint32(),
        rb.read_uint32(),
        rb.read_int32(),
    );
    assert_eq!(rb.read_packed_guid().unwrap(), boat_guid);
    let slot_boat = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .iter()
                .find(|(_, a)| a.spell_id == 105_001)
                .map(|(&s, _)| s)
                .unwrap()
        })
        .unwrap();
    with_cx!(cx => cx.remove_aura_like_cpp(slot_boat).unwrap());
    let _ = drain_packets(&send_rx);
    manager
        .lock()
        .unwrap()
        .with_player_mut_like_cpp(handle, |p| {
            p.gameplay_state_mut()
                .transport
                .as_mut()
                .unwrap()
                .vehicle_id = Some(444);
        })
        .unwrap();
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_001, guid, 10_000, 1, 1).unwrap());
    let pkts = drain_packets(&send_rx);
    let play_veh = pkts
        .iter()
        .find(|(op, _)| *op == ServerOpcodes::PlayScene as u16)
        .unwrap();
    let mut rv = WorldPacket::from_bytes(&play_veh.1);
    let _ = (
        rv.read_int32(),
        rv.read_uint32(),
        rv.read_uint32(),
        rv.read_int32(),
    );
    assert_eq!(rv.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
    let slot_veh = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .iter()
                .find(|(_, a)| a.spell_id == 105_001)
                .map(|(&s, _)| s)
                .unwrap()
        })
        .unwrap();
    with_cx!(cx => cx.remove_aura_like_cpp(slot_veh).unwrap());
    let _ = drain_packets(&send_rx);

    // 7. Not logged in queues `_delayedScenes` (`SceneMgr.cpp:75-76`), offline cancel drops
    //    both active and delayed without emitting `CancelScene`, and `TriggerDelayedScenes`
    //    flushes queued `PlayScene` on login/worldport (`Player.cpp:23660`).
    core.state = SessionState::Authed;
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_001, guid, 10_000, 1, 1).unwrap());
    let pkts = drain_packets(&send_rx);
    assert!(
        !pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::PlayScene as u16)
    );
    assert_eq!(active_scenes(&manager), 1);
    let delayed_count = |mgr: &Arc<Mutex<MapManager>>| {
        mgr.lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| {
                p.gameplay_state().scenes.delayed_count_like_cpp()
            })
            .unwrap()
    };
    assert_eq!(delayed_count(&manager), 1);
    // Offline removal cancels active + delayed silently (no CancelScene before login).
    let slot_off = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            p.unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .iter()
                .find(|(_, a)| a.spell_id == 105_001)
                .map(|(&s, _)| s)
                .unwrap()
        })
        .unwrap();
    with_cx!(cx => cx.remove_aura_like_cpp(slot_off).unwrap());
    let pkts = drain_packets(&send_rx);
    assert!(
        !pkts
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::CancelScene as u16)
    );
    assert_eq!((active_scenes(&manager), delayed_count(&manager)), (0, 0));
    // Re-queue while offline, then flush via `trigger_delayed_scenes_for_core_like_cpp`.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(105_001, guid, 10_000, 1, 1).unwrap());
    let _ = drain_packets(&send_rx);
    assert_eq!((active_scenes(&manager), delayed_count(&manager)), (1, 1));
    assert_eq!(
        wow_world_core::session::trigger_delayed_scenes_for_core_like_cpp(&core),
        1
    );
    assert_eq!(delayed_count(&manager), 0);
    let flushed = drain_packets(&send_rx);
    assert_eq!(flushed.len(), 1);
    assert_eq!(flushed[0].0, ServerOpcodes::PlayScene as u16);
    assert_eq!(
        WorldPacket::from_bytes(&flushed[0].1).read_int32().unwrap(),
        77
    );
}

#[test]
fn p2_106_category_cooldown_mods_sync_negated_values_and_shift_remove() {
    use wow_data::spell::aura_types::SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN;
    use wow_data::spell_db2::{
        SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry,
        SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
        SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
        SpellPowerStore, SpellShapeshiftStore,
    };
    use wow_data::{
        DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellEffectInfo, SpellInfo,
    };
    use wow_entities::TYPEID_ACTIVE_PLAYER;
    use wow_map::MapKey;
    use wow_packet::ServerPacket;
    use wow_packet::packets::update::{
        ActivePlayerDataValuesUpdate, CategoryCooldownModValuesUpdate, PlayerDataValuesDeltaUpdate,
        UpdateObject,
    };
    use wow_session::SessionConnection;
    use wow_world_application::player_aura_application_cx_like_cpp;
    use wow_world_core::session::state::SessionFixtures;
    use wow_world_core::session::{
        HubMut, SessionCatalogs, SessionCore, SessionState, SessionWorldConfig,
    };
    use wow_world_inventory::InventoryState;
    use wow_world_loot::LootState;
    use wow_world_quest::SessionQuestState;
    use wow_world_spell::SessionSpellState;

    let specs = [
        (106_001_i32, 8_i32, -1_500_i32),
        (106_002, 9, -500),
        (106_003, 8, 1_500),
    ];
    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store(
        specs.iter().map(|&(id, _, _)| (id as u32, 0u8)),
    );
    let (mut categories, mut misc, mut db2_effects) = (Vec::new(), Vec::new(), Vec::new());
    for (idx, (spell_id, cat_id, bp)) in specs.into_iter().enumerate() {
        let row_id = (idx + 1) as u32;
        spell_store.insert(
            spell_id,
            SpellInfo {
                spell_id,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: 6,
                effect_base_points: bp,
                effect_bonus_coefficient: 0.0,
                aura_type: Some(SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: vec![SpellEffectInfo {
                    effect_index: 0,
                    effect: 6,
                    effect_aura: SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN,
                    effect_misc_value_1: cat_id,
                    effect_base_points: bp,
                    ..Default::default()
                }],
            },
        );
        categories.push(SpellCategoriesEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        });
        misc.push(SpellMiscEntry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            attributes: [0; 15],
            casting_time_index: 0,
            duration_index: 0,
            range_index: 1,
            school_mask: 1,
            ..Default::default()
        });
        db2_effects.push(SpellEffectDb2Entry {
            id: row_id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: 0,
            effect: 6,
            effect_aura: SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN as i16,
            effect_amplitude: 0.0,
            effect_attributes: 0,
            effect_aura_period: 0,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 0.0,
            effect_chain_targets: 0,
            effect_item_type: 0,
            effect_mechanic: 0,
            effect_points_per_resource: 0.0,
            effect_pos_facing: 0.0,
            effect_real_points_per_level: 0.0,
            effect_trigger_spell: 0,
            bonus_coefficient_from_ap: 0.0,
            pvp_multiplier: 1.0,
            coefficient: 0.0,
            variance: 0.0,
            resource_coefficient: 0.0,
            group_size_base_points_coefficient: 0.0,
            effect_base_points: bp,
            effect_die_sides: 0,
            effect_misc_value: [cat_id, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [1, 0],
        });
    }
    let spell_store = Arc::new(spell_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(categories),
            SpellMiscStore::from_entries(misc),
            SpellEffectDb2Store::from_entries(db2_effects),
            SpellShapeshiftStore::from_entries([]),
            SpellInterruptsStore::from_entries([]),
            SpellCastTimesStore::from_entries([]),
            SpellCooldownsStore::from_entries([]),
            SpellCastingRequirementsStore::from_entries([]),
            SpellPowerStore::from_entries([]),
            SpellPowerDifficultyStore::from_entries([]),
        ),
    ));

    let manager = Arc::new(Mutex::new(MapManager::new(300_000, 10)));
    let guid = ObjectGuid::create_player(1, 10_601);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::ZERO)
            .unwrap();
        h
    };
    let (_input, packet_rx) = flume::bounded(8);
    let (send_tx, send_rx) = flume::unbounded();
    let (command_tx, command_rx) = flume::bounded(8);
    let mut core = SessionCore::new_for_world_session_like_cpp(
        1,
        "CatCdAura".into(),
        0,
        2,
        2,
        54261,
        "enUS".into(),
        command_tx,
        command_rx,
        SessionConnection::new(send_tx, packet_rx),
        Vec::new(),
    );
    core.player_guid = Some(guid);
    core.player_handle_like_cpp = Some(handle);
    core.current_map_id = 0;
    core.state = SessionState::LoggedIn;
    core.canonical_map_manager = Some(Arc::clone(&manager));

    let mut catalogs = SessionCatalogs::default();
    catalogs.spell_catalogs.spell_store = Some(spell_store);
    catalogs.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    let config = SessionWorldConfig::default();
    let mut fixtures = SessionFixtures::default();
    let mut spell_state = SessionSpellState::new_like_cpp();
    let mut inventory = InventoryState::new_like_cpp();
    let loot = LootState::new_like_cpp();
    let quest_state = SessionQuestState::new();

    let current_mods = || {
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| {
                p.gameplay_state().category_cooldown_mods.clone()
            })
            .unwrap()
    };
    let slot_of = |sid: i32| {
        manager
            .lock()
            .unwrap()
            .with_player_like_cpp(handle, |p| {
                p.unit()
                    .subsystems()
                    .auras
                    .runtime_applications_like_cpp()
                    .iter()
                    .find(|(_, a)| a.spell_id == sid)
                    .map(|(&s, _)| s)
                    .unwrap()
            })
            .unwrap()
    };
    let expected_payload = |entries: &[(i32, i32)]| {
        let mut active = ActivePlayerDataValuesUpdate::default();
        active.active_player_data_mask[0] = (1 << 0) | (1 << 18);
        active.category_cooldown_mods = entries
            .iter()
            .map(
                |&(spell_category_id, mod_cooldown)| CategoryCooldownModValuesUpdate {
                    spell_category_id,
                    mod_cooldown,
                },
            )
            .collect();
        UpdateObject::full_player_values_update(
            guid,
            0,
            PlayerDataValuesDeltaUpdate {
                changed_object_type_mask: 1 << TYPEID_ACTIVE_PLAYER,
                active_player_data: Some(active),
                ..Default::default()
            },
        )
        .to_bytes()[2..]
            .to_vec()
    };
    macro_rules! with_cx {
        ($cx:ident => $body:expr) => {{
            let hub = HubMut {
                core: &mut core,
                catalogs: &catalogs,
                config: &config,
                fixtures: &mut fixtures,
            };
            let mut $cx = player_aura_application_cx_like_cpp(
                hub,
                &mut spell_state,
                &mut inventory,
                &loot,
                &quest_state,
                false,
            );
            $body
        }};
    }

    // 1. Apply -1500 ms -> stores negated +1500 and emits UpdateObject after AuraUpdate.
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(106_001, guid, 10_000, 1, 1).unwrap());
    assert_eq!(current_mods(), vec![(8, 1_500)]);
    let pkts = drain_packets(&send_rx);
    assert_eq!(
        pkts.iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        vec![
            ServerOpcodes::AuraUpdate as u16,
            ServerOpcodes::UpdateObject as u16
        ]
    );
    assert_eq!(pkts[1].1, expected_payload(&[(8, 1_500)]));

    // 2. Refresh is a no-op (`AURA_EFFECT_HANDLE_REAL` only).
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(106_001, guid, 10_000, 1, 1).unwrap());
    assert_eq!(current_mods(), vec![(8, 1_500)]);
    assert!(
        !drain_packets(&send_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );

    // 3. Apply cat 9 (-500) and cat 8 (+1500): add does NOT erase 0 (`Player.cpp:28618`).
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(106_002, guid, 10_000, 1, 1).unwrap());
    let _ = drain_packets(&send_rx);
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(106_003, guid, 10_000, 1, 1).unwrap());
    assert_eq!(current_mods(), vec![(8, 0), (9, 500)]);
    let pkts = drain_packets(&send_rx);
    assert_eq!(
        pkts.last().unwrap().1,
        expected_payload(&[(8, 0), (9, 500)])
    );

    // 4. Remove cat 8 (+1500) -> 0 + 1500 = 1500; remove cat 8 (-1500) -> shift-removes index 0 leaving [(9, 500)].
    let s3 = slot_of(106_003);
    with_cx!(cx => cx.remove_aura_like_cpp(s3).unwrap());
    assert_eq!(current_mods(), vec![(8, 1_500), (9, 500)]);
    let _ = drain_packets(&send_rx);

    let s1 = slot_of(106_001);
    with_cx!(cx => cx.remove_aura_like_cpp(s1).unwrap());
    assert_eq!(current_mods(), vec![(9, 500)]);
    let pkts = drain_packets(&send_rx);
    let aura_pos = pkts
        .iter()
        .position(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16)
        .unwrap();
    let upd_pos = pkts
        .iter()
        .position(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
        .unwrap();
    assert!(aura_pos < upd_pos);
    assert_eq!(pkts[upd_pos].1, expected_payload(&[(9, 500)]));

    // 5. Remove final aura -> empty dynamic field payload.
    let s2 = slot_of(106_002);
    with_cx!(cx => cx.remove_aura_like_cpp(s2).unwrap());
    assert!(current_mods().is_empty());
    assert_eq!(
        drain_packets(&send_rx).last().unwrap().1,
        expected_payload(&[])
    );

    // 6. Not logged in still mutates canonical state without emitting UpdateObject.
    core.state = SessionState::Authed;
    with_cx!(cx => cx.apply_aura_with_effect_mask_like_cpp(106_001, guid, 10_000, 1, 1).unwrap());
    assert_eq!(current_mods(), vec![(8, 1_500)]);
    assert!(
        !drain_packets(&send_rx)
            .iter()
            .any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16)
    );
}
