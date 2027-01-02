use super::super::*;
use super::{load_async_arc, load_async_arc_logged};

pub(super) struct StaticDataCoreLikeCpp {
    pub data_dir: String,
    pub locale: String,
    pub currency_types_store: Arc<wow_data::CurrencyTypesStore>,
    pub import_price_stores: Arc<wow_data::ImportPriceStores>,
    pub bank_bag_slot_prices_store: Arc<wow_data::BankBagSlotPricesStore>,
    pub item_class_store: Arc<wow_data::ItemClassStore>,
    pub item_currency_cost_store: Arc<wow_data::ItemCurrencyCostStore>,
    pub item_extended_cost_store: Arc<wow_data::ItemExtendedCostStore>,
    pub item_store: Arc<wow_data::ItemStore>,
    pub item_child_equipment_store: Arc<wow_data::ItemChildEquipmentStore>,
    pub item_price_base_store: Arc<wow_data::ItemPriceBaseStore>,
    pub item_limit_category_store: Arc<wow_data::ItemLimitCategoryStore>,
    pub item_limit_category_condition_store: Arc<wow_data::ItemLimitCategoryConditionStore>,
    pub item_bonus_db2_store: Arc<wow_data::ItemBonusDb2Store>,
    pub pvp_item_store: Arc<wow_data::PvpItemStore>,
    pub item_set_store: Arc<wow_data::ItemSetStore>,
    pub item_set_spell_store: Arc<wow_data::ItemSetSpellStore>,
    pub hotfix_delivery_metadata_persistence:
        wow_database::MariaDbHotfixDeliveryMetadataPersistenceAdapterLikeCpp,
    pub db2_hotfix_removals: wow_data::Db2HotfixRemovalStoreLikeCpp,
    pub chr_specialization_store: Arc<wow_data::ChrSpecializationStore>,
    pub dungeon_encounter_store: Arc<wow_data::DungeonEncounterStore>,
    pub map_store: Arc<wow_data::MapStore>,
    pub world_safe_loc_store: Arc<wow_data::WorldSafeLocStore>,
    pub area_table_store: Arc<wow_data::AreaTableStore>,
    pub area_trigger_db2_store: Arc<wow_data::AreaTriggerDb2Store>,
    pub fishing_base_skill_store: Arc<wow_data::FishingBaseSkillStoreLikeCpp>,
    pub phase_store: Arc<wow_data::PhaseStore>,
    pub phase_group_store: Arc<wow_data::PhaseGroupStore>,
    pub phase_info_store: wow_data::PhaseInfoStore,
    pub terrain_swap_store: Arc<wow_data::TerrainSwapStore>,
    pub graveyard_store: wow_data::GraveyardStore,
    pub gossip_catalog_adapter: Arc<wow_database::MariaDbGossipCatalogPersistenceAdapterLikeCpp>,
    pub gossip_store: wow_data::GossipStore,
    pub spawn_group_store: wow_data::SpawnGroupTemplateStore,
    pub creature_template_store: Arc<wow_data::WorldIdStore>,
    pub gameobject_template_store: Arc<wow_data::WorldIdStore>,
    pub creature_template_lifecycle_store: Arc<wow_data::CreatureTemplateLifecycleStoreLikeCpp>,
    pub creature_template_sparring_store: Arc<wow_data::CreatureTemplateSparringStoreLikeCpp>,
    pub gameobject_template_lifecycle_store: Arc<wow_data::GameObjectTemplateLifecycleStoreLikeCpp>,
    pub gameobject_override_lifecycle_store: Arc<wow_data::GameObjectOverrideLifecycleStoreLikeCpp>,
    pub scene_template_store: Arc<wow_data::SceneTemplateStoreLikeCpp>,
    pub broadcast_text_store: Arc<wow_data::BroadcastTextStore>,
    pub broadcast_text_locale_store: Arc<wow_data::BroadcastTextLocaleStoreLikeCpp>,
    pub liquid_type_store: Arc<wow_data::LiquidTypeStore>,
    pub script_name_interner: wow_data::ScriptNameInternerLikeCpp,
    pub creature_health_rates: wow_data::CreatureClassificationHealthRatesLikeCpp,
    pub difficulty_store: Arc<wow_data::DifficultyStore>,
    pub creature_difficulty_store: Arc<wow_data::CreatureDifficultyStoreLikeCpp>,
    pub creature_base_stats_store: Arc<wow_data::CreatureBaseStatsStoreLikeCpp>,
    pub creature_template_mount_store: Arc<wow_data::CreatureTemplateMountStoreLikeCpp>,
    pub creature_display_info_store: Arc<wow_data::CreatureDisplayInfoStore>,
    pub creature_model_data_store: Arc<wow_data::CreatureModelDataStore>,
    pub creature_model_info_store: Arc<wow_data::CreatureModelInfoStoreLikeCpp>,
    pub creature_display_info_extra_store: Arc<wow_data::CreatureDisplayInfoExtraStore>,
    pub emotes_store: Arc<wow_data::EmotesStore>,
    pub emotes_text_store: Arc<wow_data::EmotesTextStore>,
    pub anim_kit_store: Arc<wow_data::AnimKitStore>,
    pub movie_store: Arc<wow_data::MovieStore>,
    pub cfg_categories_store: wow_data::CfgCategoriesStore,
    pub gameobject_display_info_store: Arc<wow_data::GameObjectDisplayInfoStore>,
    pub vehicle_store: Arc<wow_data::VehicleStore>,
    pub vehicle_seat_store: Arc<wow_data::VehicleSeatStore>,
    pub vehicle_accessory_store: Arc<wow_data::VehicleAccessoryStoreLikeCpp>,
    pub creature_spawn_store: Arc<wow_data::WorldSpawnIdStore>,
    pub gameobject_spawn_store: Arc<wow_data::WorldSpawnIdStore>,
}

