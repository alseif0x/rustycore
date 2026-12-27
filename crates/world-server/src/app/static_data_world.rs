use super::super::*;
use super::{catalog_validation, load_async_arc};

pub(super) struct StaticDataWorldLikeCpp {
    pub quest_store: Arc<wow_data::quest::QuestStore>,
    pub quest_pool_store: Arc<wow_data::quest::QuestPoolStoreLikeCpp>,
    pub lfg_dungeon_store_like_cpp: Arc<wow_data::LfgDungeonStoreLikeCpp>,
    pub spell_world_catalog_persistence:
        wow_database::MariaDbSpellWorldCatalogPersistenceAdapterLikeCpp,
    pub spell_area_store: Arc<wow_data::SpellAreaStoreLikeCpp>,
    pub spell_script_names_store: Arc<wow_data::SpellScriptNamesStoreLikeCpp>,
    pub access_requirement_store: Arc<wow_data::AccessRequirementStoreLikeCpp>,
    pub disable_mgr: Arc<wow_data::DisableMgrLikeCpp>,
    pub mmap_disabled_map_ids: std::collections::HashSet<u32>,
    pub loot_stores: Arc<LootStores>,
    pub trainer_data_store: Arc<wow_data::TrainerStoreLikeCpp>,
    pub battle_pet_selection_store:
        Arc<wow_data::battle_pet_selection::BattlePetSelectionStoreLikeCpp>,
    pub player_xp_table: Arc<Vec<u32>>,
    pub exploration_base_xp_store: Arc<wow_data::ExplorationBaseXpStoreLikeCpp>,
    pub quest_xp_store: Arc<wow_data::quest_xp::QuestXpStore>,
    pub quest_money_reward_store: Arc<wow_data::progression_rewards::QuestMoneyRewardStore>,
    pub quest_v2_store: Arc<wow_data::progression_rewards::QuestV2Store>,
    pub quest_info_store: Arc<wow_data::progression_rewards::QuestInfoStore>,
    pub quest_package_item_store: Arc<wow_data::progression_rewards::QuestPackageItemStore>,
    pub spell_x_spell_visual_store: Arc<wow_data::SpellXSpellVisualStore>,
    pub quest_faction_reward_store: Arc<wow_data::progression_rewards::QuestFactionRewardStore>,
    pub progression_faction_store: Arc<wow_data::progression_rewards::FactionStore>,
    pub faction_template_store: Arc<wow_data::progression_rewards::FactionTemplateStore>,
    pub friendship_rep_reaction_store:
        Arc<wow_data::progression_rewards::FriendshipRepReactionStore>,
    pub paragon_reputation_store: Arc<wow_data::progression_rewards::ParagonReputationStore>,
    pub reputation_reward_rate_store: Arc<wow_data::reputation::ReputationRewardRateStoreLikeCpp>,
    pub creature_onkill_reputation_store:
        Arc<wow_data::reputation::CreatureOnKillReputationStoreLikeCpp>,
    pub reputation_spillover_template_store:
        Arc<wow_data::reputation::RepSpilloverTemplateStoreLikeCpp>,
    pub active_realm: RealmListEntryLikeCpp,
    pub realm_names: Arc<Vec<(u32, String, String)>>,
    pub win64_auth_seed: [u8; 16],
    pub realm_external_address: [u8; 4],
    pub realm_local_address: [u8; 4],
}

