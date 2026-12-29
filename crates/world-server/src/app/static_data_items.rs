use super::super::*;
use super::{load_async_arc, load_async_arc_logged, spawn_and_events};

pub(super) struct StaticDataItemsLikeCpp {
    pub item_appearance_store: Arc<wow_data::ItemAppearanceStore>,
    pub item_modified_appearance_store: Arc<wow_data::ItemModifiedAppearanceStore>,
    pub item_stats_store: Arc<wow_data::ItemStatsStore>,
    pub character_loadout_store: Arc<wow_data::character_progression::CharacterLoadoutStore>,
    pub character_loadout_item_store:
        Arc<wow_data::character_progression::CharacterLoadoutItemStore>,
    pub creature_equipment_store: Arc<wow_data::CreatureEquipmentStoreLikeCpp>,
    pub game_event_persistence: Arc<dyn wow_persistence::GameEventPersistencePortLikeCpp>,
    pub canonical_spawn_metadata: SharedCanonicalSpawnMetadataLikeCpp,
    pub script_name_interner: Arc<wow_data::ScriptNameInternerLikeCpp>,
    pub respawn_persistence: Arc<dyn RespawnPersistencePortLikeCpp>,
    pub persisted_respawn_times: Arc<PersistedRespawnTimesLikeCpp>,
    pub waypoint_paths: spawn_store_loader::WaypointPathStoreLikeCpp,
    pub world_state_mgr: SharedWorldStateMgrLikeCpp,
    pub mount_store: Arc<wow_data::MountStore>,
    pub mount_definition_store: Arc<wow_data::MountDefinitionStoreLikeCpp>,
    pub mount_capability_store: Arc<wow_data::MountCapabilityStore>,
    pub mount_type_x_capability_store: Arc<wow_data::MountTypeXCapabilityStore>,
    pub mount_x_display_store: Arc<wow_data::MountXDisplayStore>,
    pub heirloom_store: Arc<wow_data::HeirloomStore>,
    pub toy_store: Arc<wow_data::ToyStore>,
    pub faction_store: Arc<wow_data::Db2IdStore>,
    pub achievement_store: Arc<wow_data::Db2IdStore>,
    pub criteria_store: Arc<wow_data::Db2IdStore>,
    pub battlemaster_list_store: Arc<wow_data::Db2IdStore>,
    pub battlemaster_list_typed_store: Arc<wow_data::BattlemasterListStore>,
    pub char_titles_store: Arc<wow_data::Db2IdStore>,
    pub char_titles_typed_store: Arc<wow_data::CharTitlesStore>,
    pub battle_pet_species_store: Arc<wow_data::Db2IdStore>,
    pub scenario_step_store: Arc<wow_data::Db2IdStore>,
    pub scene_script_package_store: Arc<wow_data::Db2IdStore>,
    pub player_condition_store: Arc<wow_data::PlayerConditionStore>,
    pub condition_presence_catalog: Arc<wow_data::ConditionPresenceCatalog>,
    pub adventure_map_poi_store: Arc<wow_data::AdventureMapPoiStore>,
    pub content_tuning_store: Arc<wow_data::progression_rewards::ContentTuningStore>,
    pub conversation_line_template_store: Arc<wow_data::WorldIdStore>,
    pub item_search_name_store: Arc<wow_data::ItemSearchNameStore>,
    pub trinity_string_store: Arc<wow_data::TrinityStringStoreLikeCpp>,
    pub battle_pet_breed_quality_store: Arc<wow_data::BattlePetBreedQualityStore>,
    pub battle_pet_breed_state_store: Arc<wow_data::BattlePetBreedStateStore>,
    pub battle_pet_species_entry_store: Arc<wow_data::BattlePetSpeciesStore>,
    pub battle_pet_species_state_store: Arc<wow_data::BattlePetSpeciesStateStore>,
    pub battle_pet_xp_game_table: Arc<wow_data::BattlePetXpGameTableLikeCpp>,
    pub combat_ratings_game_table: Arc<wow_data::CombatRatingsGameTableLikeCpp>,
    pub shield_block_regular_game_table: Arc<wow_data::ShieldBlockRegularGameTableLikeCpp>,
    pub transmog_set_item_store: Arc<wow_data::TransmogSetItemStore>,
    pub taxi_network_catalog: Arc<wow_data::TaxiNetworkCatalogLikeCpp>,
    pub cinematic_sequences_store: Arc<wow_data::CinematicSequencesStore>,
    pub player_create_info_store: Arc<wow_data::PlayerCreateInfoStoreLikeCpp>,
    pub player_stats: Arc<wow_data::PlayerStatsStore>,
    pub player_create_cast_spell_store: Arc<wow_data::PlayerCreateInfoCastSpellStoreLikeCpp>,
    pub player_create_custom_spell_store: Arc<wow_data::PlayerCreateInfoCustomSpellStoreLikeCpp>,
    pub object_mgr_catalogs: Arc<wow_world::session::ObjectMgrCatalogsLikeCpp>,
    pub durability_costs_store: Arc<wow_data::DurabilityCostsStore>,
    pub durability_quality_store: Arc<wow_data::DurabilityQualityStore>,
    pub item_effect_store: Arc<wow_data::ItemEffectStore>,
    pub lock_store: Arc<wow_data::LockStore>,
    pub item_random_suffix_store: Arc<wow_data::ItemRandomSuffixStore>,
    pub item_random_properties_store: Arc<wow_data::ItemRandomPropertiesStore>,
    pub item_spec_override_store: Arc<wow_data::ItemSpecOverrideStore>,
    pub rand_prop_points_store: Arc<wow_data::RandPropPointsStore>,
    pub item_disenchant_loot_store: Arc<wow_data::ItemDisenchantLootStore>,
    pub item_random_enchantment_template_store: Arc<wow_data::ItemRandomEnchantmentTemplateStore>,
    pub spell_item_enchantment_store: Arc<wow_data::SpellItemEnchantmentStore>,
    pub spell_item_enchantment_condition_store: Arc<wow_data::SpellItemEnchantmentConditionStore>,
    pub gem_properties_store: Arc<wow_data::GemPropertiesStore>,
    pub hotfix_blob_cache: Arc<wow_data::HotfixBlobCache>,
    pub tact_key_store: Arc<wow_data::TactKeyStore>,
    pub spell_radius_store: Arc<wow_data::SpellRadiusStore>,
    pub spell_range_store: Arc<wow_data::SpellRangeStore>,
    pub summon_properties_store: Arc<wow_data::SummonPropertiesStore>,
    pub serverside_spell_store: Arc<wow_data::ServersideSpellStoreLikeCpp>,
    pub spell_acquisition_catalog: Arc<wow_data::SpellAcquisitionCatalogLikeCpp>,
    pub spell_chain_store: Arc<wow_data::SpellChainStoreLikeCpp>,
    pub spell_learn_skill_store: Arc<wow_data::SpellLearnSkillStoreLikeCpp>,
    pub spell_learn_spell_store: Arc<wow_data::SpellLearnSpellStoreLikeCpp>,
    pub spell_custom_attribute_store: Arc<wow_data::SpellCustomAttributeStoreLikeCpp>,
    pub area_trigger_store: Arc<wow_data::AreaTriggerStore>,
    pub area_trigger_script_store: Arc<wow_data::AreaTriggerScriptStoreLikeCpp>,
    pub tavern_area_trigger_store: Arc<wow_data::TavernAreaTriggerStoreLikeCpp>,
}