pub(super) async fn load_like_cpp(
    world_configs: &wow_config::WorldConfigSet,
    db: &super::databases::DatabaseBootstrapLikeCpp,
) -> Result<StaticDataCoreLikeCpp> {
    // Load Item.db2 for inventory_type lookups (replaces item_type_cache table)
    let data_dir = wow_config::get_string_default("DataDir", "./Data");
    let locale_raw = wow_config::get_string_default("DBC.Locale", "0");
    let locale = locale_id_to_name(&locale_raw);
    let (d, l) = (&data_dir, &locale);
    let currency_types_store = load_db2_arc!(
        wow_data::CurrencyTypesStore,
        d,
        l,
        "CurrencyTypes.db2",
        "currencies"
    );
    let import_price_stores =
        load_db2_plain!(wow_data::ImportPriceStores, d, l, "ImportPrice*.db2");
    info!("Loaded ImportPrice*.db2 stores");
    let bank_bag_slot_prices_store = load_db2_arc!(
        wow_data::BankBagSlotPricesStore,
        d,
        l,
        "BankBagSlotPrices.db2",
        "bank bag slot price rows"
    );
    let item_class_store = load_db2_arc!(
        wow_data::ItemClassStore,
        d,
        l,
        "ItemClass.db2",
        "item classes"
    );
    let item_currency_cost_store = load_db2_arc!(
        wow_data::ItemCurrencyCostStore,
        d,
        l,
        "ItemCurrencyCost.db2",
        "item currency costs"
    );
    let item_extended_cost_store = load_db2_arc!(
        wow_data::ItemExtendedCostStore,
        d,
        l,
        "ItemExtendedCost.db2",
        "item extended costs"
    );
    let item_store = load_db2_arc!(wow_data::ItemStore, d, l, "Item.db2", "items");
    let item_child_equipment_store = load_db2_arc!(
        wow_data::ItemChildEquipmentStore,
        d,
        l,
        "ItemChildEquipment.db2",
        "item child-equipment rows"
    );
    let item_price_base_store = load_db2_arc!(
        wow_data::ItemPriceBaseStore,
        d,
        l,
        "ItemPriceBase.db2",
        "item price base rows"
    );
    let item_limit_category_store = load_db2_arc!(
        wow_data::ItemLimitCategoryStore,
        d,
        l,
        "ItemLimitCategory.db2",
        "item limit categories"
    );
    let item_limit_category_condition_store = load_db2_arc!(
        wow_data::ItemLimitCategoryConditionStore,
        d,
        l,
        "ItemLimitCategoryCondition.db2",
        "item limit category conditions"
    );
    let item_bonus_db2_store = load_db2_arc!(
        wow_data::ItemBonusDb2Store,
        d,
        l,
        "ItemBonus.db2",
        "item bonus rows"
    );
    let pvp_item_store = load_db2_arc!(
        wow_data::PvpItemStore,
        d,
        l,
        "PVPItem.db2",
        "PvP item bonus rows"
    );
    let item_set_store =
        load_db2_arc!(wow_data::ItemSetStore, d, l, "ItemSet.db2", "item set rows");
    let item_set_spell_store = load_db2_arc!(
        wow_data::ItemSetSpellStore,
        d,
        l,
        "ItemSetSpell.db2",
        "item set spell rows"
    );
    let hotfix_delivery_metadata_persistence =
        wow_database::MariaDbHotfixDeliveryMetadataPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.hotfix_db,
        ));
    let db2_hotfix_removals = crate::hotfix_delivery_metadata::load_db2_hotfix_removals_like_cpp(
        &hotfix_delivery_metadata_persistence,
    )
    .await
    .context("Failed to load effective DB2 hotfix removals")?;
    // Load effective ChrSpecialization authority for C++ specialization validation.
    let chr_specialization_store = load_async_arc_logged(hotfix::chr_specialization::load_chr_specialization_store_like_cpp(
            d,
            l,
            &wow_database::MariaDbChrSpecializationHotfixPersistenceAdapterLikeCpp::new(Arc::clone(&db.hotfix_db)),
            &db2_hotfix_removals,
        ), "Failed to load effective ChrSpecialization store — check DataDir and DBC.Locale config", |s| info!("Loaded {} effective chr specializations from ChrSpecialization.db2 and SQL overlays", s.len())).await?;
    // Load DungeonEncounter.db2 for C++ instance encounter lock/loot metadata.
    let dungeon_encounter_store = load_db2_arc!(
        wow_data::DungeonEncounterStore,
        d,
        l,
        "DungeonEncounter.db2",
        "dungeon encounters"
    );
    // Load Map.db2 + MapDifficulty.db2 for C++ InstanceLockMgr MapDb2Entries resolution.
    let map_store = load_db2_arc!(wow_data::MapStore, d, l, "Map.db2", "maps");
    let (world_safe_loc_store, world_safe_loc_report) =
        crate::world::reference_catalog::load_world_safe_locs_like_cpp(
            &db.world_reference_catalog_persistence,
            &map_store,
        )
        .await
        .context("Failed to load C++ world_safe_locs")?;
    info!(
        "Loaded {} world safe locs ({} missing maps, {} invalid positions)",
        world_safe_loc_store.len(),
        world_safe_loc_report.missing_maps.len(),
        world_safe_loc_report.invalid_positions.len()
    );
    let world_safe_loc_store = Arc::new(world_safe_loc_store);
    let ui_map_x_map_art_store = load_async_arc(
        crate::static_data_overlay::load_ui_map_x_map_art_store_like_cpp(
            d,
            l,
            &db.static_data_overlay_persistence,
        ),
        "Failed to load UiMapXMapArt.db2 / hotfix rows",
    )
    .await?;
    let area_table_store = load_async_arc(
        crate::static_data_overlay::load_area_table_store_like_cpp(
            d,
            l,
            &db.static_data_overlay_persistence,
        ),
        "Failed to load AreaTable.db2 / hotfix rows",
    )
    .await?;
    let area_trigger_db2_store = load_db2_arc!(
        wow_data::AreaTriggerDb2Store,
        d,
        l,
        "AreaTrigger.db2",
        "area trigger DB2 rows"
    );
    let fishing_base_skill_store = load_async_arc(
        crate::skill_world_rules::load_fishing_base_skill_store_like_cpp(
            &db.skill_world_rules_persistence,
            &area_table_store,
        ),
        "Failed to load skill_fishing_base_level",
    )
    .await?;
    let phase_hotfix_adapter =
        wow_database::MariaDbPhaseHotfixPersistenceAdapterLikeCpp::new(Arc::clone(&db.hotfix_db));
    let (phase_store, phase_group_store) =
        catalogs::phase_hotfix::load_phase_stores_like_cpp(d, l, &phase_hotfix_adapter)
            .await
            .context("Failed to load Phase/PhaseXPhaseGroup DB2 and hotfix rows")?;
    let phase_store = Arc::new(phase_store);
    let phase_group_store = Arc::new(phase_group_store);
    info!(
        "Loaded {} phases and {} phase-group rows",
        phase_store.len(),
        phase_group_store.len()
    );
    let phase_world_adapter = wow_database::MariaDbPhaseWorldCatalogPersistenceAdapterLikeCpp::new(
        Arc::clone(&db.world_db),
    );
    let (phase_info_store, phase_name_store, terrain_swap_store) =
        catalogs::phase_world::load_phase_world_catalogs_like_cpp(
            &phase_world_adapter,
            &area_table_store,
            &phase_store,
            &map_store,
            |phase_id| ui_map_x_map_art_store.is_ui_map_phase(phase_id),
        )
        .await?;
    let _phase_name_store = Arc::new(phase_name_store);
    let terrain_swap_store = Arc::new(terrain_swap_store);
    let mut graveyard_store = wow_data::GraveyardStore::default();
    let graveyard_report = crate::world::auxiliary_catalog::load_graveyard_zones_like_cpp(
        &db.world_auxiliary_catalog_persistence,
        &mut graveyard_store,
        |safe_loc_id| world_safe_loc_store.contains(safe_loc_id),
        |area_id| area_table_store.get(area_id).is_some(),
    )
    .await
    .context("Failed to load C++ graveyard_zone links")?;
    info!(
        "Loaded {} graveyard-zone links ({} missing safe locs, {} missing zones, {} duplicates)",
        graveyard_report.loaded,
        graveyard_report.missing_safe_locs.len(),
        graveyard_report.missing_zones.len(),
        graveyard_report.duplicates.len()
    );
    let gossip_catalog_adapter = Arc::new(
        wow_database::MariaDbGossipCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&db.world_db))
            .with_hotfix_db(Arc::clone(&db.hotfix_db)),
    );
    let (gossip_store, gossip_load_report) =
        catalogs::gossip_startup::load_gossip_startup_catalog_like_cpp(
            gossip_catalog_adapter.as_ref(),
        )
        .await
        .context("Failed to load C++ gossip_menu/gossip_menu_option stores")?;
    info!(
        "Loaded {} gossip menu rows, {} gossip menu option rows, {} gossip_menu_option locale keys, and {} gossip_menu_addon rows",
        gossip_load_report.menu_rows,
        gossip_load_report.menu_item_rows,
        gossip_load_report.locale_entries,
        gossip_load_report.addon_rows
    );
    let (spawn_group_store, spawn_group_report) =
        crate::world::auxiliary_catalog::load_spawn_group_templates_like_cpp(
            &db.world_auxiliary_catalog_persistence,
        )
        .await
        .context("Failed to load C++ spawn_group_template rows")?;
    info!(
        "Loaded {} spawn group templates ({} invalid flags, {} system/manual flag fixes, {} inserted defaults)",
        spawn_group_store.len(),
        spawn_group_report.invalid_flags.len(),
        spawn_group_report.system_manual_spawn_flags.len(),
        spawn_group_report.inserted_default_groups.len()
    );
    let creature_template_store = load_async_arc(
        crate::world::reference_catalog::load_world_id_store_like_cpp(
            &db.world_reference_catalog_persistence,
            wow_persistence::WorldObjectIdCatalogKindLikeCpp::CreatureTemplate,
        ),
        "Failed to load creature_template ids for C++ ConditionMgr validation",
    )
    .await?;
    let gameobject_template_store = load_async_arc(
        crate::world::reference_catalog::load_world_id_store_like_cpp(
            &db.world_reference_catalog_persistence,
            wow_persistence::WorldObjectIdCatalogKindLikeCpp::GameObjectTemplate,
        ),
        "Failed to load gameobject_template ids for C++ ConditionMgr validation",
    )
    .await?;
    info!(
        "Loaded condition validation world id stores: {} creature templates, {} gameobject templates",
        creature_template_store.len(),
        gameobject_template_store.len()
    );
    let creature_template_classification_store = load_async_arc(
        crate::world::object_catalog::load_creature_classifications_like_cpp(
            &db.world_object_catalog_persistence,
        ),
        "Failed to load creature_template classifications for C++ creature difficulty damage rates",
    )
    .await?;
    let creature_template_lifecycle_store = load_async_arc_logged(crate::world::object_catalog::load_creature_templates_like_cpp(
            &db.world_object_catalog_persistence,
        ), "Failed to load DB-backed creature_template lifecycle rows for C++ Creature::LoadFromDB", |s| info!("Loaded {} DB-backed creature_template lifecycle rows for loaded-grid Creature::LoadFromDB", s.len())).await?;
    let creature_template_sparring_store = load_async_arc_logged(crate::world::object_catalog::load_creature_sparring_like_cpp(
            &db.world_object_catalog_persistence,
            creature_template_lifecycle_store.as_ref(),
        ), "Failed to load creature_template_sparring rows for C++ Creature::LoadCreaturesSparringHealth", |s| info!("Loaded {} creature template sparring rows", s.len())).await?;
    let gameobject_template_lifecycle_store = load_async_arc(crate::world::object_catalog::load_gameobject_templates_like_cpp(
            &db.world_object_catalog_persistence,
        ), "Failed to load DB-backed gameobject_template lifecycle rows for C++ GameObject::LoadFromDB").await?;
    let gameobject_override_lifecycle_store = load_async_arc(
        crate::world::object_catalog::load_gameobject_overrides_like_cpp(
            &db.world_object_catalog_persistence,
        ),
        "Failed to load DB-backed gameobject_overrides lifecycle rows for C++ GameObject::Create",
    )
    .await?;
    info!(
        "Loaded C++ GameObject lifecycle stores: {} template rows, {} spawn override rows",
        gameobject_template_lifecycle_store.len(),
        gameobject_override_lifecycle_store.len()
    );
    let mut script_name_interner = wow_data::build_template_script_name_interner_like_cpp(
        creature_template_lifecycle_store.as_ref(),
        gameobject_template_lifecycle_store.as_ref(),
    );
    let scene_template_outcome = crate::world::auxiliary_catalog::load_scene_templates_like_cpp(
        &db.world_auxiliary_catalog_persistence,
        &mut script_name_interner,
    )
    .await
    .context("Failed to load C++ scene_template rows")?;
    let scene_template_store = Arc::new(scene_template_outcome.store);
    info!(
        "Loaded {} C++ scene templates (C++ log-count bug would report {})",
        scene_template_outcome.report.rows_seen,
        scene_template_outcome.report.cpp_logged_count_bug_like_cpp
    );
    let creature_damage_rates = wow_data::CreatureClassificationDamageRatesLikeCpp {
        normal: world_config_f32(&world_configs, "Rate.Creature.Damage.Normal", 1.0),
        elite: world_config_f32(&world_configs, "Rate.Creature.Damage.Elite", 1.0),
        rare_elite: world_config_f32(&world_configs, "Rate.Creature.Damage.RareElite", 1.0),
        obsolete: world_config_f32(&world_configs, "Rate.Creature.Damage.Obsolete", 1.0),
        rare: world_config_f32(&world_configs, "Rate.Creature.Damage.Rare", 1.0),
        trivial: world_config_f32(&world_configs, "Rate.Creature.Damage.Trivial", 1.0),
        minus_mob: world_config_f32(&world_configs, "Rate.Creature.Damage.MinusMob", 1.0),
    };
    let creature_health_rates = wow_data::CreatureClassificationHealthRatesLikeCpp {
        normal: world_config_f32(&world_configs, "Rate.Creature.Health.Normal", 1.0),
        elite: world_config_f32(&world_configs, "Rate.Creature.Health.Elite", 1.0),
        rare_elite: world_config_f32(&world_configs, "Rate.Creature.Health.RareElite", 1.0),
        obsolete: world_config_f32(&world_configs, "Rate.Creature.Health.Obsolete", 1.0),
        rare: world_config_f32(&world_configs, "Rate.Creature.Health.Rare", 1.0),
        trivial: world_config_f32(&world_configs, "Rate.Creature.Health.Trivial", 1.0),
        minus_mob: world_config_f32(&world_configs, "Rate.Creature.Health.MinusMob", 1.0),
    };
    let difficulty_store = load_async_arc_logged(
        hotfix::difficulty::load_difficulty_store_like_cpp(
            d,
            l,
            &wow_database::MariaDbDifficultyHotfixPersistenceAdapterLikeCpp::new(Arc::clone(
                &db.hotfix_db,
            )),
            &db2_hotfix_removals,
        ),
        "Failed to load effective Difficulty store — check DataDir and DBC.Locale config",
        |s| {
            info!(
                "Loaded {} effective difficulties from Difficulty.db2 and SQL overlays",
                s.len()
            )
        },
    )
    .await?;
    let creature_difficulty_store = Arc::new(
        crate::world::object_catalog::load_creature_difficulties_like_cpp(
            &db.world_object_catalog_persistence,
            &difficulty_store,
            |entry| {
                // C++ missing-template rows are skipped before insertion. This data-wiring
                // slice does not invent full templates; if the minimal classification row is
                // absent, fall back to classification 1 (elite), matching
                // Creature::GetDamageMod's default switch rate.
                let classification = creature_template_classification_store
                    .classification_for_entry(entry)
                    .unwrap_or(1);
                creature_damage_rates.modifier_for_classification_like_cpp(classification)
            },
        )
        .await
        .context(
            "Failed to load creature_template_difficulty rows with C++ classification damage rates",
        )?,
    );
    let creature_base_stats_store = load_async_arc(
        crate::world::object_catalog::load_creature_base_stats_like_cpp(
            &db.world_object_catalog_persistence,
        ),
        "Failed to load creature_classlevelstats rows",
    )
    .await?;
    info!(
        "Loaded C++ creature runtime data stores: {} template classifications, {} difficulty rows, {} base stat rows",
        creature_template_classification_store.len(),
        creature_difficulty_store.len(),
        creature_base_stats_store.len()
    );
    let creature_template_mount_store = load_async_arc_logged(
        crate::world::object_catalog::load_creature_mounts_like_cpp(
            &db.world_object_catalog_persistence,
        ),
        "Failed to load creature_template mount fallback rows",
        |s| info!("Loaded {} creature template mount fallback rows", s.len()),
    )
    .await?;
    let creature_display_hotfix_persistence =
        wow_database::MariaDbCreatureDisplayHotfixPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.hotfix_db,
        ));
    let creature_display_info_store = load_async_arc_logged(
        hotfix::creature_display::load_creature_display_info_store_like_cpp(
            d,
            l,
            &creature_display_hotfix_persistence,
        ),
        "Failed to load CreatureDisplayInfo.db2 / hotfix rows",
        |s| info!("Loaded {} creature display info rows", s.len()),
    )
    .await?;
    let creature_model_data_store = load_async_arc_logged(
        hotfix::creature_display::load_creature_model_data_store_like_cpp(
            d,
            l,
            &creature_display_hotfix_persistence,
        ),
        "Failed to load CreatureModelData.db2 / hotfix rows",
        |s| info!("Loaded {} creature model data rows", s.len()),
    )
    .await?;
    let creature_model_info_store = load_async_arc_logged(
        crate::world::object_catalog::load_creature_model_info_like_cpp(
            &db.world_object_catalog_persistence,
            creature_display_info_store.as_ref(),
            creature_model_data_store.as_ref(),
        ),
        "Failed to load creature_model_info rows",
        |s| info!("Loaded {} creature model info rows", s.len()),
    )
    .await?;
    let creature_display_info_extra_store = load_db2_arc_like_cpp!(
        wow_data::CreatureDisplayInfoExtraStore,
        d,
        l,
        "Failed to load CreatureDisplayInfoExtra.db2",
        "Loaded {} creature display info extra rows",
        len
    );
    let emotes_store = load_db2_arc_like_cpp!(
        wow_data::EmotesStore,
        d,
        l,
        "Failed to load Emotes.db2",
        "Loaded {} emote rows",
        len
    );
    let emotes_text_store = load_db2_arc_like_cpp!(
        wow_data::EmotesTextStore,
        d,
        l,
        "Failed to load EmotesText.db2",
        "Loaded {} emote text rows",
        len
    );
    let anim_kit_store = load_db2_arc_like_cpp!(
        wow_data::AnimKitStore,
        d,
        l,
        "Failed to load AnimKit.db2",
        "Loaded {} anim kit rows",
        len
    );
    let movie_store = load_db2_arc_like_cpp!(
        wow_data::MovieStore,
        d,
        l,
        "Failed to load Movie.db2",
        "Loaded {} movie rows",
        len
    );
    let cfg_categories_store =
        wow_data::CfgCategoriesStore::load(d, l).context("Failed to load Cfg_Categories.db2")?;
    info!(
        "Loaded {} realm categories from Cfg_Categories.db2",
        cfg_categories_store.len()
    );
    let gameobject_display_info_store = load_db2_arc_like_cpp!(
        wow_data::GameObjectDisplayInfoStore,
        d,
        l,
        "Failed to load GameObjectDisplayInfo.db2",
        "Loaded {} gameobject display info rows",
        len
    );
    let vehicle_hotfix_persistence =
        wow_database::MariaDbVehicleHotfixPersistenceAdapterLikeCpp::new(Arc::clone(&db.hotfix_db));
    let vehicle_store = load_async_arc_logged(
        catalogs::vehicle::load_vehicle_store_like_cpp(d, l, &vehicle_hotfix_persistence),
        "Failed to load Vehicle.db2 / hotfix rows",
        |s| info!("Loaded {} vehicle rows", s.len()),
    )
    .await?;
    let vehicle_seat_store = load_async_arc_logged(
        catalogs::vehicle::load_vehicle_seat_store_like_cpp(d, l, &vehicle_hotfix_persistence),
        "Failed to load VehicleSeat.db2 / hotfix rows",
        |s| info!("Loaded {} vehicle seat rows", s.len()),
    )
    .await?;
    let vehicle_world_persistence =
        wow_database::MariaDbVehicleWorldCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.world_db,
        ));
    let _vehicle_template_store = load_async_arc(
        catalogs::vehicle::load_vehicle_template_store_like_cpp(&vehicle_world_persistence),
        "Failed to load C++ vehicle_template rows",
    )
    .await?;
    let vehicle_accessory_store = load_async_arc(
        catalogs::vehicle::load_vehicle_accessory_store_like_cpp(&vehicle_world_persistence),
        "Failed to load C++ vehicle accessory rows",
    )
    .await?;
    let creature_spawn_store = load_async_arc(
        crate::world::reference_catalog::load_world_spawn_id_store_like_cpp(
            &db.world_reference_catalog_persistence,
            wow_persistence::WorldSpawnCatalogKindLikeCpp::Creature,
        ),
        "Failed to load creature spawn ids for C++ ConditionMgr validation",
    )
    .await?;
    let gameobject_spawn_store = load_async_arc(
        crate::world::reference_catalog::load_world_spawn_id_store_like_cpp(
            &db.world_reference_catalog_persistence,
            wow_persistence::WorldSpawnCatalogKindLikeCpp::GameObject,
        ),
        "Failed to load gameobject spawn ids for C++ ConditionMgr validation",
    )
    .await?;
    info!(
        "Loaded condition validation spawn id stores: {} creature spawns, {} gameobject spawns",
        creature_spawn_store.len(),
        gameobject_spawn_store.len()
    );
    let broadcast_text_persistence =
        wow_database::MariaDbBroadcastTextHotfixPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.hotfix_db,
        ));
    let broadcast_text_store = load_async_arc(
        hotfix::broadcast_text::load_broadcast_text_like_cpp(d, l, &broadcast_text_persistence),
        "Failed to load BroadcastText.db2 / hotfixes.broadcast_text",
    )
    .await?;
    let broadcast_text_locale_store = load_async_arc(
        hotfix::broadcast_text::load_broadcast_text_locales_like_cpp(
            d,
            l,
            &broadcast_text_persistence,
        ),
        "Failed to load BroadcastText locale / hotfixes.broadcast_text_locale",
    )
    .await?;
    let liquid_type_store = Arc::new(
        wow_data::LiquidTypeStore::load(d, l)
            .unwrap_or_else(|_| wow_data::LiquidTypeStore::from_entries([])),
    );
    Ok(StaticDataCoreLikeCpp {
        data_dir,
        locale,
        currency_types_store,
        import_price_stores,
        bank_bag_slot_prices_store,
        item_class_store,
        item_currency_cost_store,
        item_extended_cost_store,
        item_store,
        item_child_equipment_store,
        item_price_base_store,
        item_limit_category_store,
        item_limit_category_condition_store,
        item_bonus_db2_store,
        pvp_item_store,
        item_set_store,
        item_set_spell_store,
        hotfix_delivery_metadata_persistence,
        db2_hotfix_removals,
        chr_specialization_store,
        dungeon_encounter_store,
        map_store,
        world_safe_loc_store,
        area_table_store,
        area_trigger_db2_store,
        fishing_base_skill_store,
        phase_store,
        phase_group_store,
        phase_info_store,
        terrain_swap_store,
        graveyard_store,
        gossip_catalog_adapter,
        gossip_store,
        spawn_group_store,
        creature_template_store,
        gameobject_template_store,
        creature_template_lifecycle_store,
        creature_template_sparring_store,
        gameobject_template_lifecycle_store,
        gameobject_override_lifecycle_store,
        scene_template_store,
        broadcast_text_store,
        broadcast_text_locale_store,
        liquid_type_store,
        script_name_interner,
        creature_health_rates,
        difficulty_store,
        creature_difficulty_store,
        creature_base_stats_store,
        creature_template_mount_store,
        creature_display_info_store,
        creature_model_data_store,
        creature_model_info_store,
        creature_display_info_extra_store,
        emotes_store,
        emotes_text_store,
        anim_kit_store,
        movie_store,
        cfg_categories_store,
        gameobject_display_info_store,
        vehicle_store,
        vehicle_seat_store,
        vehicle_accessory_store,
        creature_spawn_store,
        gameobject_spawn_store,
    })
}
