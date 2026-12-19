// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3

//! Integration test for pure generic multi-effect `SPELL_EFFECT_APPLY_AURA`
//! (`execution_support.rs` + `execution_auras.rs`) combining `SPELL_AURA_PLAY_SCENE`
//! (`430`) and `SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN` (`341`) through a single
//! `WorldSession` cast (`P2.111`).

use super::*;

#[tokio::test]
async fn p2_111_multi_effect_apply_aura_combines_play_scene_and_category_cooldown_mods() {
    use wow_data::spell::aura_types::{
        SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN, SPELL_AURA_PLAY_SCENE,
    };
    use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    use wow_data::spell_db2::{
        SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry,
        SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
        SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
        SpellPowerStore, SpellShapeshiftStore,
    };
    use wow_data::{
        Db2IdStore, DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SceneTemplateRowLikeCpp,
        SceneTemplateStoreLikeCpp, ScriptNameInternerLikeCpp, SpellCategoryStore,
        SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
    };
    use wow_entities::SpellCastMetadata;
    use wow_map::MapKey;
    use wow_world::session::registry::build_dispatch_table;
    use wow_world::session::{
        CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession,
    };
    use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};

    let spell_id = 111_001_i32;
    let mut spell_store =
        wow_world_test_support::spell_catalog::canonical_spell_store([(spell_id as u32, 0u8)]);
    let db2_effects = vec![
        SpellEffectDb2Entry {
            id: 1,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: 0,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: SPELL_AURA_PLAY_SCENE as i16,
            effect_aura_period: 0,
            effect_attributes: 0,
            effect_amplitude: 0.0,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 1.0,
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
            effect_misc_value: [77, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [1, 0],
        },
        SpellEffectDb2Entry {
            id: 2,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: 1,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN as i16,
            effect_aura_period: 0,
            effect_attributes: 0,
            effect_amplitude: 0.0,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 1.0,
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
            effect_base_points: -1_500,
            effect_die_sides: 0,
            effect_misc_value: [8, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [1, 0],
        },
    ];
    spell_store.insert(
        spell_id,
        SpellInfo {
            spell_id,
            cast_time_ms: 0,
            cooldown_ms: 0,
            recovery_time_ms: 0,
            effect_type: SPELL_EFFECT_APPLY_AURA,
            effect_base_points: 0,
            effect_bonus_coefficient: 0.0,
            aura_type: Some(SPELL_AURA_PLAY_SCENE),
            display_flags: 0,
            requires_spell_focus: 0,
            power_costs: Vec::new(),
            effects: vec![
                SpellEffectInfo {
                    effect_index: 0,
                    effect: SPELL_EFFECT_APPLY_AURA,
                    effect_aura: SPELL_AURA_PLAY_SCENE,
                    effect_misc_value_1: 77,
                    ..Default::default()
                },
                SpellEffectInfo {
                    effect_index: 1,
                    effect: SPELL_EFFECT_APPLY_AURA,
                    effect_aura: SPELL_AURA_MOD_SPELL_CATEGORY_COOLDOWN,
                    effect_misc_value_1: 8,
                    effect_base_points: -1_500,
                    ..Default::default()
                },
            ],
        },
    );
    let spell_store = Arc::new(spell_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries([SpellCategoriesEntry {
                id: 1,
                spell_id: spell_id as u32,
                difficulty_id: 0,
                category: 0,
                defense_type: 0,
                dispel_type: 0,
                mechanic: 0,
                prevention_type: 0,
                start_recovery_category: 0,
                charge_category: 0,
            }]),
            SpellMiscStore::from_entries([SpellMiscEntry {
                id: 1,
                attributes: [0; 15],
                difficulty_id: 0,
                casting_time_index: 0,
                duration_index: 0,
                range_index: 0,
                school_mask: 1,
                speed: 0.0,
                launch_delay: 0.0,
                min_duration: 0.0,
                spell_icon_file_data_id: 0,
                active_icon_file_data_id: 0,
                content_tuning_id: 0,
                show_future_spell_player_condition_id: 0,
                spell_id: spell_id as u32,
            }]),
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
    let guid = ObjectGuid::create_player(1, 11_101);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(1_000);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(1.0, 2.0, 3.0, 0.5))
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, srx) = flume::unbounded();
    let mut session = WorldSession::new(
        1,
        "MultiAura".into(),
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
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    }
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
    let mut interner = ScriptNameInternerLikeCpp::default();
    wow_world::install_scene_stores_like_cpp(
        &mut session,
        Arc::new(
            SceneTemplateStoreLikeCpp::from_rows_like_cpp(
                [SceneTemplateRowLikeCpp {
                    scene_id: 77,
                    flags: 0x0A,
                    script_package_id: 500,
                    encrypted: 1,
                    script_name: String::new(),
                }],
                &mut interner,
            )
            .store,
        ),
        Arc::new(Db2IdStore::from_ids("SceneScriptPackage", [500])),
    );
    session.set_state(SessionState::LoggedIn);

    let handler_catalogs = SessionHandlerCatalogsLikeCpp::default();
    let cast_res = wow_world_spell::try_cast_server_normal_player_spell_with_generator_like_cpp(
        &mut session,
        handler_catalogs.id_generators.item.as_ref(),
        handler_catalogs.creature_spawns.as_ref(),
        spell_id,
        guid,
        SpellCastMetadata {
            trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
            ..SpellCastMetadata::default()
        },
    )
    .await;
    assert_eq!(cast_res, Ok(true), "pure generic multi-effect APPLY_AURA cast must succeed");

    // Both effects are grouped into ONE canonical AuraApplication with `effect_mask == 0b11`,
    // activating both `PlayScene(77)` and `CategoryCooldownMods(8, 1500)`.
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            let apps: Vec<_> = p
                .unit()
                .subsystems()
                .auras
                .runtime_applications_like_cpp()
                .values()
                .filter(|a| a.spell_id == spell_id)
                .collect();
            assert_eq!(apps.len(), 1);
            assert_eq!(apps[0].effect_mask, 0b11);
            assert_eq!(p.gameplay_state().scenes.active_count_like_cpp(), 1);
            assert_eq!(p.gameplay_state().category_cooldown_mods, vec![(8, 1_500)]);
        })
        .unwrap();

    let pkts = drain_packets(&srx);
    assert!(pkts.iter().any(|(op, _)| *op == ServerOpcodes::AuraUpdate as u16));
    assert!(pkts.iter().any(|(op, _)| *op == ServerOpcodes::PlayScene as u16));
    assert!(pkts.iter().any(|(op, _)| *op == ServerOpcodes::UpdateObject as u16));
}