pub(super) async fn load_like_cpp(
    world_configs: &wow_config::WorldConfigSet,
    db: &super::databases::DatabaseBootstrapLikeCpp,
    char_db: &Arc<CharacterDatabase>,
    core: &mut super::static_data_core::StaticDataCoreLikeCpp,
    skills: &mut super::static_data_skills_spells::StaticDataSkillsSpellsLikeCpp,
) -> Result<StaticDataItemsLikeCpp> {
    let (d, l) = (&core.data_dir, &core.locale);
    let mut script_name_interner = std::mem::replace(
        &mut core.script_name_interner,
        wow_data::ScriptNameInternerLikeCpp::new(),
    );
    // Load item appearance/equipment dependencies before canonical SpawnStore metadata.
    // C++ `ObjectMgr::LoadCreatureData` validates `creature.equipment_id` through
    // `ObjectMgr::GetEquipmentInfo`, including `-1` random selection, while loading
    // CreatureData.
    let item_appearance_store = load_db2_arc!(
        wow_data::ItemAppearanceStore,
        d,
        l,
        "ItemAppearance.db2",
        "item appearances"
    );
    let item_modified_appearance_store = load_db2_arc!(
        wow_data::ItemModifiedAppearanceStore,
        d,
        l,
        "ItemModifiedAppearance.db2",
        "item modified appearances"
    );
    let destructible_model_data_store = load_db2_arc!(
        wow_data::DestructibleModelDataStore,
        d,
        l,
        "DestructibleModelData.db2",
        "destructible model data"
    );
    wow_data::DestructibleModelDataStore::install_global_live_store_like_cpp(Some(
        destructible_model_data_store,
    ));
    use wow_persistence::ItemSparseSellPriceHotfixPersistencePortLikeCpp as _;
    let (official_item_prices, custom_item_prices) =
        wow_database::MariaDbItemSparseSellPriceHotfixPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.hotfix_db,
        ))
        .load_item_sparse_sell_price_hotfix_rows_like_cpp()
        .await
        .into_sell_price_pairs_like_cpp()
        .map_err(anyhow::Error::msg)?;
    let item_stats_store = Arc::new(
        wow_data::ItemStatsStore::load(d, l)
            .context("Failed to load ItemSparse.db2 — check DataDir and DBC.Locale config")?
            .apply_hotfix_sell_price_overlays_like_cpp(
                official_item_prices,
                custom_item_prices,
                &core.db2_hotfix_removals,
            )?,
    );
    wow_data::ItemStatsStore::install_global_live_store_like_cpp(Some(Arc::clone(
        &item_stats_store,
    )));
    info!(
        "Loaded {} items with stat modifiers from ItemSparse.db2",
        item_stats_store.len()
    );
    let character_loadout_store = load_db2_arc!(
        wow_data::character_progression::CharacterLoadoutStore,
        d,
        l,
        "CharacterLoadout.db2",
        "character loadouts"
    );
    let character_loadout_item_store = load_db2_arc!(
        wow_data::character_progression::CharacterLoadoutItemStore,
        d,
        l,
        "CharacterLoadoutItem.db2",
        "character loadout items"
    );
    let creature_equipment_store = Arc::new(
        crate::world::object_catalog::load_creature_equipment_like_cpp(
            &db.world_object_catalog_persistence,
            |entry| core.creature_template_lifecycle_store.get(entry).is_some(),
            |item_id| {
                item_stats_store
                    .sparse_template(item_id)
                    .map(|template| template.inventory_type as u8)
            },
            |item_id, appearance_mod_id| {
                item_modified_appearance_store
                    .get_for_item(item_id, appearance_mod_id)
                    .is_some()
            },
            |item_id| {
                item_modified_appearance_store
                    .get_default_for_item(item_id)
                    .and_then(|entry| u16::try_from(entry.item_appearance_modifier_id).ok())
            },
        )
        .await
        .context("Failed to load C++ creature equipment templates")?,
    );
    info!(
        "Loaded {} C++ creature equipment templates",
        creature_equipment_store.len()
    );
    let game_event_persistence: Arc<dyn wow_persistence::GameEventPersistencePortLikeCpp> =
        Arc::new(
            wow_database::MariaDbGameEventPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
        );
    let game_event_world_catalog: Arc<
        dyn wow_persistence::GameEventWorldCatalogPersistencePortLikeCpp,
    > = Arc::new(
        wow_database::MariaDbGameEventWorldCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.world_db,
        )),
    );
    let canonical_spawn_metadata = spawn_and_events::load_canonical_spawn_metadata_phase_like_cpp(
        &db.world_db,
        &game_event_persistence,
        &game_event_world_catalog,
        &core.map_store,
        &skills.map_difficulty_store,
        &core.gameobject_template_lifecycle_store,
        &core.spawn_group_store,
        &creature_equipment_store,
        &skills.area_trigger_template_store,
        &skills.spell_store,
        &mut script_name_interner,
    )
    .await?;
    let mut script_name_interner = Arc::new(script_name_interner);
    info!(
        "Built C++ ScriptNameContainer core from loaded template/scene/area-trigger/spawn stores: {} names ({} DB-bound)",
        script_name_interner.len_like_cpp(),
        script_name_interner.all_db_script_names_like_cpp().len()
    );
    let respawn_persistence: Arc<dyn RespawnPersistencePortLikeCpp> = Arc::new(
        wow_database::MariaDbRespawnPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
    );
    let (persisted_respawn_times, persisted_respawn_report) =
        load_persisted_respawn_times_like_cpp(
            respawn_persistence.as_ref(),
            &canonical_spawn_metadata,
        )
        .await
        .context("Failed to load persisted respawn times from character database")?;
    let persisted_respawn_times = Arc::new(persisted_respawn_times);
    info!(
        "Loaded persisted C++ respawn timers: rows={} loaded={} maps={} timers={} invalid-type={} unsupported-areatrigger={} missing-spawn-metadata={}",
        persisted_respawn_report.rows,
        persisted_respawn_report.loaded,
        persisted_respawn_times.maps_len(),
        persisted_respawn_times.respawns_len(),
        persisted_respawn_report.invalid_type,
        persisted_respawn_report.unsupported_area_trigger,
        persisted_respawn_report.missing_spawn_metadata,
    );
    let waypoint_paths = canonical_spawn_metadata.waypoint_paths_like_cpp().clone();
    let canonical_spawn_metadata: SharedCanonicalSpawnMetadataLikeCpp =
        Arc::new(Mutex::new(canonical_spawn_metadata));
    let world_state_startup: Arc<dyn wow_persistence::WorldStateStartupPersistencePortLikeCpp> =
        Arc::new(
            wow_database::MariaDbWorldStateStartupPersistenceAdapterLikeCpp::new(
                Arc::clone(&db.world_db),
                Arc::clone(&char_db),
            ),
        );
    let (world_state_mgr, world_state_mgr_report) =
        spawn_store_loader::load_world_state_mgr_like_cpp(
            world_state_startup.as_ref(),
            &core.map_store,
            &core.area_table_store,
        )
        .await
        .context("Failed to load C++ WorldStateMgr startup state")?;
    info!(
        "Loaded C++ WorldStateMgr startup state: template rows={} loaded={} skipped-map-list={} skipped-area-list={} realm-area-ignored={} saved rows={} applied={} skipped-unknown={}",
        world_state_mgr_report.template_rows,
        world_state_mgr_report.templates_loaded,
        world_state_mgr_report.skipped_invalid_map_list,
        world_state_mgr_report.skipped_invalid_area_list,
        world_state_mgr_report.realm_area_requirements_ignored,
        world_state_mgr_report.saved_rows,
        world_state_mgr_report.saved_applied,
        world_state_mgr_report.saved_skipped_unknown,
    );
    let world_state_mgr: SharedWorldStateMgrLikeCpp = Arc::new(Mutex::new(world_state_mgr));
    let mount_catalog_persistence = wow_database::MariaDbMountCatalogPersistenceAdapterLikeCpp::new(
        Arc::clone(&db.hotfix_db),
        Arc::clone(&db.world_db),
    );
    let (mount_store, mount_hotfix_rows) =
        catalogs::mount::load_mount_store_like_cpp(d, l, &mount_catalog_persistence)
            .await
            .context("Failed to load Mount.db2 / hotfix rows")?;
    if mount_hotfix_rows != 0 {
        info!("Loaded {mount_hotfix_rows} Mount hotfix rows");
    }
    let mount_store = Arc::new(mount_store);
    info!("Loaded {} mounts from Mount.db2", mount_store.len());
    let mount_definition_store = load_async_arc_logged(
        catalogs::mount::load_mount_definition_store_like_cpp(
            &mount_store,
            &mount_catalog_persistence,
        ),
        "Failed to load mount_definitions",
        |s| {
            info!(
                "Loaded {} faction-specific mount definitions from mount_definitions",
                s.len()
            )
        },
    )
    .await?;
    let (mount_capability_store, mount_capability_hotfix_rows) =
        catalogs::mount::load_mount_capability_store_like_cpp(d, l, &mount_catalog_persistence)
            .await
            .context("Failed to load MountCapability.db2 / hotfix rows")?;
    if mount_capability_hotfix_rows != 0 {
        info!("Loaded {mount_capability_hotfix_rows} MountCapability hotfix rows");
    }
    let mount_capability_store = Arc::new(mount_capability_store);
    info!(
        "Loaded {} mount capabilities from MountCapability.db2",
        mount_capability_store.len()
    );
    let (mount_type_x_capability_store, mount_type_x_capability_hotfix_rows) =
        catalogs::mount::load_mount_type_x_capability_store_like_cpp(
            d,
            l,
            &mount_catalog_persistence,
        )
        .await
        .context("Failed to load MountTypeXCapability.db2 / hotfix rows")?;
    if mount_type_x_capability_hotfix_rows != 0 {
        info!("Loaded {mount_type_x_capability_hotfix_rows} MountTypeXCapability hotfix rows");
    }
    let mount_type_x_capability_store = Arc::new(mount_type_x_capability_store);
    info!(
        "Loaded {} mount type capability rows from MountTypeXCapability.db2",
        mount_type_x_capability_store.len()
    );
    let (mount_x_display_store, mount_x_display_hotfix_rows) =
        catalogs::mount::load_mount_x_display_store_like_cpp(d, l, &mount_catalog_persistence)
            .await
            .context("Failed to load MountXDisplay.db2 / hotfix rows")?;
    if mount_x_display_hotfix_rows != 0 {
        info!("Loaded {mount_x_display_hotfix_rows} MountXDisplay hotfix rows");
    }
    let mount_x_display_store = Arc::new(mount_x_display_store);
    info!(
        "Loaded {} mount display rows from MountXDisplay.db2",
        mount_x_display_store.len()
    );
    let heirloom_store = load_db2_arc!(wow_data::HeirloomStore, d, l, "Heirloom.db2", "heirlooms");
    let toy_store = load_db2_arc!(wow_data::ToyStore, d, l, "Toy.db2", "toys");
    let faction_store = load_db2_id!(d, l, "Faction.db2");
    let achievement_store = load_db2_id!(d, l, "Achievement.db2");
    let criteria_store = load_db2_id!(d, l, "Criteria.db2");
    let battlemaster_list_store = load_db2_id!(d, l, "BattlemasterList.db2");
    let mut battlemaster_list_typed_store = wow_data::BattlemasterListStore::load(d, l)
        .context("Failed to load typed BattlemasterList.db2 HolidayWorldState store")?;
    if let Ok(entries) =
        wow_database::world::load_battlemaster_npc_entries_like_cpp(&db.world_db).await
    {
        battlemaster_list_typed_store.set_battlemaster_npc_entries_like_cpp(entries);
    }
    let battlemaster_list_typed_store =
        wow_data::BattlemasterListStore::install_global_live_store_like_cpp(Arc::new(
            battlemaster_list_typed_store,
        ));
    let char_titles_store = load_db2_id!(d, l, "CharTitles.db2");
    let char_titles_typed_store = load_db2_arc!(
        wow_data::CharTitlesStore,
        d,
        l,
        "CharTitles.db2",
        "character titles"
    );
    let battle_pet_species_store = load_db2_id!(d, l, "BattlePetSpecies.db2");
    let scenario_step_store = load_db2_id!(d, l, "ScenarioStep.db2");
    let scene_script_package_store = load_db2_id!(d, l, "SceneScriptPackage.db2");
    let player_condition_store =
        load_db2_plain!(wow_data::PlayerConditionStore, d, l, "PlayerCondition.db2");
    let condition_presence_persistence =
        wow_database::MariaDbConditionPresencePersistenceAdapter::new(Arc::clone(&db.hotfix_db));
    let condition_presence_catalog =
        crate::hotfix::condition_presence::load_condition_presence_catalog(
            d,
            l,
            &condition_presence_persistence,
            &core.db2_hotfix_removals,
        )
        .await
        .context("Failed to load effective PlayerCondition/UnitCondition presence")?;
    let adventure_map_poi_store = load_db2_arc!(
        wow_data::AdventureMapPoiStore,
        d,
        l,
        "AdventureMapPOI.db2",
        "adventure map POIs"
    );
    let content_tuning_store = load_db2_arc!(
        wow_data::progression_rewards::ContentTuningStore,
        d,
        l,
        "ContentTuning.db2",
        "content tuning rows"
    );
    let world_state_expression_store = load_db2_plain!(
        wow_data::WorldStateExpressionStore,
        d,
        l,
        "WorldStateExpression.db2"
    );
    let conversation_line_store = load_db2_id!(d, l, "ConversationLine.db2");
    let conversation_line_template_store = load_async_arc(
        crate::world::reference_catalog::load_filtering_world_id_store_like_cpp(
            &db.world_reference_catalog_persistence,
            wow_persistence::WorldObjectIdCatalogKindLikeCpp::ConversationLineTemplate,
            |line_id| conversation_line_store.contains(line_id),
        ),
        "Failed to load conversation_line_template ids for C++ ConditionMgr validation",
    )
    .await?;
    info!(
        "Loaded condition validation DB2 id stores: {} factions, {} achievements, {} criteria, {} battlemaster lists, {} typed battlemaster holiday-world-state rows, {} titles, {} battle pet species, {} scenario steps, {} scene script packages, {} player conditions, {} world state expressions, {} conversation lines",
        faction_store.len(),
        achievement_store.len(),
        criteria_store.len(),
        battlemaster_list_store.len(),
        battlemaster_list_typed_store.len(),
        char_titles_store.len(),
        battle_pet_species_store.len(),
        scenario_step_store.len(),
        scene_script_package_store.len(),
        player_condition_store.len(),
        world_state_expression_store.len(),
        conversation_line_store.len()
    );
    info!(
        "Loaded condition validation conversation line template store: {} templates",
        conversation_line_template_store.len()
    );
    // Load ItemSearchName.db2 for CollectionMgr::CanAddAppearance item-name existence gate.
    let item_search_name_store = load_db2_arc!(
        wow_data::ItemSearchNameStore,
        d,
        l,
        "ItemSearchName.db2",
        "item search-name rows"
    );
    let trinity_string_store = load_async_arc_logged(
        crate::world::auxiliary_catalog::load_trinity_strings_like_cpp(
            &db.world_auxiliary_catalog_persistence,
        ),
        "Failed to load C++ trinity_string rows",
        |s| info!("Loaded {} C++ trinity_string rows", s.len()),
    )
    .await?;
    // Load battle-pet stat DB2 stores used by BattlePet::CalculateStats.
    let battle_pet_breed_quality_store = load_db2_plain!(
        wow_data::BattlePetBreedQualityStore,
        d,
        l,
        "BattlePetBreedQuality.db2"
    );
    let battle_pet_breed_state_store = load_db2_plain!(
        wow_data::BattlePetBreedStateStore,
        d,
        l,
        "BattlePetBreedState.db2"
    );
    let battle_pet_species_entry_store = load_db2_plain!(
        wow_data::BattlePetSpeciesStore,
        d,
        l,
        "BattlePetSpecies.db2"
    );
    let battle_pet_species_state_store = load_db2_plain!(
        wow_data::BattlePetSpeciesStateStore,
        d,
        l,
        "BattlePetSpeciesState.db2"
    );
    let battle_pet_xp_game_table = load_db2_ctx!(
        wow_data::BattlePetXpGameTableLikeCpp,
        &core.data_dir,
        "Failed to load gt/BattlePetXP.txt — check DataDir config"
    );
    let combat_ratings_game_table = load_db2_ctx!(
        wow_data::CombatRatingsGameTableLikeCpp,
        &core.data_dir,
        "Failed to load gt/CombatRatings.txt - check DataDir config"
    );
    info!(
        "Loaded battle-pet stat DB2 stores: {} quality rows, {} breed-state rows, {} species rows, {} species-state rows; BattlePetXP rows={}; CombatRatings rows={}",
        battle_pet_breed_quality_store.len(),
        battle_pet_breed_state_store.len(),
        battle_pet_species_entry_store.len(),
        battle_pet_species_state_store.len(),
        battle_pet_xp_game_table.len(),
        combat_ratings_game_table.len()
    );
    let shield_block_regular_game_table = load_db2_ctx!(
        wow_data::ShieldBlockRegularGameTableLikeCpp,
        &core.data_dir,
        "Failed to load gt/ShieldBlockRegular.txt - check DataDir config"
    );
    info!(
        "Loaded ShieldBlockRegular game table: {} rows",
        shield_block_regular_game_table.len()
    );
    // Load TransmogSet.db2 and TransmogSetItem.db2 for DB2Manager transmog indexes.
    let transmog_set_store = load_db2_arc!(
        wow_data::TransmogSetStore,
        d,
        l,
        "TransmogSet.db2",
        "transmog sets"
    );
    let transmog_set_item_store = Arc::new(
        wow_data::TransmogSetItemStore::load_with_sets(d, l, &transmog_set_store)
            .context("Failed to load TransmogSetItem.db2 — check DataDir and DBC.Locale config")?,
    );
    info!(
        "Loaded {} transmog set items from TransmogSetItem.db2",
        transmog_set_item_store.len()
    );
    let taxi_nodes_store =
        wow_data::TaxiNodesDb2Store::load(d, l).context("Failed to load TaxiNodes.db2")?;
    let player_create_taxi_path_store = wow_data::TaxiPathStore::load(d, l)
        .context("Failed to load TaxiPath.db2 for C++ playercreateinfo")?;
    let player_create_taxi_path_node_store = wow_data::TaxiPathNodeStore::load(d, l)
        .context("Failed to load TaxiPathNode.db2 for C++ playercreateinfo")?;
    let taxi_network_catalog = Arc::new(wow_data::TaxiNetworkCatalogLikeCpp::from_stores_like_cpp(
        &taxi_nodes_store,
        &player_create_taxi_path_store,
        &player_create_taxi_path_node_store,
    ));
    let cinematic_sequences_store = Arc::new(
        wow_data::CinematicSequencesStore::load(d, l)
            .context("Failed to load CinematicSequences.db2")?,
    );
    let player_create_info_store = Arc::new(
        crate::player::creation_catalog::load_player_create_info_store_like_cpp(
            &db.player_creation_catalog_persistence,
            &core.map_store,
            &skills.chr_races_store,
            &skills.chr_classes_store,
            &skills.chr_model_store,
            &skills.chr_race_x_chr_model_store,
            &core.gameobject_template_lifecycle_store,
            &player_create_taxi_path_store,
            &player_create_taxi_path_node_store,
        )
        .await
        .context("Failed to load C++ playercreateinfo base store")?,
    );
    let player_create_info_report = player_create_info_store.load_report_like_cpp().clone();
    info!(
        loaded = player_create_info_report.loaded,
        skipped_invalid_race = player_create_info_report.skipped_invalid_race,
        skipped_invalid_class = player_create_info_report.skipped_invalid_class,
        skipped_missing_gender_models = player_create_info_report.skipped_missing_gender_models,
        skipped_invalid_position = player_create_info_report.skipped_invalid_position,
        skipped_instanceable_map = player_create_info_report.skipped_instanceable_map,
        discarded_invalid_npe_map = player_create_info_report.discarded_invalid_npe_map,
        discarded_invalid_npe_transport = player_create_info_report.discarded_invalid_npe_transport,
        "Loaded C++ player create base definitions"
    );
    let valid_player_race_classes: Vec<_> = player_create_info_store
        .race_class_combinations_like_cpp()
        .collect();
    // C++ ObjectMgr::LoadPlayerInfo: class/level stats + race modifiers
    // only for `_playerInfo` race/class pairs, with create mana read from
    // gt/BaseMp.txt.
    let player_stats = load_async_arc_logged(
        crate::player::base_stats::load_player_base_stats_like_cpp(
            &db.player_base_stats_persistence,
            &core.data_dir,
            world_config_u8(&world_configs, "CONFIG_MAX_PLAYER_LEVEL", 80),
            &valid_player_race_classes,
        ),
        "Failed to load C++ player class/race level stats",
        |s| {
            info!(
                "Loaded {} C++ player race/class/level stat entries",
                s.len()
            )
        },
    )
    .await?;
    let player_create_cast_spell_store = load_async_arc(
        crate::player::creation_catalog::load_player_create_cast_spell_store_like_cpp(
            &db.player_creation_catalog_persistence,
        ),
        "Failed to load playercreateinfo_cast_spell",
    )
    .await?;
    let player_create_cast_spell_report = player_create_cast_spell_store
        .load_report_like_cpp()
        .clone();
    info!(
        loaded_assignments = player_create_cast_spell_report.loaded_assignments,
        skipped_invalid_race_mask = player_create_cast_spell_report.skipped_invalid_race_mask,
        skipped_invalid_class_mask = player_create_cast_spell_report.skipped_invalid_class_mask,
        skipped_invalid_create_mode = player_create_cast_spell_report.skipped_invalid_create_mode,
        "Loaded C++ player create cast spell assignments"
    );
    let player_create_custom_spell_store = load_async_arc(
        crate::player::creation_catalog::load_player_create_custom_spell_store_like_cpp(
            &db.player_creation_catalog_persistence,
        ),
        "Failed to load playercreateinfo_spell_custom",
    )
    .await?;
    let player_create_custom_spell_report = player_create_custom_spell_store
        .load_report_like_cpp()
        .clone();
    info!(
        loaded_assignments = player_create_custom_spell_report.loaded_assignments,
        skipped_invalid_race_mask = player_create_custom_spell_report.skipped_invalid_race_mask,
        skipped_invalid_class_mask = player_create_custom_spell_report.skipped_invalid_class_mask,
        "Loaded C++ player create custom spell assignments"
    );
    let (gameobject_quest_item_store, creature_quest_item_store) =
        catalogs::quest_item::load_quest_item_catalogs_like_cpp(
            &wow_database::MariaDbQuestItemCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
                &db.world_db,
            )),
            |entry| {
                core.gameobject_template_lifecycle_store
                    .get(entry)
                    .is_some()
            },
            |entry| core.creature_template_lifecycle_store.get(entry).is_some(),
            |item_id| item_stats_store.sparse_template(item_id).is_some(),
        )
        .await?;
    let gameobject_quest_item_store = Arc::new(gameobject_quest_item_store);
    let _creature_quest_item_store = Arc::new(creature_quest_item_store);
    let world_query_catalog_persistence =
        wow_database::world::query_catalog_adapter::MariaDbWorldQueryCatalogPersistenceAdapterLikeCpp::new(
            Arc::clone(&db.world_db),
        );
    let (creature_query_catalog, gameobject_query_catalog, page_text_catalog) =
        crate::world::query_catalog::load_like_cpp(&world_query_catalog_persistence)
            .await
            .context("Failed to load immutable C++ ObjectMgr query catalogs")?;
    let object_mgr_catalogs = Arc::new(wow_world::session::ObjectMgrCatalogsLikeCpp {
        creature: Arc::new(creature_query_catalog),
        gameobject: Arc::new(gameobject_query_catalog),
        gameobject_quest_items: gameobject_quest_item_store,
        page_text: Arc::new(page_text_catalog),
    });
    info!(
        creatures = object_mgr_catalogs.creature.len(),
        gameobjects = object_mgr_catalogs.gameobject.len(),
        pages = object_mgr_catalogs.page_text.len(),
        "Loaded immutable C++ ObjectMgr query capability"
    );
    // C++ global DB2 stores used by Item::CalculateDurabilityRepairCost.
    let durability_costs_store = load_db2_arc!(
        wow_data::DurabilityCostsStore,
        d,
        l,
        "DurabilityCosts.db2",
        "durability cost rows"
    );
    let durability_quality_store = load_db2_arc!(
        wow_data::DurabilityQualityStore,
        d,
        l,
        "DurabilityQuality.db2",
        "durability quality rows"
    );
    let item_effect_store = load_db2_arc!(
        wow_data::ItemEffectStore,
        d,
        l,
        "ItemEffect.db2",
        "item effects"
    );
    // Load Lock.db2 for C++ sLockStore existence checks during CMSG_OPEN_ITEM.
    let lock_store = load_db2_arc!(wow_data::LockStore, d, l, "Lock.db2", "locks");
    // Load ItemRandomSuffix.db2 for C++ ApplyEnchantment random suffix amount resolution.
    let item_random_suffix_store = load_db2_arc!(
        wow_data::ItemRandomSuffixStore,
        d,
        l,
        "ItemRandomSuffix.db2",
        "item random suffixes"
    );
    // Load ItemRandomProperties.db2 and RandPropPoints.db2 plus the world-table
    // random enchantment groups for C++ ItemEnchantmentMgr::GenerateRandomProperties.
    let item_random_properties_store = load_db2_arc!(
        wow_data::ItemRandomPropertiesStore,
        d,
        l,
        "ItemRandomProperties.db2",
        "item random properties"
    );
    // Load ItemSpecOverride.db2 for C++ ObjectMgr::LoadItemTemplates ItemSpecClassMask primary path.
    let item_spec_override_store = load_db2_arc!(
        wow_data::ItemSpecOverrideStore,
        d,
        l,
        "ItemSpecOverride.db2",
        "item spec overrides"
    );
    let rand_prop_points_store = load_db2_arc!(
        wow_data::RandPropPointsStore,
        d,
        l,
        "RandPropPoints.db2",
        "random property point rows"
    );
    // Load ItemDisenchantLoot.db2 for C++ sItemDisenchantLootStore lookup.
    let item_disenchant_loot_store = load_db2_arc!(
        wow_data::ItemDisenchantLootStore,
        d,
        l,
        "ItemDisenchantLoot.db2",
        "item disenchant loot rows"
    );
    let item_random_enchantment_persistence =
        wow_database::MariaDbItemRandomEnchantmentCatalogPersistenceAdapterLikeCpp::new(
            Arc::clone(&db.world_db),
        );
    let item_random_enchantment_template_store = load_async_arc(
        catalogs::item_random_enchantment::load_item_random_enchantment_store_like_cpp(
            &item_random_enchantment_persistence,
            &item_random_properties_store,
            &item_random_suffix_store,
        ),
        "Failed to load item_random_enchantment_template",
    )
    .await?;
    // Load SpellItemEnchantment.db2 for ApplyEnchantment and arena enchantment checks.
    let spell_item_enchantment_store = load_db2_arc!(
        wow_data::SpellItemEnchantmentStore,
        d,
        l,
        "SpellItemEnchantment.db2",
        "spell item enchantments"
    );
    let spell_item_enchantment_condition_store = load_db2_arc!(
        wow_data::SpellItemEnchantmentConditionStore,
        d,
        l,
        "SpellItemEnchantmentCondition.db2",
        "spell item enchantment conditions"
    );
    let gem_properties_store = load_db2_arc!(
        wow_data::GemPropertiesStore,
        d,
        l,
        "GemProperties.db2",
        "gem properties"
    );
    let spell_enchant_proc_outcome =
        crate::static_data_overlay::load_spell_enchant_proc_store_like_cpp(
            &db.static_data_overlay_persistence,
            spell_item_enchantment_store.as_ref(),
        )
        .await
        .context("Failed to load C++ spell_enchant_proc_data rows")?;
    info!(
        "Loaded {} C++ spell_enchant_proc_data rows ({} missing enchantments)",
        spell_enchant_proc_outcome.loaded_row_count,
        spell_enchant_proc_outcome.errors.len()
    );
    // Build hotfix blob cache — pre-loads raw DB2 record bytes and hotfix DB overlays for DBReply.
    let mut hotfix_blob_cache = wow_data::build_hotfix_blob_cache(d, l);
    let [hotfix_blobs, hotfix_data, hotfix_optional_data] =
        crate::hotfix_delivery_metadata::load_hotfix_delivery_metadata_like_cpp(
            &mut hotfix_blob_cache,
            &core.hotfix_delivery_metadata_persistence,
            &core.locale,
        )
        .await;
    match hotfix_blobs {
        Ok(n) => info!("HotfixBlobCache: loaded {n} hotfix_blob rows"),
        Err(e) => tracing::warn!("HotfixBlobCache: failed to load hotfix_blob rows: {e}"),
    }
    match hotfix_data {
        Ok(n) => info!("HotfixBlobCache: loaded {n} hotfix_data rows"),
        Err(e) => tracing::warn!("HotfixBlobCache: failed to load hotfix_data rows: {e}"),
    }
    match hotfix_optional_data {
        Ok(n) => info!("HotfixBlobCache: loaded {n} hotfix_optional_data rows"),
        Err(e) => tracing::warn!("HotfixBlobCache: failed to load hotfix_optional_data rows: {e}"),
    }
    let hotfix_blob_cache = Arc::new(hotfix_blob_cache);
    let tact_key_store = load_db2_arc_like_cpp!(
        wow_data::TactKeyStore,
        d,
        l,
        "Failed to load TactKey.db2",
        "Loaded {} TactKey rows from TactKey.db2",
        len
    );
    let summon_properties_store = load_db2_arc_like_cpp!(
        wow_data::SummonPropertiesStore,
        d,
        l,
        "Failed to load SummonProperties.db2",
        "Loaded {} SummonProperties rows from SummonProperties.db2",
        len
    );
    // Load spell metadata (cast time, cooldown, effects, etc.) — Phase 2
    let spell_radius_store = load_async_arc_logged(
        spell::core_db2_hotfix::load_spell_radius_store_like_cpp(
            d,
            l,
            &skills.spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellRadius authority",
        |s| info!("Loaded {} spell radius rows", s.len()),
    )
    .await?;
    let spell_range_store = load_async_arc_logged(
        spell::core_db2_hotfix::load_spell_range_store_like_cpp(
            d,
            l,
            &skills.spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellRange authority",
        |s| info!("Loaded {} spell range rows", s.len()),
    )
    .await?;
    let serverside_spell_effect_outcome =
        spell::acquisition_loader::load_serverside_spell_effects_like_cpp(
            &skills.spell_acquisition_startup_persistence,
            |spell_id| {
                skills
                    .spell_store
                    .contains_spell_info_any_difficulty_like_cpp(spell_id)
            },
            |difficulty_id| core.difficulty_store.get(difficulty_id).is_some(),
            |radius_id| spell_radius_store.get(radius_id).is_some(),
        )
        .await
        .context("Failed to load C++ serverside_spell_effect rows")?;
    let serverside_spell_effect_store = serverside_spell_effect_outcome.store;
    info!(
        "Loaded {} C++ serverside_spell_effect rows ({} validation errors; {} radius warnings)",
        serverside_spell_effect_outcome.loaded_effect_count,
        serverside_spell_effect_outcome.errors.len(),
        serverside_spell_effect_outcome.warnings.len()
    );
    let serverside_spell_outcome = spell::acquisition_loader::load_serverside_spells_like_cpp(
        &skills.spell_acquisition_startup_persistence,
        &serverside_spell_effect_store,
        |spell_id| skills.spell_name_store.get(spell_id).is_some(),
    )
    .await
    .context("Failed to load C++ serverside_spell rows")?;
    skills
        .spell_store
        .apply_serverside_spell_interrupts_like_cpp(&serverside_spell_outcome.store);
    let serverside_spell_store = Arc::new(serverside_spell_outcome.store);
    info!(
        "Loaded {} C++ serverside_spell rows ({} validation errors; authoritative SpellInfo insertion still pending)",
        serverside_spell_outcome.loaded_spell_count,
        serverside_spell_outcome.errors.len()
    );
    let spell_acquisition_bootstrap = spell::acquisition_loader::load_like_cpp(
        d,
        l,
        &skills.spell_acquisition_startup_persistence,
        &core.db2_hotfix_removals,
        &skills.spell_store,
        serverside_spell_store.as_ref(),
        core.difficulty_store.as_ref(),
        skills.skill_store.as_ref(),
    )
    .await
    .context("Failed to compose effective spell-acquisition stores")?;
    let spell_acquisition_catalog = spell_acquisition_bootstrap.catalog;
    let spell_chain_store = spell_acquisition_bootstrap.chain_store;
    let spell_learn_skill_store = spell_acquisition_bootstrap.learn_skill_store;
    let spell_learn_spell_store = spell_acquisition_bootstrap.learn_spell_store;
    let spell_custom_attribute_store = spell_acquisition_bootstrap.custom_attribute_store;
    // Load area trigger store (collision detection + teleportation)
    let area_trigger_world_catalogs =
        crate::area::trigger_world_catalog::load_area_trigger_world_catalogs_like_cpp(
            &wow_database::MariaDbAreaTriggerWorldCatalogPersistenceAdapterLikeCpp::new(
                Arc::clone(&db.world_db),
            ),
            core.area_trigger_db2_store.as_ref(),
            Arc::make_mut(&mut script_name_interner),
        )
        .await?;
    let area_trigger_store = area_trigger_world_catalogs.area_trigger_store;
    let area_trigger_script_outcome = area_trigger_world_catalogs.script_outcome;
    let area_trigger_script_store = Arc::new(area_trigger_script_outcome.store);
    info!(
        "Loaded {} C++ area trigger script bindings ({} skipped missing area trigger)",
        area_trigger_script_store.len(),
        area_trigger_script_outcome
            .report
            .skipped_missing_area_trigger
            .len()
    );
    let tavern_area_trigger_outcome = area_trigger_world_catalogs.tavern_outcome;
    let tavern_area_trigger_store = Arc::new(tavern_area_trigger_outcome.store);
    info!(
        "Loaded {} C++ tavern area triggers ({} rows seen; {} skipped missing AreaTrigger.db2)",
        tavern_area_trigger_store.len(),
        tavern_area_trigger_outcome.report.rows_seen,
        tavern_area_trigger_outcome
            .report
            .skipped_missing_area_trigger
            .len()
    );
    Ok(StaticDataItemsLikeCpp {
        item_appearance_store,
        item_modified_appearance_store,
        item_stats_store,
        character_loadout_store,
        character_loadout_item_store,
        creature_equipment_store,
        game_event_persistence,
        canonical_spawn_metadata,
        script_name_interner,
        respawn_persistence,
        persisted_respawn_times,
        waypoint_paths,
        world_state_mgr,
        mount_store,
        mount_definition_store,
        mount_capability_store,
        mount_type_x_capability_store,
        mount_x_display_store,
        heirloom_store,
        toy_store,
        faction_store,
        achievement_store,
        criteria_store,
        battlemaster_list_store,
        battlemaster_list_typed_store,
        char_titles_store,
        char_titles_typed_store,
        battle_pet_species_store,
        scenario_step_store,
        scene_script_package_store,
        player_condition_store,
        condition_presence_catalog,
        adventure_map_poi_store,
        content_tuning_store,
        conversation_line_template_store,
        item_search_name_store,
        trinity_string_store,
        battle_pet_breed_quality_store,
        battle_pet_breed_state_store,
        battle_pet_species_entry_store,
        battle_pet_species_state_store,
        battle_pet_xp_game_table,
        combat_ratings_game_table,
        shield_block_regular_game_table,
        transmog_set_item_store,
        taxi_network_catalog,
        cinematic_sequences_store,
        player_create_info_store,
        player_stats,
        player_create_cast_spell_store,
        player_create_custom_spell_store,
        object_mgr_catalogs,
        durability_costs_store,
        durability_quality_store,
        item_effect_store,
        lock_store,
        item_random_suffix_store,
        item_random_properties_store,
        item_spec_override_store,
        rand_prop_points_store,
        item_disenchant_loot_store,
        item_random_enchantment_template_store,
        spell_item_enchantment_store,
        spell_item_enchantment_condition_store,
        gem_properties_store,
        hotfix_blob_cache,
        tact_key_store,
        spell_radius_store,
        spell_range_store,
        summon_properties_store,
        serverside_spell_store,
        spell_acquisition_catalog,
        spell_chain_store,
        spell_learn_skill_store,
        spell_learn_spell_store,
        spell_custom_attribute_store,
        area_trigger_store,
        area_trigger_script_store,
        tavern_area_trigger_store,
    })
}
