use super::super::*;

pub(super) struct DatabaseBootstrapLikeCpp {
    pub login_db: LoginDatabase,
    pub world_db: Arc<WorldDatabase>,
    pub world_reference_catalog_persistence:
        wow_database::MariaDbWorldReferenceCatalogPersistenceAdapterLikeCpp,
    pub world_auxiliary_catalog_persistence:
        wow_database::MariaDbWorldAuxiliaryCatalogPersistenceAdapterLikeCpp,
    pub world_object_catalog_persistence:
        wow_database::MariaDbWorldObjectCatalogPersistenceAdapterLikeCpp,
    pub quest_catalog_persistence: wow_database::MariaDbQuestCatalogPersistenceAdapterLikeCpp,
    pub gameplay_rule_catalog_persistence:
        wow_database::MariaDbGameplayRuleCatalogPersistenceAdapterLikeCpp,
    pub condition_disable_catalog_persistence:
        wow_database::MariaDbConditionDisableCatalogPersistenceAdapterLikeCpp,
    pub player_base_stats_persistence:
        wow_database::MariaDbPlayerBaseStatsPersistenceAdapterLikeCpp,
    pub player_creation_catalog_persistence:
        wow_database::MariaDbPlayerCreationCatalogPersistenceAdapterLikeCpp,
    pub skill_world_rules_persistence:
        wow_database::MariaDbSkillWorldRulesPersistenceAdapterLikeCpp,
    pub hotfix_db: Arc<HotfixDatabase>,
    pub static_data_overlay_persistence:
        wow_database::MariaDbStaticDataOverlayPersistenceAdapterLikeCpp,
    pub realm_id: u16,
    pub world_module_hooks: module_hooks::WorldModuleHooksLikeCpp,
    pub realm_list: SharedRealmListLikeCpp,
    pub realm_list_update_handle: Option<tokio::task::JoinHandle<()>>,
}