pub(super) async fn load_like_cpp(
    db: &super::databases::DatabaseBootstrapLikeCpp,
    char_db: &Arc<CharacterDatabase>,
    core: &super::static_data_core::StaticDataCoreLikeCpp,
    skills: &super::static_data_skills_spells::StaticDataSkillsSpellsLikeCpp,
    items: &super::static_data_items::StaticDataItemsLikeCpp,
) -> Result<StaticDataWorldLikeCpp> {
    let (d, l) = (&core.data_dir, &core.locale);
    // Load quest store (templates + objectives + NPC relations)
    let quest_store = load_async_arc(
        catalogs::quest::load_quests_like_cpp(&db.quest_catalog_persistence),
        "Failed to load quest store",
    )
    .await?;
    let quest_pool_store = catalogs::quest::load_quest_pool_store_arc_like_cpp(
        quest_store.as_ref(),
        &db.quest_catalog_persistence,
        &wow_database::MariaDbPeriodicQuestResetAdapterLikeCpp::new(Arc::clone(char_db)),
    )
    .await
    .context("Failed to load quest pool store")?;
    let lfg_load_outcome = catalogs::lfg_world::load_lfg_dungeon_store_like_cpp(
        &wow_database::MariaDbLfgWorldCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.world_db,
        )),
        skills.lfg_dungeons_store.as_ref(),
        skills.map_difficulty_store.as_ref(),
        quest_store.as_ref(),
    )
    .await
    .context("Failed to load C++ LFG dungeon store")?;
    let lfg_dungeon_store_like_cpp = Arc::new(lfg_load_outcome.store);
    info!(
        "Loaded {} C++ LFG dungeon rows ({} templates, {} rewards; {} skipped db2 type, {} skipped map difficulty)",
        lfg_dungeon_store_like_cpp.len(),
        lfg_load_outcome.report.loaded_templates,
        lfg_load_outcome.report.loaded_rewards,
        lfg_load_outcome.report.skipped_type.len(),
        lfg_load_outcome.report.skipped_missing_map_difficulty.len(),
    );
    if std::env::var_os("RUSTYCORE_LFG_TRACE").is_some() {
        for id in [
            205_u32, 210, 211, 212, 213, 215, 217, 219, 221, 226, 241, 242, 245, 249, 252, 253,
            254, 255, 256, 259, 260, 2447, 2452, 2471,
        ] {
            match lfg_dungeon_store_like_cpp.get(id) {
                Some(dungeon) => info!(
                    id,
                    entry = dungeon.entry_like_cpp(),
                    type_id = dungeon.type_id,
                    map = dungeon.map,
                    difficulty = dungeon.difficulty,
                    expansion = dungeon.expansion,
                    group = dungeon.group,
                    min_level = dungeon.min_level,
                    max_level = dungeon.max_level,
                    required_item_level = dungeon.required_item_level,
                    seasonal = dungeon.seasonal,
                    "RUST_LFG_TRACE dungeon"
                ),
                None => info!(id, "RUST_LFG_TRACE dungeon missing"),
            }
        }
        let random_ids = lfg_dungeon_store_like_cpp
            .random_and_active_seasonal_dungeon_entries_like_cpp(80, 2, |_| false);
        info!(
            ?random_ids,
            "RUST_LFG_TRACE random entries level80 expansion2"
        );
    }
    let spell_world_catalog_persistence =
        wow_database::MariaDbSpellWorldCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.world_db,
        ));
    let spell_area_outcome = crate::spell::world_catalog::load_spell_area_like_cpp(
        &spell_world_catalog_persistence,
        |spell_id| skills.spell_store.get(spell_id as i32).is_some(),
        |area_id| core.area_table_store.get(area_id).is_some(),
        |quest_id| quest_store.get(quest_id).is_some(),
    )
    .await
    .context("Failed to load C++ spell_area rows")?;
    let spell_area_store = Arc::new(spell_area_outcome.store);
    info!(
        "Loaded {} C++ spell_area rows ({} validation issues; SpellInfo no-aura-cancel mutation still pending)",
        spell_area_outcome.loaded_row_count,
        spell_area_outcome.errors.len()
    );
    let spell_script_names_outcome = crate::spell::world_catalog::load_spell_script_names_like_cpp(
        &spell_world_catalog_persistence,
        |spell_id| {
            skills.spell_store.get(spell_id as i32).is_some()
                || items
                    .serverside_spell_store
                    .get_serverside_spell_like_cpp(spell_id, 0)
                    .is_some()
        },
        Some(items.spell_chain_store.as_ref()),
    )
    .await
    .context("Failed to load C++ spell_script_names rows")?;
    let spell_script_names_store = Arc::new(spell_script_names_outcome.store);
    info!(
        "Loaded {} C++ spell_script_names rows -> {} bindings across {} spells ({} missing, {} empty, {} duplicate)",
        spell_script_names_outcome.report.loaded_row_count,
        spell_script_names_outcome.report.expanded_binding_count,
        spell_script_names_store.len_spells_like_cpp(),
        spell_script_names_outcome.report.skipped_missing_spell,
        spell_script_names_outcome.report.skipped_empty_name,
        spell_script_names_outcome.report.skipped_duplicate
    );
    let access_requirement_outcome =
        crate::world::auxiliary_catalog::load_access_requirements_like_cpp(
            &db.world_auxiliary_catalog_persistence,
            &core.map_store,
            &skills.map_difficulty_store,
            &core.item_store,
            quest_store.as_ref(),
            items.achievement_store.as_ref(),
        )
        .await
        .context("Failed to load C++ access_requirement rows")?;
    let access_requirement_store = Arc::new(access_requirement_outcome.store);
    info!(
        "Loaded {} C++ access requirement rows ({} rows seen; {} map/difficulty skips; {} reference clears)",
        access_requirement_outcome.report.loaded_rows,
        access_requirement_outcome.report.rows_seen,
        access_requirement_outcome.report.skipped_missing_map.len()
            + access_requirement_outcome
                .report
                .skipped_missing_difficulty
                .len(),
        access_requirement_outcome.report.cleared_missing_item.len()
            + access_requirement_outcome
                .report
                .cleared_missing_item2
                .len()
            + access_requirement_outcome
                .report
                .cleared_missing_quest_a
                .len()
            + access_requirement_outcome
                .report
                .cleared_missing_quest_h
                .len()
            + access_requirement_outcome
                .report
                .cleared_missing_achievement
                .len()
    );
    let disable_mgr = Arc::new(
        load_disable_mgr_like_cpp(
            &db.condition_disable_catalog_persistence,
            &core.map_store,
            &skills.map_difficulty_store,
            &skills.spell_store,
            quest_store.as_ref(),
            items.criteria_store.as_ref(),
            items.battlemaster_list_store.as_ref(),
        )
        .await?,
    );
    let mmap_disabled_map_ids = disable_mgr.disabled_mmap_map_ids_like_cpp();
    info!(
        "Loaded {} C++ mmap disable rows",
        mmap_disabled_map_ids.len()
    );
    let loaded_loot_stores = load_loot_stores_like_cpp(&db.world_db, &core.item_store)
        .await
        .context("Failed to load C++ LootTemplates_* foundation stores")?;
    let loot_reference_report = check_loot_references_like_cpp(&loaded_loot_stores);
    log_loot_reference_report_like_cpp(&loot_reference_report);
    let loot_condition_ids = load_loot_condition_ids_like_cpp(&db.world_db)
        .await
        .context("Failed to load C++ loot-template condition IDs")?;
    let mut loot_condition_report =
        check_loot_condition_links_like_cpp(&loaded_loot_stores, loot_condition_ids, |item_id| {
            core.item_store.get(item_id).is_some()
        });
    let loot_condition_reference_uses = load_loot_condition_reference_uses_like_cpp(&db.world_db)
        .await
        .context("Failed to load C++ loot-template condition reference uses")?;
    let condition_reference_template_ids =
        load_condition_reference_template_ids_like_cpp(&db.world_db)
            .await
            .context("Failed to load C++ condition reference template IDs")?;
    check_loot_condition_references_like_cpp(
        &mut loot_condition_report,
        loot_condition_reference_uses,
        condition_reference_template_ids,
    );
    log_loot_condition_link_report_like_cpp(&loot_condition_report);
    let loot_stores = Arc::new(loaded_loot_stores);
    let loaded_loot_templates: usize = loot_stores
        .values()
        .map(|store| store.templates().len())
        .sum();
    info!(
        "Loaded {} C++ loot-template stores with {} template IDs",
        loot_stores.len(),
        loaded_loot_templates
    );
    catalog_validation::load_and_validate_npc_vendor_and_aux_like_cpp(
        &db.world_db,
        &char_db,
        &db.gameplay_rule_catalog_persistence,
        &core.gameobject_template_lifecycle_store,
        &loot_stores,
    )
    .await?;
    let trainer_data_store = catalog_validation::load_trainer_catalog_phase_like_cpp(
        &db.world_db,
        &skills.spell_store,
        &items.serverside_spell_store,
        &core.difficulty_store,
        &skills.skill_line_store,
        &core.creature_template_store,
        &core.gossip_store,
    )
    .await?;
    // C++ loads breeds and qualities independently and tolerates either
    // unavailable table as an empty catalog.
    let battle_pet_selection_store = Arc::new(
        catalogs::battle_pet_selection::load_battle_pet_selection_store_like_cpp(
            &wow_database::MariaDbBattlePetSelectionCatalogPersistenceAdapterLikeCpp::new(
                Arc::clone(&db.world_db),
            ),
            |species| {
                items
                    .battle_pet_species_entry_store
                    .get(species)
                    .map(|entry| entry.flags)
            },
        )
        .await,
    );
    info!(
        "Loaded {} battle-pet breed/quality selection rows",
        battle_pet_selection_store.len_like_cpp()
    );
    catalog_validation::load_and_validate_faction_change_like_cpp(
        &db.gameplay_rule_catalog_persistence,
        &items.achievement_store,
        &quest_store,
        &items.faction_store,
        &skills.spell_store,
        &items.char_titles_store,
        &items.item_stats_store,
    )
    .await?;
    // Load player_xp_for_level table
    let player_xp_table = {
        let stmt = db
            .world_db
            .prepare(WorldStatements::SEL_PLAYER_XP_FOR_LEVEL);
        let mut table = vec![0u32; 82]; // index = level, 0=unused, 81=max
        if let Ok(result) = db.world_db.query(&stmt).await {
            let mut r = result;
            loop {
                let lvl: u8 = r.try_read::<u8>(0).unwrap_or(0);
                let xp: u32 = r
                    .try_read::<u32>(1)
                    .or_else(|| r.try_read::<i32>(1).map(|value| value as u32))
                    .unwrap_or(0);
                if (lvl as usize) < table.len() {
                    table[lvl as usize] = xp;
                }
                if !r.next_row() {
                    break;
                }
            }
        }
        Arc::new(table)
    };
    let exploration_base_xp_store = Arc::new(
        catalogs::exploration_base_xp::load_exploration_base_xp_catalog_like_cpp(
            &wow_database::MariaDbExplorationBaseXpCatalogPersistenceAdapterLikeCpp::new(
                Arc::clone(&db.world_db),
            ),
        )
        .await?,
    );
    // Load QuestXP.db2 for accurate XP rewards
    let dbc_path = format!("{}/dbc/{}", core.data_dir, core.locale);
    let quest_xp_store = Arc::new(
        wow_data::quest_xp::QuestXpStore::load(&dbc_path).unwrap_or_else(|e| {
            tracing::warn!("QuestXP.db2 not loaded ({e}), using fallback XP table");
            wow_data::quest_xp::QuestXpStore::default()
        }),
    );
    let quest_money_reward_store = load_db2_plain!(
        wow_data::progression_rewards::QuestMoneyRewardStore,
        d,
        l,
        "QuestMoneyReward.db2"
    );
    let quest_v2_store = load_db2_plain!(
        wow_data::progression_rewards::QuestV2Store,
        d,
        l,
        "QuestV2.db2"
    );
    let quest_info_store = load_db2_plain!(
        wow_data::progression_rewards::QuestInfoStore,
        d,
        l,
        "QuestInfo.db2"
    );
    let quest_package_item_store = load_db2_plain!(
        wow_data::progression_rewards::QuestPackageItemStore,
        d,
        l,
        "QuestPackageItem.db2"
    );
    catalog_validation::load_and_validate_player_choice_like_cpp(
        &db.world_db,
        &items.char_titles_store,
        &quest_package_item_store,
        &skills.skill_line_store,
        &items.item_stats_store,
        &items.faction_store,
        &core.currency_types_store,
    )
    .await?;
    let spell_visual_store = wow_data::SpellVisualStore::load(d, l)
        .context("Failed to load SpellVisual.db2 for C++ jump_charge_params validation")?;
    let spell_x_spell_visual_store = load_async_arc(
        spell::core_db2_hotfix::load_spell_x_spell_visual_store_like_cpp(
            d,
            l,
            &skills.spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellXSpellVisual authority for creature casts",
    )
    .await?;
    catalog_validation::load_and_validate_jump_charge_like_cpp(
        &db.world_db,
        &spell_visual_store,
        &skills.curve_store,
    )
    .await?;
    let quest_faction_reward_store = load_db2_plain!(
        wow_data::progression_rewards::QuestFactionRewardStore,
        d,
        l,
        "QuestFactionReward.db2"
    );
    let progression_faction_store = load_db2_plain!(
        wow_data::progression_rewards::FactionStore,
        d,
        l,
        "Faction.db2 progression store"
    );
    let faction_template_store = load_db2_plain!(
        wow_data::progression_rewards::FactionTemplateStore,
        d,
        l,
        "FactionTemplate.db2"
    );
    let friendship_rep_reaction_store = load_db2_plain!(
        wow_data::progression_rewards::FriendshipRepReactionStore,
        d,
        l,
        "FriendshipRepReaction.db2"
    );
    let paragon_reputation_store = load_db2_plain!(
        wow_data::progression_rewards::ParagonReputationStore,
        d,
        l,
        "ParagonReputation.db2"
    );
    let reputation_catalog_persistence =
        wow_database::MariaDbReputationCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &db.world_db,
        ));
    let (reputation_reward_rate_store, reputation_reward_rate_report) =
        catalogs::reputation::load_reward_rate_store_like_cpp(
            &reputation_catalog_persistence,
            &progression_faction_store,
        )
        .await
        .context("Failed to load reputation_reward_rate")?;
    let reputation_reward_rate_store = Arc::new(reputation_reward_rate_store);
    tracing::info!(
        loaded = reputation_reward_rate_store.len(),
        skipped = reputation_reward_rate_report.skipped.len(),
        "Loaded reputation_reward_rate like C++"
    );
    let (creature_onkill_reputation_store, creature_onkill_reputation_report) =
        catalogs::reputation::load_creature_onkill_store_like_cpp(
            &reputation_catalog_persistence,
            &core.creature_template_lifecycle_store,
            &progression_faction_store,
        )
        .await
        .context("Failed to load creature_onkill_reputation")?;
    let creature_onkill_reputation_store = Arc::new(creature_onkill_reputation_store);
    tracing::info!(
        loaded = creature_onkill_reputation_store.len(),
        skipped = creature_onkill_reputation_report.skipped.len(),
        "Loaded creature_onkill_reputation like C++"
    );
    let (reputation_spillover_template_store, reputation_spillover_template_report) =
        catalogs::reputation::load_spillover_template_store_like_cpp(
            &reputation_catalog_persistence,
            &progression_faction_store,
        )
        .await
        .context("Failed to load reputation_spillover_template")?;
    let reputation_spillover_template_store = Arc::new(reputation_spillover_template_store);
    tracing::info!(
        loaded = reputation_spillover_template_store.len(),
        skipped = reputation_spillover_template_report.skipped.len(),
        "Loaded reputation_spillover_template like C++"
    );
    let active_realm = load_realm_info_from_snapshot_like_cpp(&db.realm_list, db.realm_id)?;
    let realm_names = realm_name_records_from_snapshot_like_cpp(&db.realm_list);
    // Wave P2.206 (`WeatherMgr::LoadWeatherData`, `WeatherMgr.cpp:43-102`, `World.cpp:840, 1228`):
    wow_map::set_global_weather_config_like_cpp(wow_map::WeatherRuntimeConfigLikeCpp {
        enabled: wow_config::get_value_default("ActivateWeather", true),
        change_interval_ms: wow_config::get_value_default(
            "ChangeWeatherInterval",
            wow_map::DEFAULT_CHANGE_WEATHER_INTERVAL_MS_LIKE_CPP,
        ),
    });
    match wow_database::world::load_game_weather_rows_like_cpp(&db.world_db).await {
        Ok(rows) => info!(
            "Loaded {} weather definitions from world.game_weather",
            wow_map::install_global_weather_data_like_cpp(rows.into_iter().map(|r| {
                wow_map::WeatherZoneDataLikeCpp {
                    zone_id: r.zone_id,
                    seasons: r.seasons.map(|(a, b, c)| {
                        wow_map::WeatherSeasonChancesLikeCpp::sanitized_like_cpp(a, b, c)
                    }),
                    script_name: r.script_name,
                }
            }))
        ),
        Err(err) => tracing::warn!("Could not load world.game_weather definitions: {err}"),
    }
    // Wave P2.207 (`TransportMgr::LoadTransportTemplates` + `LoadTransportSpawns`):
    if let (Ok(rows), Ok(taxi_nodes)) = (
        wow_database::world::load_world_motion_transport_rows_like_cpp(&db.world_db).await,
        wow_data::TaxiPathNodeStore::load(d, l),
    ) {
        let mut by_path: std::collections::HashMap<
            u16,
            Vec<wow_entities::TransportPathWaypointLikeCpp>,
        > = std::collections::HashMap::new();
        for n in taxi_nodes.entries() {
            by_path.entry(n.path_id).or_default().push(
                wow_entities::TransportPathWaypointLikeCpp {
                    node_index: n.node_index.max(0) as u16,
                    continent_id: n.continent_id,
                    x: n.loc.x,
                    y: n.loc.y,
                    z: n.loc.z,
                    flags: n.flags,
                    delay_secs: n.delay,
                    arrival_event_id: n.arrival_event_id,
                    departure_event_id: n.departure_event_id,
                },
            );
        }
        let defs = rows.into_iter().filter_map(|r| {
            let template = wow_entities::TransportTemplate::generate_path_like_cpp(
                by_path.get(&r.taxi_path_id)?,
                r.move_speed,
                r.accel_rate,
            )?;
            Some(wow_map::TransportSpawnDefinitionLikeCpp {
                spawn_id: u64::from(r.guid_low),
                entry: r.entry,
                display_id: r.display_id,
                scale: r.scale,
                name: format!("Transport {}", r.entry),
                allow_stopping: r.allow_stopping,
                metadata: wow_entities::TransportMetadataLikeCpp {
                    phase_use_flags: r.phase_use_flags,
                    phase_id: r.phase_id,
                    phase_group_id: r.phase_group_id,
                    gameobject_flags: r.gameobject_flags,
                    faction_template: r.faction_template,
                },
                template,
            })
        });
        info!(
            "Loaded {} continent MotionTransports into global TransportMgr",
            wow_map::install_global_transport_catalog_like_cpp(defs)
        );
    }
    let realm_build = active_realm.build;
    let win64_auth_seed = load_realm_win64_auth_seed_like_cpp(&db.login_db, realm_build).await?;
    info!(
        "Realm {} build {realm_build}, Win64AuthSeed loaded",
        db.realm_id
    );
    let realm_external_address = resolve_realm_endpoint_address_like_cpp(
        "address",
        &active_realm.address,
        &active_realm.name,
        u32::from(db.realm_id),
    )
    .await?;
    let realm_local_address = resolve_realm_endpoint_address_like_cpp(
        "localAddress",
        &active_realm.local_address,
        &active_realm.name,
        u32::from(db.realm_id),
    )
    .await?;
    info!(
        "Realm addresses: external={}, local={}",
        format_ipv4(realm_external_address),
        format_ipv4(realm_local_address),
    );
    Ok(StaticDataWorldLikeCpp {
        quest_store,
        quest_pool_store,
        lfg_dungeon_store_like_cpp,
        spell_world_catalog_persistence,
        spell_area_store,
        spell_script_names_store,
        access_requirement_store,
        disable_mgr,
        mmap_disabled_map_ids,
        loot_stores,
        trainer_data_store,
        battle_pet_selection_store,
        player_xp_table,
        exploration_base_xp_store,
        quest_xp_store,
        quest_money_reward_store,
        quest_v2_store,
        quest_info_store,
        quest_package_item_store,
        spell_x_spell_visual_store,
        quest_faction_reward_store,
        progression_faction_store,
        faction_template_store,
        friendship_rep_reaction_store,
        paragon_reputation_store,
        reputation_reward_rate_store,
        creature_onkill_reputation_store,
        reputation_spillover_template_store,
        active_realm,
        realm_names,
        win64_auth_seed,
        realm_external_address,
        realm_local_address,
    })
}
