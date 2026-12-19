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
