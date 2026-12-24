//! World modules.
//!
//! Grouped from the world_* siblings under #695; each module keeps its
//! items and its re-exported names.

pub mod auxiliary_catalog_adapter;
pub mod creature_text_adapter;
pub mod game_weather;
pub mod object_catalog_adapter;
pub mod query_catalog_adapter;
pub mod reference_catalog_adapter;
pub mod smart_script_adapter;
pub mod state_startup_adapter;
pub mod transports;

pub use auxiliary_catalog_adapter::*;
pub use creature_text_adapter::*;
pub use game_weather::*;
pub use object_catalog_adapter::*;
pub use query_catalog_adapter::*;
pub use reference_catalog_adapter::*;
pub use smart_script_adapter::*;
pub use state_startup_adapter::*;
pub use transports::*;

/// #1436: every world catalog adapter decodes the complete live world DB
/// with the C++ getter widths and fails closed on none of its rows.
#[cfg(test)]
pub(crate) mod live_tests {
    use std::sync::Arc;

    use wow_persistence::*;

    use super::*;
    use anyhow::{Context, Result};

    use crate::WorldDatabase;
    use crate::field_like_cpp::NativeFieldLikeCpp;
    use crate::result::collect_rows_like_cpp;

    /// Read-only MariaDB pool for an explicit `#[ignore]` live probe database.
    async fn live_probe_pool_for_env_like_cpp(db_env: &str) -> Result<sqlx::MySqlPool> {
        let user = std::env::var("RUSTYCORE_DB_IT_USER")
            .context("RUSTYCORE_DB_IT_USER is required for the explicit live probe")?;
        let database = std::env::var(db_env)
            .with_context(|| format!("{db_env} is required for the explicit live probe"))?;
        let mut options = sqlx::mysql::MySqlConnectOptions::new()
            .username(&user)
            .password(&std::env::var("RUSTYCORE_DB_IT_PASS").unwrap_or_default())
            .host(&std::env::var("RUSTYCORE_DB_IT_HOST").unwrap_or_else(|_| "127.0.0.1".into()))
            .port(
                std::env::var("RUSTYCORE_DB_IT_PORT")
                    .unwrap_or_else(|_| "3306".into())
                    .parse()?,
            )
            .database(&database);
        if let Ok(socket) = std::env::var("RUSTYCORE_DB_IT_SOCKET") {
            options = options.socket(socket);
        }
        let pool = sqlx::mysql::MySqlPoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options)
            .await?;
        sqlx::query("SET SESSION TRANSACTION READ ONLY")
            .execute(&pool)
            .await?;
        Ok(pool)
    }

    async fn live_world_probe_pool_like_cpp() -> Result<sqlx::MySqlPool> {
        live_probe_pool_for_env_like_cpp("RUSTYCORE_DB_IT_WORLD_DB").await
    }

    /// Run one SELECT on the read-only probe pool and decode its rows.
    pub(crate) async fn live_world_probe_rows_like_cpp(
        sql: &str,
    ) -> Result<Vec<Vec<NativeFieldLikeCpp>>> {
        let pool = live_world_probe_pool_like_cpp().await?;
        let world_db = WorldDatabase::from_pool(pool);
        let rows = collect_rows_like_cpp(world_db.direct_query(sql).await?, "probe", |fields| {
            Ok(fields.to_vec())
        });
        world_db.pool().close().await;
        rows
    }

    fn loaded<T>(name: &str, outcome: WorldObjectRowsLoadOutcomeLikeCpp<T>) -> T {
        match outcome {
            WorldObjectRowsLoadOutcomeLikeCpp::Loaded(rows) => rows,
            WorldObjectRowsLoadOutcomeLikeCpp::Failed { reason } => panic!("{name}: {reason}"),
        }
    }

    fn query_loaded<T>(name: &str, outcome: WorldQueryCatalogLoadOutcomeLikeCpp<T>) -> T {
        match outcome {
            WorldQueryCatalogLoadOutcomeLikeCpp::Loaded(rows) => rows,
            WorldQueryCatalogLoadOutcomeLikeCpp::Failed { reason } => panic!("{name}: {reason}"),
        }
    }

    /// Every adapter query ran on the single `READ ONLY` probe connection.
    async fn assert_read_only_session(world_db: &WorldDatabase) {
        let rows = collect_rows_like_cpp(
            world_db
                .direct_query("SELECT @@session.tx_read_only")
                .await
                .unwrap(),
            "session",
            |fields| Ok(fields.to_vec()),
        )
        .unwrap();
        assert!(
            matches!(
                rows[0][0],
                NativeFieldLikeCpp::Int64(1)
                    | NativeFieldLikeCpp::Int32(1)
                    | NativeFieldLikeCpp::Int8(1)
            ),
            "{rows:?}"
        );
    }

    /// #1436: the spawn movement projection keeps TINYINT/INT UNSIGNED
    /// columns (C++ two-column COALESCE), so overrides reach spawns.
    #[tokio::test]
    #[ignore = "read-only MariaDB probe; set RUSTYCORE_DB_IT_USER, RUSTYCORE_DB_IT_WORLD_DB and optional HOST/PORT/PASS/SOCKET"]
    async fn live_creature_spawn_movement_columns_stay_unsigned_like_cpp() {
        let sql = format!(
            "{} WHERE ctm.CreatureId IS NOT NULL ORDER BY creature.guid LIMIT 500",
            <crate::WorldStatements as crate::statements::StatementDef>::sql(
                crate::WorldStatements::SEL_CREATURE_SPAWNS
            )
        );
        let rows = live_world_probe_rows_like_cpp(&sql).await.unwrap();
        assert!(!rows.is_empty());
        for row in &rows {
            for cell in &row[28..=33] {
                assert!(
                    matches!(
                        cell,
                        NativeFieldLikeCpp::UInt8(_) | NativeFieldLikeCpp::Null
                    ),
                    "{cell:?}"
                );
            }
            assert!(
                matches!(
                    row[34],
                    NativeFieldLikeCpp::UInt32(_) | NativeFieldLikeCpp::Null
                ),
                "{:?}",
                row[34]
            );
        }
        assert!(
            rows.iter()
                .any(|row| row[30] != NativeFieldLikeCpp::UInt8(0))
        );
    }

    #[tokio::test]
    #[ignore = "read-only MariaDB probe; set RUSTYCORE_DB_IT_USER, RUSTYCORE_DB_IT_WORLD_DB and optional HOST/PORT/PASS/SOCKET"]
    async fn live_world_catalog_adapters_decode_every_row_like_cpp() {
        let pool = live_world_probe_pool_like_cpp().await.unwrap();
        let world_db = Arc::new(WorldDatabase::from_pool(pool));
        assert_read_only_session(&world_db).await;

        let query = MariaDbWorldQueryCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        let creatures = query_loaded(
            "creature query catalog",
            query.load_creature_query_catalog_like_cpp().await,
        );
        assert!(creatures.templates.iter().any(|row| row.creature_type != 0));
        assert!(
            creatures
                .templates
                .iter()
                .any(|row| row.classification != 0)
        );
        assert!(
            creatures
                .templates
                .iter()
                .any(|row| row.kill_credits[0] != 0)
        );
        assert!(creatures.templates.iter().any(|row| row.movement_id != 0));
        query_loaded(
            "gameobject query catalog",
            query.load_gameobject_query_catalog_like_cpp().await,
        );
        query_loaded(
            "page text catalog",
            query.load_page_text_catalog_like_cpp().await,
        );

        let object = MariaDbWorldObjectCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        loaded(
            "classifications",
            object.load_creature_classification_rows_like_cpp().await,
        );
        let templates = loaded(
            "creature templates",
            object.load_creature_template_rows_like_cpp().await,
        );
        assert!(
            templates
                .templates
                .iter()
                .any(|row| row.flight_movement_type != 0)
        );
        assert!(templates.templates.iter().any(|row| !row.swim_allowed));
        assert!(templates.templates.iter().any(|row| row.damage_school != 0));
        assert!(templates.templates.iter().any(|row| row.family != 0));
        loaded(
            "sparring",
            object.load_creature_sparring_rows_like_cpp().await,
        );
        let gameobjects = loaded(
            "gameobject templates",
            object.load_gameobject_template_rows_like_cpp().await,
        );
        assert!(
            gameobjects
                .templates
                .iter()
                .any(|row| row.data[1] == u32::MAX)
        );
        loaded(
            "gameobject overrides",
            object.load_gameobject_override_rows_like_cpp().await,
        );
        loaded(
            "difficulty",
            object.load_creature_difficulty_rows_like_cpp().await,
        );
        loaded(
            "base stats",
            object.load_creature_base_stats_rows_like_cpp().await,
        );
        loaded("mounts", object.load_creature_mount_rows_like_cpp().await);
        loaded(
            "model info",
            object.load_creature_model_info_rows_like_cpp().await,
        );
        let addons = loaded(
            "creature addons",
            object.load_creature_addon_rows_like_cpp().await,
        );
        assert!(
            addons
                .template_addons
                .iter()
                .any(|row| row.ai_anim_kit != 0)
        );
        loaded(
            "equipment",
            object.load_creature_equipment_rows_like_cpp().await,
        );

        let auxiliary =
            MariaDbWorldAuxiliaryCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        let failures = [(
            "access_requirement",
            auxiliary.load_access_requirement_rows_like_cpp().await,
        )]
        .into_iter()
        .filter_map(|(name, outcome)| match outcome {
            WorldAuxiliaryRowsLoadOutcomeLikeCpp::Loaded(_) => None,
            WorldAuxiliaryRowsLoadOutcomeLikeCpp::Failed { reason } => {
                Some(format!("{name}: {reason}"))
            }
        })
        .chain(match auxiliary.load_trinity_string_rows_like_cpp().await {
            WorldAuxiliaryRowsLoadOutcomeLikeCpp::Loaded(_) => None,
            WorldAuxiliaryRowsLoadOutcomeLikeCpp::Failed { reason } => {
                Some(format!("trinity_string: {reason}"))
            }
        })
        .collect::<Vec<_>>();
        assert!(failures.is_empty(), "{failures:?}");
        assert_read_only_session(&world_db).await;
    }

    /// #1472: every world, hotfix, character, and login adapter migrated off
    /// `try_read().unwrap_or()` decodes real MariaDB rows fail-closed.
    #[tokio::test]
    #[ignore = "read-only MariaDB probe; set RUSTYCORE_DB_IT_USER, RUSTYCORE_DB_IT_WORLD_DB and optional HOTFIX/CHAR/AUTH/HOST/PORT/PASS/SOCKET"]
    async fn live_migrated_1472_adapters_decode_every_row_like_cpp() {
        use crate::catalogs::{
            MariaDbCanonicalSpawnCatalogPersistenceAdapterLikeCpp,
            MariaDbConditionDisableCatalogPersistenceAdapterLikeCpp,
            MariaDbGossipCatalogPersistenceAdapterLikeCpp,
            MariaDbLootTemplateCatalogPersistenceAdapterLikeCpp,
            MariaDbVendorCatalogPersistenceAdapterLikeCpp,
            MariaDbVisibilitySpawnCatalogPersistenceAdapterLikeCpp,
        };
        use crate::player::MariaDbPlayerLifecycleAdapterLikeCpp;
        use crate::quest::MariaDbQuestCatalogPersistenceAdapterLikeCpp;
        use crate::spell::{
            MariaDbSpellAcquisitionStartupPersistenceAdapterLikeCpp,
            MariaDbSpellWorldCatalogPersistenceAdapterLikeCpp,
        };
        use crate::{CharacterDatabase, HotfixDatabase, LoginDatabase};

        let world_db = Arc::new(WorldDatabase::from_pool(
            live_world_probe_pool_like_cpp().await.unwrap(),
        ));
        assert_read_only_session(&world_db).await;

        // 1. Auxiliary catalog (graveyard, scene_template, spawn_group_template).
        let aux = MariaDbWorldAuxiliaryCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        for (name, ok) in [
            (
                "graveyard_zone",
                matches!(
                    aux.load_graveyard_zone_rows_like_cpp().await,
                    WorldAuxiliaryRowsLoadOutcomeLikeCpp::Loaded(_)
                ),
            ),
            (
                "scene_template",
                matches!(
                    aux.load_scene_template_rows_like_cpp().await,
                    WorldAuxiliaryRowsLoadOutcomeLikeCpp::Loaded(_)
                ),
            ),
            (
                "spawn_group_template",
                matches!(
                    aux.load_spawn_group_template_rows_like_cpp().await,
                    WorldAuxiliaryRowsLoadOutcomeLikeCpp::Loaded(_)
                ),
            ),
        ] {
            assert!(ok, "{name} failed to decode");
        }

        // 2. Conditions & disables.
        let cond =
            MariaDbConditionDisableCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        match cond.load_condition_rows_like_cpp().await {
            ConditionDisableRowsLoadOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
            ConditionDisableRowsLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("conditions: {reason}")
            }
        }
        match cond.load_disable_rows_like_cpp().await {
            ConditionDisableRowsLoadOutcomeLikeCpp::Loaded(_) => {}
            ConditionDisableRowsLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("disables: {reason}")
            }
        }

        // 3. Gossip startup tables.
        let gossip = MariaDbGossipCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        match gossip.load_menu_rows_like_cpp().await {
            GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
            GossipStartupCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("gossip_menu: {reason}")
            }
        }
        match gossip.load_menu_option_rows_like_cpp().await {
            GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
            GossipStartupCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("gossip_menu_option: {reason}")
            }
        }
        match gossip.load_menu_option_locale_rows_like_cpp().await {
            GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            GossipStartupCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("gossip_menu_option_locale: {reason}")
            }
        }
        match gossip.load_menu_addon_rows_like_cpp().await {
            GossipStartupCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            GossipStartupCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("gossip_menu_addon: {reason}")
            }
        }

        // 4. Spell world catalog (all 10 tables).
        let spell_world =
            MariaDbSpellWorldCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        assert!(matches!(
            spell_world.load_spell_area_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world.load_spell_target_position_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world.load_spell_proc_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world.load_spell_required_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world.load_spell_group_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world
                .load_spell_group_stack_rule_rows_like_cpp()
                .await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world.load_spell_threat_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world.load_spell_linked_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world.load_spell_totem_model_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));
        assert!(matches!(
            spell_world.load_spell_pet_aura_rows_like_cpp().await,
            SpellWorldCatalogLoadOutcomeLikeCpp::Loaded(_)
        ));

        // 5. Quest catalog (all 8 tables including 116-column quest_template).
        let quest = MariaDbQuestCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        match quest.load_quest_template_rows_like_cpp().await {
            QuestCatalogLoadOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
            QuestCatalogLoadOutcomeLikeCpp::Failed { reason } => panic!("quest_template: {reason}"),
        }
        fn assert_quest_loaded<T>(name: &str, outcome: QuestCatalogLoadOutcomeLikeCpp<T>) {
            match outcome {
                QuestCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
                QuestCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                    panic!("{name}: {reason}");
                }
            }
        }
        assert_quest_loaded(
            "quest_special_flags",
            quest.load_quest_special_flag_rows_like_cpp().await,
        );
        assert_quest_loaded(
            "seasonal_quest",
            quest.load_seasonal_quest_relation_rows_like_cpp().await,
        );
        assert_quest_loaded(
            "quest_objectives",
            quest.load_quest_objective_rows_like_cpp().await,
        );
        assert_quest_loaded(
            "creature_queststarter",
            quest.load_creature_quest_starter_rows_like_cpp().await,
        );
        assert_quest_loaded(
            "creature_questender",
            quest.load_creature_quest_ender_rows_like_cpp().await,
        );
        assert_quest_loaded(
            "gameobject_queststarter",
            quest.load_gameobject_quest_starter_rows_like_cpp().await,
        );
        assert_quest_loaded(
            "gameobject_questender",
            quest.load_gameobject_quest_ender_rows_like_cpp().await,
        );

        // 6. Canonical spawn catalog (all 10 loaders).
        let spawns =
            MariaDbCanonicalSpawnCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        match spawns.load_creature_spawns_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("creature spawns: {reason}")
            }
        }
        match spawns.load_waypoint_paths_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("waypoints: {reason}")
            }
        }
        match spawns.load_creature_formations_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("formations: {reason}")
            }
        }
        match spawns.load_gameobject_spawns_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("gameobjects: {reason}")
            }
        }
        match spawns.load_area_trigger_spawns_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("areatriggers: {reason}")
            }
        }
        match spawns.load_linked_respawns_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("linked_respawns: {reason}")
            }
        }
        match spawns.load_pool_templates_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("pool_templates: {reason}")
            }
        }
        for kind in [
            PoolMemberKindPersistenceLikeCpp::Creature,
            PoolMemberKindPersistenceLikeCpp::GameObject,
            PoolMemberKindPersistenceLikeCpp::Pool,
        ] {
            match spawns.load_pool_members_like_cpp(kind).await {
                CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
                CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                    panic!("pool_members({kind:?}): {reason}")
                }
            }
        }
        match spawns.load_pool_autospawn_candidates_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("pool_autospawn: {reason}")
            }
        }
        match spawns.load_spawn_group_members_like_cpp().await {
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Loaded(_) => {}
            CanonicalSpawnCatalogLoadOutcomeLikeCpp::Failed { reason } => {
                panic!("spawn_group_members: {reason}")
            }
        }

        // 7. Visibility spawns around Stormwind/Elwynn (map 0) — checks MinLevel, DisplayScale, GO COALESCE.
        let visibility =
            MariaDbVisibilitySpawnCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        let bounds = VisibilitySpawnCatalogRequestLikeCpp {
            map_id: 0,
            x_min: -9500.0,
            x_max: -8200.0,
            y_min: -500.0,
            y_max: 1200.0,
        };
        match visibility.load_creatures_in_bounds_like_cpp(bounds).await {
            VisibilitySpawnCatalogOutcomeLikeCpp::Loaded(rows) => {
                assert!(!rows.is_empty());
                assert!(rows.iter().any(|r| r.min_level > 1));
            }
            VisibilitySpawnCatalogOutcomeLikeCpp::Failed { reason } => {
                panic!("visibility creatures: {reason}")
            }
        }
        match visibility.load_gameobjects_in_bounds_like_cpp(bounds).await {
            VisibilitySpawnCatalogOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
            VisibilitySpawnCatalogOutcomeLikeCpp::Failed { reason } => {
                panic!("visibility gameobjects: {reason}")
            }
        }

        // 8. Vendor catalog (including a vendor with negative reference entry) + loot template.
        let vendor = MariaDbVendorCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        let vendor_entry_rows = collect_rows_like_cpp(
            world_db
                .direct_query("SELECT entry FROM npc_vendor WHERE item < 0 LIMIT 1")
                .await
                .unwrap(),
            "npc_vendor_probe",
            |fields| Ok(fields.to_vec()),
        )
        .unwrap();
        if let Some(row) = vendor_entry_rows.first() {
            let entry: u32 = crate::field_like_cpp::FieldRowLikeCpp::get_like_cpp(
                row.as_slice(),
                0,
                "npc_vendor.entry",
            )
            .unwrap();
            match vendor.load_vendor_rows_like_cpp(entry, entry).await {
                VendorCatalogOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
                VendorCatalogOutcomeLikeCpp::Missing => {
                    panic!("vendor {entry}: unexpected missing")
                }
                VendorCatalogOutcomeLikeCpp::Failed { reason } => {
                    panic!("vendor {entry}: {reason}")
                }
            }
        }
        match vendor.load_item_sell_price_like_cpp(6948).await {
            VendorCatalogOutcomeLikeCpp::Loaded(_) | VendorCatalogOutcomeLikeCpp::Missing => {}
            VendorCatalogOutcomeLikeCpp::Failed { reason } => {
                panic!("item sell price: {reason}")
            }
        }
        let loot = MariaDbLootTemplateCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
        for (table, sql) in [
            (
                LootTemplateTablePersistenceLikeCpp::Item,
                "SELECT Entry FROM item_loot_template LIMIT 1",
            ),
            (
                LootTemplateTablePersistenceLikeCpp::Disenchant,
                "SELECT Entry FROM disenchant_loot_template LIMIT 1",
            ),
            (
                LootTemplateTablePersistenceLikeCpp::Reference,
                "SELECT Entry FROM reference_loot_template LIMIT 1",
            ),
        ] {
            let entry_rows = collect_rows_like_cpp(
                world_db.direct_query(sql).await.unwrap(),
                "loot_probe",
                |fields| Ok(fields.to_vec()),
            )
            .unwrap();
            if let Some(row) = entry_rows.first() {
                let entry: u32 = crate::field_like_cpp::FieldRowLikeCpp::get_like_cpp(
                    row.as_slice(),
                    0,
                    "loot.Entry",
                )
                .unwrap();
                match loot.load_loot_template_rows_like_cpp(table, entry).await {
                    LootTemplateCatalogOutcomeLikeCpp::Loaded(rows) => assert!(!rows.is_empty()),
                    LootTemplateCatalogOutcomeLikeCpp::Failed { reason } => {
                        panic!("loot({table:?}, {entry}): {reason}")
                    }
                }
            }
        }

        // 9. Spell acquisition startup (world + optional hotfixes).
        if let Ok(hotfix_pool) = live_probe_pool_for_env_like_cpp("RUSTYCORE_DB_IT_HOTFIX_DB").await
        {
            let hotfix_db = Arc::new(HotfixDatabase::from_pool(hotfix_pool));
            let spell_acq = MariaDbSpellAcquisitionStartupPersistenceAdapterLikeCpp::new(
                Arc::clone(&hotfix_db),
                Arc::clone(&world_db),
            );
            for table in [
                SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellEffect,
                SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLearnSpell,
                SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellMisc,
                SpellAcquisitionHotfixTablePersistenceLikeCpp::SpellLevels,
                SpellAcquisitionHotfixTablePersistenceLikeCpp::Talent,
                SpellAcquisitionHotfixTablePersistenceLikeCpp::SummonProperties,
                SpellAcquisitionHotfixTablePersistenceLikeCpp::BattlePetSpecies,
            ] {
                for official in [true, false] {
                    match spell_acq
                        .load_hotfix_overlay_like_cpp(table, official)
                        .await
                    {
                        SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(_) => {}
                        SpellAcquisitionStartupLoadOutcomeLikeCpp::Failed { reason } => {
                            panic!("spell_acq hotfix({table:?}, {official}): {reason}")
                        }
                    }
                }
            }
            for (name, res) in [
                (
                    "spell_custom_attr",
                    matches!(
                        spell_acq.load_spell_custom_attributes_like_cpp().await,
                        SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(_)
                    ),
                ),
                (
                    "spell_learn_spell",
                    matches!(
                        spell_acq.load_spell_learn_spells_like_cpp().await,
                        SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(_)
                    ),
                ),
                (
                    "trainer_spell_audit",
                    matches!(
                        spell_acq.load_trainer_spell_audit_like_cpp().await,
                        SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(_)
                    ),
                ),
                (
                    "spell_reagents_official",
                    matches!(
                        spell_acq.load_spell_reagents_overlay_like_cpp(true).await,
                        SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(_)
                    ),
                ),
                (
                    "spell_reagents_currency_official",
                    matches!(
                        spell_acq
                            .load_spell_reagents_currency_overlay_like_cpp(true)
                            .await,
                        SpellAcquisitionStartupLoadOutcomeLikeCpp::Loaded(_)
                    ),
                ),
            ] {
                assert!(res, "spell_acq {name} failed");
            }
        }

        // 10. World state startup + player lifecycle transports & initial world states (optional char/auth DB).
        if let (Ok(char_pool), Ok(auth_pool)) = (
            live_probe_pool_for_env_like_cpp("RUSTYCORE_DB_IT_CHAR_DB").await,
            live_probe_pool_for_env_like_cpp("RUSTYCORE_DB_IT_AUTH_DB").await,
        ) {
            let char_db = Arc::new(CharacterDatabase::from_pool(char_pool));
            let auth_db = Arc::new(LoginDatabase::from_pool(auth_pool));

            let ws = MariaDbWorldStateStartupPersistenceAdapterLikeCpp::new(
                Arc::clone(&world_db),
                Arc::clone(&char_db),
            );
            match ws.load_world_then_character_like_cpp().await {
                WorldStateStartupLoadOutcomeLikeCpp::Loaded(_) => {}
                WorldStateStartupLoadOutcomeLikeCpp::Failed { reason } => {
                    panic!("world_state_startup: {reason}")
                }
            }

            let player = MariaDbPlayerLifecycleAdapterLikeCpp::new(
                Arc::clone(&char_db),
                Arc::clone(&auth_db),
                Arc::clone(&world_db),
            );
            let initial_ws = player.load_initial_world_states_like_cpp().await;
            assert!(
                matches!(
                    initial_ws.templates,
                    PlayerInitialWorldStateRowsLikeCpp::Loaded(_)
                ),
                "initial_ws.templates: {:?}",
                initial_ws.templates
            );
            assert!(
                matches!(
                    initial_ws.saved_values,
                    PlayerInitialWorldStateRowsLikeCpp::Loaded(_)
                ),
                "initial_ws.saved_values: {:?}",
                initial_ws.saved_values
            );
            match player
                .load_login_transports_like_cpp(PlayerLoginTransportLoadRequestLikeCpp::All)
                .await
            {
                PlayerLoginTransportLoadOutcomeLikeCpp::Loaded(_) => {}
                PlayerLoginTransportLoadOutcomeLikeCpp::Failed { reason } => {
                    panic!("login_transports: {reason}")
                }
            }
        }

        assert_read_only_session(&world_db).await;
    }
}