#[tokio::test]
async fn p2_112_periodic_hot_applies_hot_pct_and_caster_mod_and_syncs_language_flags() {
    use wow_constants::{UnitFlags2, UnitFlags3};
    use wow_data::spell::aura_types::{
        SPELL_AURA_COMPREHEND_LANGUAGE, SPELL_AURA_MOD_ALTERNATIVE_DEFAULT_LANGUAGE,
        SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER, SPELL_AURA_MOD_HOT_PCT,
        SPELL_AURA_OBS_MOD_HEALTH, SPELL_AURA_PERIODIC_HEAL,
    };
    use wow_data::spell::spell_effect_types::SPELL_EFFECT_APPLY_AURA;
    use wow_data::spell_db2::{
        SpellCastTimesStore, SpellCastingRequirementsStore, SpellCategoriesEntry,
        SpellCategoriesStore, SpellCooldownsStore, SpellEffectDb2Entry, SpellEffectDb2Store,
        SpellInterruptsStore, SpellMiscEntry, SpellMiscStore, SpellPowerDifficultyStore,
        SpellPowerStore, SpellShapeshiftStore,
    };
    use wow_data::{
        DifficultyStore, EffectiveCoreSpellDb2StoresLikeCpp, SpellCategoryStore,
        SpellClassOptionsStore, SpellEffectInfo, SpellInfo, SpellXSpellVisualStore,
    };
    use wow_entities::SpellCastMetadata;
    use wow_map::MapKey;
    use wow_world::session::registry::build_dispatch_table;
    use wow_world::session::{
        CreatureAggroConfigLikeCpp, SessionHandlerCatalogsLikeCpp, WorldSession,
    };
    use wow_world_core::session::{SessionHubHostLikeCpp, SessionState};

    const SPELL_HOT_100: i32 = 112_001;
    const SPELL_OBS_PCT_10: i32 = 112_002;
    const SPELL_MOD_HOT_POS: i32 = 112_003;
    const SPELL_MOD_HOT_NEG: i32 = 112_004;
    const SPELL_MOD_FROM_CASTER: i32 = 112_005;
    const SPELL_LANG_FLAGS: i32 = 112_006;

    let mut spell_store = wow_world_test_support::spell_catalog::canonical_spell_store([
        (SPELL_HOT_100 as u32, 0),
        (SPELL_OBS_PCT_10 as u32, 0),
        (SPELL_MOD_HOT_POS as u32, 0),
        (SPELL_MOD_HOT_NEG as u32, 0),
        (SPELL_MOD_FROM_CASTER as u32, 0),
        (SPELL_LANG_FLAGS as u32, 0),
    ]);
    let mk_db2 = |id: u32, spell_id: i32, idx: i32, aura: i32, period: i32, bp: i32| {
        SpellEffectDb2Entry {
            id,
            spell_id: spell_id as u32,
            difficulty_id: 0,
            effect_index: idx,
            effect: SPELL_EFFECT_APPLY_AURA,
            effect_aura: aura as i16,
            effect_aura_period: period,
            effect_attributes: 0,
            effect_amplitude: 0.0,
            effect_bonus_coefficient: 0.0,
            effect_chain_amplitude: 1.0,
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
            effect_misc_value: [0, 0],
            effect_radius_index: [0; 2],
            effect_spell_class_mask: [0; 4],
            implicit_target: [1, 0],
        }
    };
    let db2_effects = vec![
        mk_db2(1, SPELL_HOT_100, 0, SPELL_AURA_PERIODIC_HEAL, 1000, 100),
        mk_db2(2, SPELL_OBS_PCT_10, 0, SPELL_AURA_OBS_MOD_HEALTH, 1000, 10),
        mk_db2(3, SPELL_MOD_HOT_POS, 0, SPELL_AURA_MOD_HOT_PCT, 0, 50),
        mk_db2(4, SPELL_MOD_HOT_NEG, 0, SPELL_AURA_MOD_HOT_PCT, 0, -20),
        mk_db2(5, SPELL_MOD_FROM_CASTER, 0, SPELL_AURA_MOD_HEALING_TAKEN_FROM_CASTER, 0, 25),
        mk_db2(6, SPELL_LANG_FLAGS, 0, SPELL_AURA_COMPREHEND_LANGUAGE, 0, 0),
        mk_db2(7, SPELL_LANG_FLAGS, 1, SPELL_AURA_MOD_ALTERNATIVE_DEFAULT_LANGUAGE, 0, 0),
    ];
    let spell_ids = [
        SPELL_HOT_100,
        SPELL_OBS_PCT_10,
        SPELL_MOD_HOT_POS,
        SPELL_MOD_HOT_NEG,
        SPELL_MOD_FROM_CASTER,
        SPELL_LANG_FLAGS,
    ];
    for &sid in &spell_ids {
        let effs: Vec<SpellEffectInfo> = db2_effects
            .iter()
            .filter(|e| e.spell_id == sid as u32)
            .map(|e| SpellEffectInfo {
                effect_index: e.effect_index as u32,
                effect: e.effect,
                effect_aura: i32::from(e.effect_aura),
                effect_base_points: e.effect_base_points,
                ..Default::default()
            })
            .collect();
        let first_aura = effs[0].effect_aura;
        let first_bp = effs[0].effect_base_points;
        spell_store.insert(
            sid,
            SpellInfo {
                spell_id: sid,
                cast_time_ms: 0,
                cooldown_ms: 0,
                recovery_time_ms: 0,
                effect_type: SPELL_EFFECT_APPLY_AURA,
                effect_base_points: first_bp,
                effect_bonus_coefficient: 0.0,
                aura_type: Some(first_aura),
                display_flags: 0,
                requires_spell_focus: 0,
                power_costs: Vec::new(),
                effects: effs,
            },
        );
    }
    let cats: Vec<_> = spell_ids
        .iter()
        .enumerate()
        .map(|(i, &sid)| SpellCategoriesEntry {
            id: (i + 1) as u32,
            spell_id: sid as u32,
            difficulty_id: 0,
            category: 0,
            defense_type: 0,
            dispel_type: 0,
            mechanic: 0,
            prevention_type: 0,
            start_recovery_category: 0,
            charge_category: 0,
        })
        .collect();
    let miscs: Vec<_> = spell_ids
        .iter()
        .enumerate()
        .map(|(i, &sid)| SpellMiscEntry {
            id: (i + 1) as u32,
            attributes: [0; 15],
            difficulty_id: 0,
            casting_time_index: 0,
            duration_index: 0,
            range_index: 0,
            school_mask: 2,
            speed: 0.0,
            launch_delay: 0.0,
            min_duration: 0.0,
            spell_icon_file_data_id: 0,
            active_icon_file_data_id: 0,
            content_tuning_id: 0,
            show_future_spell_player_condition_id: 0,
            spell_id: sid as u32,
        })
        .collect();
    let spell_store = Arc::new(spell_store.hydrate_effective_core_db2_like_cpp(
        EffectiveCoreSpellDb2StoresLikeCpp::new(
            SpellCategoriesStore::from_entries(cats),
            SpellMiscStore::from_entries(miscs),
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
    let guid = ObjectGuid::create_player(1, 11_201);
    let handle = {
        let mut mgr = manager.lock().unwrap();
        mgr.create_world_map(0, 0);
        let mut player = Box::new(Player::new(Some(1), false));
        player.unit_mut().world_mut().object_mut().create(guid);
        player.unit_mut().set_max_health(1_000);
        player.unit_mut().set_health(500);
        let h = mgr.install_detached_player_like_cpp(player).unwrap();
        mgr.attach_player_like_cpp(h, MapKey::new(0, 0), Position::new(1.0, 2.0, 3.0, 0.5))
            .unwrap();
        h
    };
    let (_ptx, prx) = flume::bounded(8);
    let (stx, _srx) = flume::unbounded();
    let mut session = WorldSession::new(
        1,
        "HotMods".into(),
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
    session.set_canonical_map_manager(Arc::clone(&manager));
    {
        let core = SessionHubHostLikeCpp::core_mut(&mut session);
        core.player_guid = Some(guid);
        core.player_handle_like_cpp = Some(handle);
        core.current_map_id = 0;
    }
    {
        let cat = wow_world_quest::QuestItemStorageHostLikeCpp::catalogs_mut(&mut session);
        cat.spell_catalogs.spell_store = Some(spell_store);
        cat.difficulty_store = Some(Arc::new(DifficultyStore::from_entries([])));
    }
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
    session.set_state(SessionState::LoggedIn);

    let handler_catalogs = SessionHandlerCatalogsLikeCpp::default();
    let meta = SpellCastMetadata {
        trigger_cast_flags_like_cpp: wow_entities::TRIGGERED_FULL_MASK_LIKE_CPP,
        ..SpellCastMetadata::default()
    };

    // 1. Cast SPELL_MOD_HOT_POS (+50%), SPELL_MOD_HOT_NEG (-20%), SPELL_MOD_FROM_CASTER (+25%),
    //    and SPELL_HOT_100 (100/tick). Multiplier = 0.8 * 1.5 * 1.25 = 1.5 -> 150 HP healed!
    for &sid in &[SPELL_MOD_HOT_POS, SPELL_MOD_HOT_NEG, SPELL_MOD_FROM_CASTER, SPELL_HOT_100] {
        let res = wow_world_spell::try_cast_server_normal_player_spell_with_generator_like_cpp(
            &mut session,
            handler_catalogs.id_generators.item.as_ref(),
            handler_catalogs.creature_spawns.as_ref(),
            sid,
            guid,
            meta.clone(),
        )
        .await;
        assert_eq!(res, Ok(true), "cast of {sid} must succeed");
    }
    wow_world_spell::tick_periodic_auras_like_cpp(
        &mut session,
        1000,
        handler_catalogs.id_generators.item.as_ref(),
        handler_catalogs.creature_spawns.as_ref(),
    )
    .await;
    let hp_after_hot = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| p.unit().data().health)
        .unwrap();
    assert_eq!(hp_after_hot, 650, "100 * 0.8 * 1.5 * 1.25 = 150 HP healed");

    // 2. Remove SPELL_HOT_100 and apply SPELL_OBS_PCT_10 (10% of 1000 max HP = 100 base * 1.5 = 150).
    let _ = wow_world_spell::remove_represented_auras_due_to_spell_like_cpp(
        &mut session,
        SPELL_HOT_100,
    );
    let res = wow_world_spell::try_cast_server_normal_player_spell_with_generator_like_cpp(
        &mut session,
        handler_catalogs.id_generators.item.as_ref(),
        handler_catalogs.creature_spawns.as_ref(),
        SPELL_OBS_PCT_10,
        guid,
        meta.clone(),
    )
    .await;
    assert_eq!(res, Ok(true));
    wow_world_spell::tick_periodic_auras_like_cpp(
        &mut session,
        1000,
        handler_catalogs.id_generators.item.as_ref(),
        handler_catalogs.creature_spawns.as_ref(),
    )
    .await;
    let hp_after_obs = manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| p.unit().data().health)
        .unwrap();
    assert_eq!(hp_after_obs, 800, "10% of 1000 max_hp (= 100) * 1.5 = 150 HP healed");

    // 3. Language aura flags (`244` COMPREHEND_LANG & `489` ALTERNATIVE_DEFAULT_LANGUAGE) sync & clear.
    let res = wow_world_spell::try_cast_server_normal_player_spell_with_generator_like_cpp(
        &mut session,
        handler_catalogs.id_generators.item.as_ref(),
        handler_catalogs.creature_spawns.as_ref(),
        SPELL_LANG_FLAGS,
        guid,
        meta,
    )
    .await;
    assert_eq!(res, Ok(true));
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            assert!(p.unit().unit_flags2_like_cpp().contains(UnitFlags2::COMPREHEND_LANG));
            assert!(
                p.unit()
                    .unit_flags3_like_cpp()
                    .contains(UnitFlags3::ALTERNATIVE_DEFAULT_LANGUAGE)
            );
        })
        .unwrap();
    let _ = wow_world_spell::remove_represented_auras_due_to_spell_like_cpp(
        &mut session,
        SPELL_LANG_FLAGS,
    );
    wow_world_spell::sync_player_cc_unit_flags_like_cpp(&mut session);
    manager
        .lock()
        .unwrap()
        .with_player_like_cpp(handle, |p| {
            assert!(!p.unit().unit_flags2_like_cpp().contains(UnitFlags2::COMPREHEND_LANG));
            assert!(
                !p.unit()
                    .unit_flags3_like_cpp()
                    .contains(UnitFlags3::ALTERNATIVE_DEFAULT_LANGUAGE)
            );
        })
        .unwrap();
}