pub(super) async fn open_databases_and_realm_list_like_cpp(
    world_configs: &wow_config::WorldConfigSet,
    modules: Arc<wow_module_api::ModuleRegistry>,
    module_lock: &'static str,
) -> Result<(DatabaseBootstrapLikeCpp, CharacterDatabase)> {
    // Connect to login database (needed for session key validation)
    let login_info = wow_config::get_database_info_default(
        "Login",
        DatabaseInfo::new("127.0.0.1", 3306, "trinity", "trinity", "auth"),
    );
    log_database_target_like_cpp("login", &login_info);

    let login_connection = wow_database::build_connection_string_with_ssl_like_cpp(
        &login_info.host,
        &login_info.port_or_socket,
        &login_info.username,
        &login_info.password,
        &login_info.database,
        login_info.ssl,
    );
    let login_db =
        LoginDatabase::open_with_pool_size(&login_connection, database_pool_size_like_cpp("Login"))
            .await
            .context("Failed to connect to login database")?;

    info!("Connected to login database");

    // Connect to character database
    let char_info = wow_config::get_database_info_default(
        "Character",
        DatabaseInfo::new("127.0.0.1", 3306, "trinity", "trinity", "characters"),
    );
    log_database_target_like_cpp("character", &char_info);

    let character_connection = wow_database::build_connection_string_with_ssl_like_cpp(
        &char_info.host,
        &char_info.port_or_socket,
        &char_info.username,
        &char_info.password,
        &char_info.database,
        char_info.ssl,
    );
    let char_db = CharacterDatabase::open_with_pool_size(
        &character_connection,
        database_pool_size_like_cpp("Character"),
    )
    .await
    .context("Failed to connect to character database")?;

    info!("Connected to character database");

    // Connect to world database
    let world_info = wow_config::get_database_info_default(
        "World",
        DatabaseInfo::new("127.0.0.1", 3306, "trinity", "trinity", "world"),
    );
    log_database_target_like_cpp("world", &world_info);

    let world_connection = wow_database::build_connection_string_with_ssl_like_cpp(
        &world_info.host,
        &world_info.port_or_socket,
        &world_info.username,
        &world_info.password,
        &world_info.database,
        world_info.ssl,
    );
    let world_db =
        WorldDatabase::open_with_pool_size(&world_connection, database_pool_size_like_cpp("World"))
            .await
            .context("Failed to connect to world database")?;

    info!("Connected to world database");
    let world_db = Arc::new(world_db);
    let world_reference_catalog_persistence =
        wow_database::MariaDbWorldReferenceCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        ));
    let world_auxiliary_catalog_persistence =
        wow_database::MariaDbWorldAuxiliaryCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        ));
    let world_object_catalog_persistence =
        wow_database::MariaDbWorldObjectCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        ));
    let quest_catalog_persistence =
        wow_database::MariaDbQuestCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
    let gameplay_rule_catalog_persistence =
        wow_database::MariaDbGameplayRuleCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        ));
    let condition_disable_catalog_persistence =
        wow_database::MariaDbConditionDisableCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        ));
    let player_base_stats_persistence =
        wow_database::MariaDbPlayerBaseStatsPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
    let player_creation_catalog_persistence =
        wow_database::MariaDbPlayerCreationCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        ));
    let skill_world_rules_persistence =
        wow_database::MariaDbSkillWorldRulesPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));

    // Connect to hotfix database
    let hotfix_info = wow_config::get_database_info_default(
        "Hotfix",
        DatabaseInfo::new("127.0.0.1", 3306, "trinity", "trinity", "hotfixes"),
    );
    log_database_target_like_cpp("hotfix", &hotfix_info);

    let hotfix_connection = wow_database::build_connection_string_with_ssl_like_cpp(
        &hotfix_info.host,
        &hotfix_info.port_or_socket,
        &hotfix_info.username,
        &hotfix_info.password,
        &hotfix_info.database,
        hotfix_info.ssl,
    );
    let hotfix_db = HotfixDatabase::open_with_pool_size(
        &hotfix_connection,
        database_pool_size_like_cpp("Hotfix"),
    )
    .await
    .context("Failed to connect to hotfix database")?;

    info!("Connected to hotfix database");

    let module_schema = wow_database::migration::ModuleSchema::from_lock(module_lock)
        .context("the composed modules.lock.toml is invalid")?;
    let migration_manifest =
        wow_database::migration::bundled_manifest()?.with_module_schema(&module_schema)?;
    for (database, pool) in [
        (wow_database::migration::DatabaseKind::Auth, login_db.pool()),
        (
            wow_database::migration::DatabaseKind::Characters,
            char_db.pool(),
        ),
        (
            wow_database::migration::DatabaseKind::World,
            world_db.pool(),
        ),
        (
            wow_database::migration::DatabaseKind::Hotfixes,
            hotfix_db.pool(),
        ),
    ] {
        wow_database::migration::validate_runtime_schema(pool, &migration_manifest, database)
            .await?;
    }

    let hotfix_db = Arc::new(hotfix_db);
    let static_data_overlay_persistence =
        wow_database::MariaDbStaticDataOverlayPersistenceAdapterLikeCpp::new(
            Arc::clone(&hotfix_db),
            Arc::clone(&world_db),
        );
    let realm_id = realm_id_like_cpp()?;
    clear_online_accounts_like_cpp(&login_db, &char_db, realm_id).await?;
    verify_world_db_version_like_cpp(world_db.as_ref()).await?;
    set_realm_offline(&login_db, realm_id).await?;
    let world_module_hooks = module_hooks::WorldModuleHooksLikeCpp::after_config_load_like_cpp(
        Arc::clone(&modules),
        &world_configs,
        realm_id,
    );
    let realm_list = Arc::new(Mutex::new(RealmListSnapshotLikeCpp::default()));
    let realm_list_summary = update_realm_list_once_like_cpp(&login_db, &realm_list)
        .await
        .context("Failed to initialize RealmList from realmlist")?;
    info!(
        realms = realm_list_summary.realms,
        sub_regions = realm_list_summary.sub_regions,
        added = realm_list_summary.added,
        updated = realm_list_summary.updated,
        removed = realm_list_summary.removed,
        "Initialized RealmList from realmlist like C++"
    );
    let realm_list_update_handle = spawn_realm_list_update_loop_like_cpp(
        LoginDatabase::from_pool(login_db.pool().clone()),
        Arc::clone(&realm_list),
        realms_state_update_delay_secs_like_cpp(),
    );

    Ok((
        DatabaseBootstrapLikeCpp {
            login_db,
            world_db,
            world_reference_catalog_persistence,
            world_auxiliary_catalog_persistence,
            world_object_catalog_persistence,
            quest_catalog_persistence,
            gameplay_rule_catalog_persistence,
            condition_disable_catalog_persistence,
            player_base_stats_persistence,
            player_creation_catalog_persistence,
            skill_world_rules_persistence,
            hotfix_db,
            static_data_overlay_persistence,
            realm_id,
            world_module_hooks,
            realm_list,
            realm_list_update_handle,
        },
        char_db,
    ))
}
