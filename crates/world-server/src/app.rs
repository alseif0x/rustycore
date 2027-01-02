//! Ordered world-server startup and shutdown composition.
//!
//! The body retains linear C++ `Main.cpp` order and owns no gameplay algorithms.
//! Further splits require typed staged results so resource identity, failure
//! drops, task joins and shutdown order remain explicit.

use super::*;
use wow_database::player::spell_acquisition_adapter::spell_acquisition_port;

#[path = "entry.rs"]
mod entry;
pub use entry::{
    run, run_with_composition, run_with_modules, run_with_shared_composition,
    run_with_shared_modules,
};
macro_rules! load_db2_arc_like_cpp {
    ($ty:path, $dir:expr, $loc:expr, $ctx:literal, $fmt:literal, $len:ident) => {{
        let store = Arc::new(<$ty>::load($dir, $loc).context($ctx)?);
        info!($fmt, store.$len());
        store
    }};
}

macro_rules! load_db2_arc {
    ($ty:path, $d:expr, $l:expr, $file:literal, $label:literal) => {{
        let s = Arc::new(<$ty>::load($d, $l).context(concat!(
            "Failed to load ",
            $file,
            " — check DataDir and DBC.Locale config"
        ))?);
        info!(concat!("Loaded {} ", $label, " from ", $file), s.len());
        s
    }};
}
macro_rules! load_db2_id {
    ($d:expr, $l:expr, $file:literal) => {
        Arc::new(wow_data::Db2IdStore::load($d, $l, $file).context(concat!(
            "Failed to load ",
            $file,
            " — check DataDir and DBC.Locale config"
        ))?)
    };
}
macro_rules! load_db2_plain {
    ($ty:path, $d:expr, $l:expr, $file:literal) => {
        Arc::new(<$ty>::load($d, $l).context(concat!(
            "Failed to load ",
            $file,
            " — check DataDir and DBC.Locale config"
        ))?)
    };
}
macro_rules! load_db2_ctx {
    ($ty:path, $d:expr, $l:expr, $ctx:literal) => {
        Arc::new(<$ty>::load($d, $l).context($ctx)?)
    };
    ($ty:path, $d:expr, $ctx:literal) => {
        Arc::new(<$ty>::load($d).context($ctx)?)
    };
}
macro_rules! wc_bool {
    ($c:expr, $k:literal, $d:expr) => {
        world_config_bool(&$c, $k, $d)
    };
}
macro_rules! wc_u8 {
    ($c:expr, $k:literal, $d:expr) => {
        world_config_u8(&$c, $k, $d)
    };
}
macro_rules! wc_u32 {
    ($c:expr, $k:literal, $d:expr) => {
        world_config_u32(&$c, $k, $d)
    };
}
macro_rules! wc_f32 {
    ($c:expr, $k:literal, $d:expr) => {
        world_config_f32(&$c, $k, $d)
    };
}

async fn load_async_arc<T, E>(
    fut: impl std::future::Future<Output = std::result::Result<T, E>>,
    ctx: &'static str,
) -> anyhow::Result<Arc<T>>
where
    std::result::Result<T, E>: anyhow::Context<T, E>,
{
    Ok(Arc::new(fut.await.context(ctx)?))
}

async fn load_async_arc_logged<T, E>(
    fut: impl std::future::Future<Output = std::result::Result<T, E>>,
    ctx: &'static str,
    log: impl FnOnce(&T),
) -> anyhow::Result<Arc<T>>
where
    std::result::Result<T, E>: anyhow::Context<T, E>,
{
    let store = Arc::new(fut.await.context(ctx)?);
    log(&store);
    Ok(store)
}

macro_rules! log_err_each {
    ($iter:expr, $pat:pat => $($arg:tt)+) => { for $pat in $iter { tracing::error!($($arg)+); } };
}
macro_rules! log_sql_err {
    ($iter:expr, $pat:pat => $($arg:tt)+) => {
        for $pat in $iter { tracing::error!(target: "sql.sql", $($arg)+); }
    };
}

mod catalog_validation;
mod databases;
mod guid_allocators;
mod shutdown;
mod spawn_and_events;
mod startup_runtime_helpers;
mod static_data_core;
mod static_data_items;
mod static_data_skills_spells;
#[cfg(test)]
mod static_data_wiring_tests;
mod static_data_world;

async fn run_inner(
    args: Vec<String>,
    modules: Arc<wow_module_api::ModuleRegistry>,
    module_lock: &'static str,
) -> Result<ExitCode> {
    // Initialize logging
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    wow_logging::install_panic_hook_like_cpp();
    // A panic inside a linked-module callback is caught at the module boundary
    // and only disables that module (#1445): log it as contained, not fatal.
    wow_logging::set_contained_panic_probe_like_cpp(wow_module_api::module_callback_in_progress);
    let cli = WorldServerCliLikeCpp::parse_from(args);
    if cli.show_help {
        print!("{}", worldserver_cli_help_like_cpp());
        return Ok(ExitCode::SUCCESS);
    }
    if cli.show_version {
        println!("{}", worldserver_full_version_like_cpp());
        return Ok(ExitCode::SUCCESS);
    }
    let world_runtime_state = Arc::new(WorldRuntimeStateLikeCpp::new());
    info!("RustyCore World Server starting...");
    let config_report = load_world_config(&cli)?;
    log_startup_banner_like_cpp(&config_report);
    let world_configs = wow_config::load_world_config_values();
    create_pid_file_from_config_like_cpp()?;
    let ip_location_store = Arc::new(load_ip_location_from_config_like_cpp());
    let (db, raw_char_db) = databases::open_databases_and_realm_list_like_cpp(
        &world_configs,
        Arc::clone(&modules),
        module_lock,
    )
    .await?;
    let guid_allocators::GuidAllocatorsBootstrapLikeCpp {
        char_db,
        guid_generator,
        item_guid_allocator_advisory_lock,
        item_guid_generator,
        equipment_set_guid_generator,
        void_storage_item_id_generator,
    } = guid_allocators::initialize_guid_allocators_like_cpp(raw_char_db).await?;
    let mut core = static_data_core::load_like_cpp(&world_configs, &db).await?;
    let mut skills = static_data_skills_spells::load_like_cpp(&db, &mut core).await?;
    let items =
        static_data_items::load_like_cpp(&world_configs, &db, &char_db, &mut core, &mut skills)
            .await?;
    let world = static_data_world::load_like_cpp(&db, &char_db, &core, &skills, &items).await?;
    let databases::DatabaseBootstrapLikeCpp {
        login_db,
        world_db,
        hotfix_db,
        gameplay_rule_catalog_persistence,
        condition_disable_catalog_persistence,
        realm_id,
        world_module_hooks,
        realm_list_update_handle,
        ..
    } = db;
    // Share the Login DB only with account-owned composition adapters.
    let login_db = Arc::new(login_db);
    let battle_pet_account_registry = Arc::new(BattlePetAccountRegistryLikeCpp::new(
        Arc::new(LoginBattlePetPersistenceLikeCpp::new(Arc::clone(&login_db))),
        Arc::clone(&items.battle_pet_species_entry_store),
        Arc::clone(&items.battle_pet_breed_quality_store),
        Arc::clone(&items.battle_pet_breed_state_store),
        Arc::clone(&items.battle_pet_species_state_store),
        Arc::clone(&items.battle_pet_xp_game_table),
        realm_id,
        world.active_realm.id.address_like_cpp(),
    ));
    // Build the process-wide packet-handler registry before admitting sessions.
    let packet_handler_registry = crate::compose_packet_handlers_like_cpp()?;
    info!("Loaded {} packet handlers", packet_handler_registry.len());
    // Build account lookup
    let account_lookup: Arc<dyn AccountLookup> = Arc::new(DbAccountLookup {
        login_db: Arc::clone(&login_db),
        realm_id,
        win64_auth_seed: world.win64_auth_seed,
    });
    let player_registry = Arc::new(PlayerRegistry::new());
    let active_session_registry = Arc::new(ActiveWorldSessionRegistryLikeCpp::new());
    let mut condition_load_report = catalogs::condition_disable::load_conditions_like_cpp(
        &condition_disable_catalog_persistence,
        |_| 0,
    )
    .await
    .context("Failed to load C++ conditions table")?;
    let loot_template_exists = |source_type: wow_constants::ConditionSourceType,
                                source_group: u32| {
        loot_store_kind_for_condition_source_type_like_cpp(source_type as i32)
            .and_then(|kind| world.loot_stores.get(&kind))
            .is_some_and(|store| store.have_loot_for(source_group))
    };
    let loot_source_entry_exists = |source_type: wow_constants::ConditionSourceType,
                                    source_group: u32,
                                    source_entry: i32| {
        let Some(source_entry) = u32::try_from(source_entry).ok() else {
            return false;
        };
        let Some(store) = loot_store_kind_for_condition_source_type_like_cpp(source_type as i32)
            .and_then(|kind| world.loot_stores.get(&kind))
        else {
            return false;
        };
        let Some(template) = store.get_loot_for(source_group) else {
            return false;
        };
        core.item_store.get(source_entry).is_some() || template.is_reference_like_cpp(source_entry)
    };
    let externally_skipped_conditions =
        wow_data::conditions::apply_external_condition_validation_like_cpp(
            &mut condition_load_report,
            wow_data::conditions::ConditionExternalValidationStoresLikeCpp {
                item_store: Some(core.item_store.as_ref()),
                spell_store: Some(&skills.spell_store),
                area_table_store: Some(core.area_table_store.as_ref()),
                skill_line_store: Some(skills.skill_line_store.as_ref()),
                map_store: Some(core.map_store.as_ref()),
                phase_store: Some(core.phase_store.as_ref()),
                quest_store: Some(world.quest_store.as_ref()),
                area_trigger_db2_store: Some(core.area_trigger_db2_store.as_ref()),
                graveyard_store: Some(&core.graveyard_store),
                spawn_group_store: Some(&core.spawn_group_store),
                creature_template_store: Some(core.creature_template_store.as_ref()),
                gameobject_template_store: Some(core.gameobject_template_store.as_ref()),
                trainer_store: Some(skills.trainer_store.as_ref()),
                conversation_line_template_store: Some(
                    items.conversation_line_template_store.as_ref(),
                ),
                area_trigger_template_store: Some(skills.area_trigger_template_store.as_ref()),
                creature_spawn_store: Some(core.creature_spawn_store.as_ref()),
                gameobject_spawn_store: Some(core.gameobject_spawn_store.as_ref()),
                active_event_store: Some(skills.active_event_store.as_ref()),
                world_state_store: Some(skills.world_state_store.as_ref()),
                difficulty_store: Some(core.difficulty_store.as_ref()),
                faction_store: Some(items.faction_store.as_ref()),
                achievement_store: Some(items.achievement_store.as_ref()),
                char_titles_store: Some(items.char_titles_store.as_ref()),
                battle_pet_species_store: Some(items.battle_pet_species_store.as_ref()),
                scenario_step_store: Some(items.scenario_step_store.as_ref()),
                scene_script_package_store: Some(items.scene_script_package_store.as_ref()),
                player_condition_store: Some(items.player_condition_store.as_ref()),
                max_skill_value: Some(max_skill_value_like_cpp(&world_configs)),
                loot_template_exists: Some(&loot_template_exists),
                loot_source_entry_exists: Some(&loot_source_entry_exists),
            },
        );
    for skipped in &condition_load_report.skipped {
        warn!(
            "Condition row skipped during C++ load-shape parsing: {:?}: {:?}",
            skipped.row, skipped.reason
        );
    }
    for skipped in &externally_skipped_conditions {
        warn!(
            "Condition row skipped during C++ external validation: {:?}: {:?}",
            skipped.condition, skipped.reason
        );
    }
    for warning in &condition_load_report.warnings {
        warn!("Condition load warning: {warning:?}");
    }
    let condition_store = Arc::new(condition_load_report.into_store_like_cpp());
    let condition_attachment_report = wow_data::attach_loaded_conditions_like_cpp(
        condition_store.as_ref(),
        Some(&mut core.gossip_store),
        Some(&mut skills.spell_store),
        Some(&mut core.phase_info_store),
        Some(&mut core.graveyard_store),
    );
    for missing in &condition_attachment_report.gossip_menus.missing_menus {
        warn!(
            "ConditionMgr gossip attachment warning: GossipMenu {} not found for condition id {:?}",
            missing.source_group, missing
        );
    }
    for missing in &condition_attachment_report
        .gossip_menu_items
        .missing_menu_items
    {
        warn!(
            "ConditionMgr gossip attachment warning: GossipMenuId {} Item {} not found for condition id {:?}",
            missing.source_group, missing.source_entry, missing
        );
    }
    info!(
        "Loaded C++ ConditionMgr store: {} buckets, {} externally skipped conditions, {} spell-click aura spell ids, {} spell implicit target condition rows attached ({} deferred), {} gossip menu condition rows attached ({} missing menus), {} gossip menu option condition rows attached ({} missing items), {} phase condition rows attached, {} graveyard condition rows attached",
        condition_store.bucket_count(),
        externally_skipped_conditions.len(),
        condition_attachment_report.spell_click_aura_spell_ids.len(),
        condition_attachment_report.spell_implicit_target_condition_count,
        condition_attachment_report.deferred_spell_implicit_target_condition_count,
        condition_attachment_report
            .gossip_menus
            .attached_condition_count,
        condition_attachment_report.gossip_menus.missing_menus.len(),
        condition_attachment_report
            .gossip_menu_items
            .attached_condition_count,
        condition_attachment_report
            .gossip_menu_items
            .missing_menu_items
            .len(),
        condition_attachment_report.phases.attached_condition_count,
        condition_attachment_report
            .graveyards
            .attached_condition_count
    );
    wow_world::conditions::set_condition_mgr_store_like_cpp(Arc::clone(&condition_store));
    let graveyard_store = Arc::new(core.graveyard_store);
    let npc_spell_click_store = load_async_arc(
        catalogs::gameplay_rule::load_npc_spell_click_store_like_cpp(
            &gameplay_rule_catalog_persistence,
            core.creature_template_lifecycle_store.as_ref(),
            &skills.spell_store,
        ),
        "Failed to load C++ npc_spellclick_spells rows",
    )
    .await?;
    let spellclick_templates_without_data = npc_spell_click_store
        .templates_with_spellclick_flag_but_no_data_like_cpp(
            core.creature_template_lifecycle_store
                .entries_like_cpp()
                .map(|template| (template.entry, template.npc_flags)),
        );
    let spellclick_template_flags_removed =
        Arc::make_mut(&mut core.creature_template_lifecycle_store)
            .remove_npc_flag_for_entries_like_cpp(
                spellclick_templates_without_data.iter().copied(),
                wow_data::UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP,
            );
    info!(
        "Loaded {} C++ npc_spellclick_spells rows ({} missing creature templates, {} missing spells, {} invalid user types logged-but-loaded like C++, {} templates with UNIT_NPC_FLAG_SPELLCLICK but no data, {} flags removed)",
        npc_spell_click_store.len(),
        npc_spell_click_store
            .load_report_like_cpp()
            .skipped_missing_creature_template,
        npc_spell_click_store
            .load_report_like_cpp()
            .skipped_missing_spell,
        npc_spell_click_store
            .load_report_like_cpp()
            .invalid_user_type_logged_but_loaded_like_cpp,
        spellclick_templates_without_data.len(),
        spellclick_template_flags_removed
    );
    let spell_target_position_store = load_async_arc(
        crate::spell::world_catalog::load_spell_target_position_like_cpp(
            &world.spell_world_catalog_persistence,
            &skills.spell_store,
            |map_id| core.map_store.get(u32::from(map_id)).is_some(),
        ),
        "Failed to load C++ spell_target_position rows",
    )
    .await?;
    info!(
        "Loaded {} C++ spell_target_position rows ({} missing maps, {} missing spells, {} missing effects, {} zero positions, {} unsupported target rows skipped)",
        spell_target_position_store.len(),
        spell_target_position_store
            .load_report_like_cpp()
            .skipped_missing_map,
        spell_target_position_store
            .load_report_like_cpp()
            .skipped_missing_spell,
        spell_target_position_store
            .load_report_like_cpp()
            .skipped_missing_effect,
        spell_target_position_store
            .load_report_like_cpp()
            .skipped_zero_position,
        spell_target_position_store
            .load_report_like_cpp()
            .skipped_unsupported_target
    );
    let spell_proc_outcome = crate::spell::world_catalog::load_spell_proc_like_cpp(
        &world.spell_world_catalog_persistence,
        &skills.spell_store,
        items.serverside_spell_store.as_ref(),
        items.spell_chain_store.as_ref(),
        core.difficulty_store.as_ref(),
        skills.spell_aura_options_store.as_ref(),
        skills.spell_class_options_store.as_ref(),
        skills.spell_procs_per_minute_store.as_ref(),
    )
    .await
    .context("Failed to load C++ spell_proc rows")?;
    let spell_proc_store = Arc::new(spell_proc_outcome.store);
    info!(
        "Loaded {} C++ spell_proc rows and generated {} implicit spell proc entries ({} validation issues)",
        spell_proc_outcome.loaded_row_count,
        spell_proc_outcome.generated_entry_count,
        spell_proc_outcome.errors.len()
    );
    let spell_required_outcome = crate::spell::world_catalog::load_spell_required_like_cpp(
        &world.spell_world_catalog_persistence,
        &skills.spell_store,
        items.spell_chain_store.as_ref(),
    )
    .await
    .context("Failed to load C++ spell_required rows")?;
    let spell_required_store = Arc::new(spell_required_outcome.store);
    info!(
        "Loaded {} C++ spell_required rows ({} validation issues)",
        spell_required_outcome.loaded_row_count,
        spell_required_outcome.errors.len()
    );
    let spell_group_outcome = crate::spell::world_catalog::load_spell_group_like_cpp(
        &world.spell_world_catalog_persistence,
        &skills.spell_store,
        items.spell_chain_store.as_ref(),
    )
    .await
    .context("Failed to load C++ spell_group rows")?;
    let spell_group_store = Arc::new(spell_group_outcome.store);
    info!(
        "Loaded {} C++ spell_group expanded definitions ({} validation issues)",
        spell_group_outcome.loaded_row_count,
        spell_group_outcome.errors.len()
    );
    let spell_group_stack_rule_outcome =
        crate::spell::world_catalog::load_spell_group_stack_rule_like_cpp(
            &world.spell_world_catalog_persistence,
            spell_group_store.as_ref(),
            &skills.spell_store,
            items.spell_chain_store.as_ref(),
        )
        .await
        .context("Failed to load C++ spell_group_stack_rules rows")?;
    let spell_group_stack_rule_store = Arc::new(spell_group_stack_rule_outcome.store);
    info!(
        "Loaded {} C++ spell_group_stack_rules rows and parsed {} same-effect groups ({} validation issues)",
        spell_group_stack_rule_outcome.loaded_row_count,
        spell_group_stack_rule_outcome.same_effect_parsed_count,
        spell_group_stack_rule_outcome.errors.len()
    );
    let spell_threat_outcome = crate::spell::world_catalog::load_spell_threat_like_cpp(
        &world.spell_world_catalog_persistence,
        &skills.spell_store,
    )
    .await
    .context("Failed to load C++ spell_threat rows")?;
    let spell_threat_store = Arc::new(spell_threat_outcome.store);
    info!(
        "Loaded {} C++ spell_threat rows ({} missing spells)",
        spell_threat_outcome.loaded_row_count,
        spell_threat_outcome.errors.len()
    );
    let spell_linked_outcome = crate::spell::world_catalog::load_spell_linked_like_cpp(
        &world.spell_world_catalog_persistence,
        &skills.spell_store,
    )
    .await
    .context("Failed to load C++ spell_linked_spell rows")?;
    let spell_linked_rejected_trigger_spell_ids = Arc::new(
        spell_linked_outcome
            .errors
            .iter()
            .map(|error| error.row.spell_trigger.unsigned_abs())
            .collect::<BTreeSet<_>>(),
    );
    let spell_linked_store = Arc::new(spell_linked_outcome.store);
    info!(
        "Loaded {} C++ spell_linked_spell rows ({} validation issues, {} warnings)",
        spell_linked_outcome.loaded_row_count,
        spell_linked_outcome.errors.len(),
        spell_linked_outcome.warnings.len()
    );
    let spell_totem_model_outcome = crate::spell::world_catalog::load_spell_totem_model_like_cpp(
        &world.spell_world_catalog_persistence,
        |spell_id| skills.spell_store.get(spell_id as i32).is_some(),
        |race_id| skills.chr_races_store.get(u32::from(race_id)).is_some(),
        |display_id| core.creature_display_info_store.get(display_id).is_some(),
    )
    .await
    .context("Failed to load C++ spell_totem_model rows")?;
    info!(
        "Loaded {} C++ spell_totem_model rows ({} validation issues)",
        spell_totem_model_outcome.loaded_row_count,
        spell_totem_model_outcome.errors.len()
    );
    let spell_pet_aura_outcome = crate::spell::world_catalog::load_spell_pet_aura_like_cpp(
        &world.spell_world_catalog_persistence,
        &skills.spell_store,
    )
    .await
    .context("Failed to load C++ spell_pet_auras rows")?;
    let spell_pet_aura_store = Arc::new(spell_pet_aura_outcome.store);
    info!(
        "Loaded {} C++ spell_pet_auras rows ({} validation issues)",
        spell_pet_aura_outcome.loaded_row_count,
        spell_pet_aura_outcome.errors.len()
    );
    let trainer_spell_static_authority =
        spell::acquisition_loader::load_trainer_static_authority_like_cpp(
            &core.data_dir,
            &core.locale,
            &skills.spell_acquisition_startup_persistence,
            &core.db2_hotfix_removals,
            &skills.spell_store,
            items.spell_chain_store.as_ref(),
            items.spell_acquisition_catalog.as_ref(),
            spell_linked_store.as_ref(),
            spell_pet_aura_store.as_ref(),
            skills.spell_aura_restrictions_store.as_ref(),
            skills.spell_casting_requirements_store.as_ref(),
            skills.spell_equipped_items_store.as_ref(),
            world.spell_area_store.as_ref(),
            |item_id| items.item_stats_store.sparse_template(item_id).is_some(),
        )
        .await
        .context("Failed to audit normal trainer wrapper authority")?;
    skills.spell_store.install_effective_cast_costs_like_cpp(
        trainer_spell_static_authority.cast_cost_store.clone(),
    );
    let spell_acquisition_safe_cast_spell_ids =
        Arc::new(trainer_spell_static_authority.safe_cast_spell_ids);
    let spell_acquisition_valid_craft_spell_ids =
        Arc::new(trainer_spell_static_authority.valid_craft_spell_ids);
    let spell_script_exact_spell_ids =
        Arc::new(trainer_spell_static_authority.spell_script_exact_spell_ids);
    let spell_script_all_rank_root_spell_ids =
        Arc::new(trainer_spell_static_authority.spell_script_all_rank_root_spell_ids);
    let legacy_spell_script_spell_ids =
        Arc::new(trainer_spell_static_authority.legacy_spell_script_spell_ids);
    info!(
        safe_cast_count = spell_acquisition_safe_cast_spell_ids.len(),
        valid_craft_count = spell_acquisition_valid_craft_spell_ids.len(),
        spell_script_exact_count = spell_script_exact_spell_ids.len(),
        spell_script_all_rank_count = spell_script_all_rank_root_spell_ids.len(),
        legacy_spell_script_count = legacy_spell_script_spell_ids.len(),
        "Loaded fail-closed normal trainer spell-acquisition authority"
    );
    let spell_store = Arc::new(skills.spell_store);
    // Shared group registry, pending invites, and Auction House manager (#39)
    let group_registry = Arc::new(GroupRegistry::new());
    let pending_invites = Arc::new(PendingInvites::new());
    let guild_registry = Arc::new(wow_social::guild::GuildRegistry::new());
    guild_registry.set_item_guid_generator_like_cpp(Arc::clone(&item_guid_generator));
    let channel_registry = Arc::new(wow_social::channel::ChannelRegistry::new());
    let channel_persistence_port: Arc<dyn wow_persistence::ChannelPersistencePortLikeCpp> =
        Arc::new(wow_database::MariaDbChannelPersistenceAdapterLikeCpp::new(
            Arc::clone(&char_db),
        ));
    wow_world_core::channel_persistence::install_global_channel_persistence_port_like_cpp(Some(
        Arc::clone(&channel_persistence_port),
    ));
    info!(
        "Loaded {} persisted custom chat channels from character DB",
        wow_world::hydrate_startup_custom_channels_like_cpp(
            &channel_registry,
            channel_persistence_port.as_ref(),
            realm_id,
            wow_config::get_value_default("PreserveCustomChannels", false),
            wow_config::get_value_default("PreserveCustomChannelDuration", 14u32),
            wow_config::get_value_default("AllowTwoSide.Interaction.Channel", false)
        )
        .await
    );
    let runtime_persistence =
        crate::session_resources::RuntimePersistenceAdaptersLikeCpp::from_char_db(&char_db);
    let (boss_arena_persistence, periodic_calendar_registry, periodic_calendar_port) = (
        Arc::clone(&runtime_persistence.arena),
        Arc::clone(&runtime_persistence.calendar_registry),
        Arc::clone(&runtime_persistence.calendar),
    );
    let criteria_tree_catalog = Arc::new(
        wow_world_core::session::load_criteria_tree_catalog_from_data_dir_like_cpp(
            &core.data_dir,
            &core.locale,
        )
        .unwrap_or_default(),
    );
    let social_boot = wow_world::hydrate_startup_social_state_with_support_like_cpp(&guild_registry, runtime_persistence.guild.as_ref(), &wow_database::MariaDbGuildAchievementAdapterLikeCpp::new(Arc::clone(&char_db)), runtime_persistence.arena.as_ref(), Some((runtime_persistence.calendar_registry.as_ref(), runtime_persistence.calendar.as_ref())), Some(&wow_database::support_bug_report_adapter::MariaDbSupportBugReportPersistenceAdapterLikeCpp::new(Arc::clone(&char_db))), realm_id).await;
    info!(
        "Loaded {} guilds, {} guild achievement sets, {} arena teams, {} calendar events ({} invites), {} bugs, {} complaints, {} suggestions from character DB",
        social_boot.guilds_loaded,
        social_boot.guild_achievements_loaded,
        social_boot.arena_teams_loaded,
        social_boot.calendar_events_loaded,
        social_boot.calendar_invites_loaded,
        social_boot.support_bugs_loaded,
        social_boot.support_complaints_loaded,
        social_boot.support_suggestions_loaded
    );
    let player_mail_adapter = Arc::new(
        wow_database::MariaDbPlayerMailPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
    );
    let auction_house = Arc::new(wow_world_core::auction::AuctionHouseMgrLikeCpp::new(Some(
        Arc::new(
            wow_database::MariaDbAuctionHousePersistenceAdapterLikeCpp::with_shared_mail_ids(
                Arc::clone(&char_db),
                player_mail_adapter.shared_mail_ids(),
            ),
        ),
    )));
    auction_house.set_item_guid_generator_like_cpp(Arc::clone(&item_guid_generator));
    let loaded_auctions = auction_house
        .load_from_persistence_like_cpp(realm_id)
        .await
        .unwrap_or_else(|e| {
            warn!("Auction startup load skipped: {e}");
            0
        });
    info!("Loaded {loaded_auctions} auctions from character DB");
    let player_mail_persistence_port: Arc<dyn wow_persistence::PlayerMailPersistencePortLikeCpp> =
        player_mail_adapter;
    match player_mail_persistence_port
        .return_or_delete_old_mails_like_cpp(
            wow_core::GameTime::now().as_secs() as i64,
            Vec::new(),
            false,
        )
        .await
    {
        Ok(s) => info!(
            "Startup ReturnOrDeleteOldMails: returned={} deleted={}",
            s.returned_count, s.deleted_count
        ),
        Err(e) => warn!("Startup ReturnOrDeleteOldMails skipped: {e}"),
    }
    let represented_group_persistence_adapter = Arc::new(wow_database::represented_group_persistence_adapter::MariaDbRepresentedGroupPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)));
    let group_load_summary = load_groups_from_character_database_like_cpp(
        represented_group_persistence_adapter.as_ref(),
        group_registry.as_ref(),
        core.difficulty_store.as_ref(),
    )
    .await
    .context("Failed to load C++ group startup state")?;
    info!(
        "Loaded C++ group startup state: groups={} member-rows={} members={} skipped-groups={} skipped-members={}",
        group_load_summary.loaded_groups,
        group_load_summary.loaded_member_rows,
        group_load_summary.loaded_members,
        group_load_summary.skipped_group_rows,
        group_load_summary.skipped_member_rows
    );
    // File-backed terrain so the live spawn/respawn path ground-snaps
    // creatures with real `.map` heights (issue #15). DataDir-rooted, lazy;
    // shared by every session and the canonical creature runtime.
    let live_terrain = Arc::new(
        wow_world::terrain::LiveTerrainHeights::new_with_static_vmap_config_like_cpp(
            &core.data_dir,
            wow_config::get_value_default("vmap.enableLOS", true),
            wow_config::get_value_default("vmap.enableHeight", true),
            Some(Arc::clone(&world.disable_mgr)),
        ),
    );
    let instance_lock_persistence_port = Arc::new(
        wow_database::MariaDbInstanceLockPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
    )
        as Arc<dyn wow_persistence::InstanceLockPersistencePortLikeCpp>;
    let group_loot_money_adapter =
        wow_database::group_loot_money_adapter::MariaDbGroupLootMoneyPersistenceAdapterLikeCpp::new(
            Arc::clone(&char_db),
        );
    let loaded_instance_lock_mgr = load_instance_locks_and_retire_chest_sources(
        realm_id,
        instance_lock_persistence_port.as_ref(),
        &group_loot_money_adapter,
        &core.map_store,
        &skills.map_difficulty_store,
    )
    .await?;
    let registered_instance_ids = loaded_instance_lock_mgr.registered_instance_ids_like_cpp_order();
    let instance_lock_mgr = Arc::new(std::sync::RwLock::new(loaded_instance_lock_mgr));
    let mut canonical_map_manager = create_canonical_map_manager(&world_configs)
        .with_record_creature_lifecycle_events_like_cpp(
            world_module_hooks.creature_events_wanted_like_cpp(),
        );
    let mut templates = wow_database::world::load_instance_script_templates(&world_db).await?;
    templates.retain(|map_id, _| core.map_store.get(*map_id).is_some());
    canonical_map_manager.set_instance_script_templates(templates);
    let canonical_map_manager = Arc::new(Mutex::new(canonical_map_manager));
    assert!(player_registry.bind_canonical_map_manager(Arc::clone(&canonical_map_manager)));
    match canonical_map_manager.lock() {
        Ok(mut manager) => install_canonical_spawn_group_initializer_like_cpp(
            &mut manager,
            Arc::clone(&items.canonical_spawn_metadata),
            Arc::clone(&condition_store),
            Arc::clone(&items.persisted_respawn_times),
            Arc::clone(&core.map_store),
        ),
        Err(_) => {
            warn!("Canonical MapManager lock poisoned; InitSpawnGroupState hook not installed")
        }
    }
    register_loaded_instance_ids(canonical_map_manager.as_ref(), &registered_instance_ids);
    let loaded_grid_creature_respawn_caches = LoadedGridCreatureRespawnCachesLikeCpp {
        realm_id,
        phase_stores: LoadedGridPhaseStores {
            phases: Arc::clone(&core.phase_store),
            groups: Arc::clone(&core.phase_group_store),
        },
        template_store: Arc::clone(&core.creature_template_lifecycle_store),
        sparring_store: Arc::clone(&core.creature_template_sparring_store),
        difficulty_store: Arc::clone(&core.creature_difficulty_store),
        base_stats_store: Arc::clone(&core.creature_base_stats_store),
        chr_classes_store: Arc::clone(&skills.chr_classes_store),
        power_type_store: Arc::clone(&skills.power_type_store),
        health_rates: core.creature_health_rates,
        display_store: Arc::clone(&core.creature_display_info_store),
        model_store: Arc::clone(&core.creature_model_data_store),
        model_info_store: Arc::clone(&core.creature_model_info_store),
        creature_equipment_store: Arc::clone(&items.creature_equipment_store),
        creature_addon_store: Arc::clone(&skills.creature_addon_store),
        spell_x_spell_visual_store: Arc::clone(&world.spell_x_spell_visual_store),
        vehicle_store: Arc::clone(&core.vehicle_store),
        vehicle_seat_store: Arc::clone(&core.vehicle_seat_store),
        vehicle_accessory_store: Arc::clone(&core.vehicle_accessory_store),
        gameobject_template_store: Arc::clone(&core.gameobject_template_lifecycle_store),
        gameobject_override_store: Arc::clone(&core.gameobject_override_lifecycle_store),
    };
    wow_world_core::game_event_runtime_bridge::install_global_game_event_announcement_context_like_cpp(
        Some(Arc::clone(&items.trinity_string_store)),
        u32::from(realm_id),
    );
    wow_world_core::game_event_runtime_bridge::install_global_game_event_control_port_like_cpp(
        Some(Arc::new(CanonicalGameEventControlAdapterLikeCpp(
            Arc::clone(&items.canonical_spawn_metadata),
        ))),
    );
    spawn_store_loader::install_global_game_event_npc_flag_hook_like_cpp(
        &items.canonical_spawn_metadata,
    );
    let game_event_scheduler = {
        let event_now = Instant::now();
        let current_time_secs = current_unix_time_secs_like_cpp();
        let (game_event_outcome, active_event_ids, mut db_bridge_summary) = {
            let mut canonical_spawn_metadata =
                items.canonical_spawn_metadata.lock().map_err(|_| {
                    anyhow::anyhow!(
                        "CanonicalSpawnMetadataLikeCpp mutex poisoned during GameEvent StartSystem"
                    )
                })?;
            let outcome = canonical_spawn_metadata.start_system_and_arena_season_like_cpp(
                current_time_secs,
                u8::try_from(wow_config::get_value_default::<i32>(
                    "Arena.ArenaSeason.ID",
                    32,
                ))
                .unwrap_or(0),
            );
            let db_bridge_summary = materialize_game_event_world_event_state_db_bridge_like_cpp(
                &outcome,
                &canonical_spawn_metadata,
            );
            let active_event_ids = canonical_spawn_metadata
                .game_event_active_set_like_cpp()
                .active_event_ids_like_cpp()
                .collect::<Vec<_>>();
            (outcome, active_event_ids, db_bridge_summary)
        };
        execute_game_event_world_event_state_db_bridge_like_cpp(
            items.game_event_persistence.as_ref(),
            &mut db_bridge_summary,
        )
        .await;
        let mut side_effect_summary = {
            let mut manager = canonical_map_manager.lock().map_err(|_| {
                anyhow::anyhow!("Canonical MapManager mutex poisoned during GameEvent StartSystem")
            })?;
            let mut canonical_spawn_metadata = items.canonical_spawn_metadata.lock().map_err(|_| {
                anyhow::anyhow!("CanonicalSpawnMetadataLikeCpp mutex poisoned during GameEvent StartSystem side effects")
            })?;
            let mut world_state_mgr = items.world_state_mgr.lock().map_err(|_| {
                anyhow::anyhow!(
                    "WorldStateMgrLikeCpp mutex poisoned during GameEvent StartSystem side effects"
                )
            })?;
            consume_game_event_live_update_side_effects_like_cpp(
                &mut manager,
                &mut canonical_spawn_metadata,
                &loaded_grid_creature_respawn_caches,
                Some(items.battlemaster_list_typed_store.as_ref()),
                Some(&mut world_state_mgr),
                Some(player_registry.as_ref()),
                &active_event_ids,
                &game_event_outcome,
                wc_bool!(world_configs, "CONFIG_EVENT_ANNOUNCE", false),
            )
        };
        execute_game_event_seasonal_quest_db_deletes_like_cpp(
            items.game_event_persistence.as_ref(),
            &mut side_effect_summary,
        )
        .await;
        fanout_reset_event_seasonal_quests_to_player_sessions_after_db_delete_like_cpp(
            Some(player_registry.as_ref()),
            &mut side_effect_summary,
        );
        debug!(
            scanned_event_ids = game_event_outcome.scanned_event_ids.len(),
            queued_activation_event_ids = game_event_outcome.queued_activation_event_ids.len(),
            queued_deactivation_event_ids = game_event_outcome.queued_deactivation_event_ids.len(),
            start_outcomes = game_event_outcome.start_outcomes.len(),
            stop_outcomes = game_event_outcome.stop_outcomes.len(),
            negative_spawn_event_ids = game_event_outcome.negative_spawn_event_ids.len(),
            world_nextphase_finished = game_event_outcome.world_nextphase_finished.len(),
            world_conditions_save_requested =
                game_event_outcome.world_conditions_save_requested.len(),
            game_event_db_saves_queued = db_bridge_summary.saves_queued,
            game_event_db_saves_executed = db_bridge_summary.saves_executed,
            game_event_db_saves_failed = db_bridge_summary.saves_failed,
            game_event_db_saves_skipped_event_id_out_of_range =
                db_bridge_summary.saves_skipped_event_id_out_of_range,
            game_event_db_saves_skipped_missing_event =
                db_bridge_summary.saves_skipped_missing_event,
            game_event_db_deletes_queued = db_bridge_summary.deletes_queued,
            game_event_db_deletes_executed = db_bridge_summary.deletes_executed,
            game_event_db_deletes_failed = db_bridge_summary.deletes_failed,
            game_event_db_deletes_skipped_event_id_out_of_range =
                db_bridge_summary.deletes_skipped_event_id_out_of_range,
            game_event_db_condition_delete_rows_queued =
                db_bridge_summary.condition_delete_rows_queued,
            game_event_db_condition_delete_rows_executed =
                db_bridge_summary.condition_delete_rows_executed,
            game_event_db_condition_delete_rows_failed =
                db_bridge_summary.condition_delete_rows_failed,
            invalid_check_outcomes = game_event_outcome.invalid_check_outcomes.len(),
            invalid_next_check_outcomes = game_event_outcome.invalid_next_check_outcomes.len(),
            next_update_delay_millis = game_event_outcome.next_update_delay_millis,
            side_effect_actions = side_effect_summary.actions.len(),
            spawn_actions = side_effect_summary.spawn_actions,
            unspawn_actions = side_effect_summary.unspawn_actions,
            announce_event_actions = side_effect_summary.announce_event_actions,
            announce_event_description_len_total =
                side_effect_summary.announce_event_description_len_total,
            announce_event_world_text_represented =
                side_effect_summary.announce_event_world_text_represented,
            announce_event_lines = side_effect_summary.announce_event_lines,
            announce_event_registry_missing = side_effect_summary.announce_event_registry_missing,
            announce_event_send_attempted = side_effect_summary.announce_event_send_attempted,
            announce_event_send_queued = side_effect_summary.announce_event_send_queued,
            announce_event_send_failed = side_effect_summary.announce_event_send_failed,
            announce_event_not_in_world_skipped =
                side_effect_summary.announce_event_not_in_world_skipped,
            change_equip_or_model_actions = side_effect_summary.change_equip_or_model_actions,
            change_equip_or_model_records_seen =
                side_effect_summary.change_equip_or_model_records_seen,
            change_equip_or_model_records_applied =
                side_effect_summary.change_equip_or_model_records_applied,
            change_equip_or_model_maps_matched =
                side_effect_summary.change_equip_or_model_maps_matched,
            change_equip_or_model_live_creatures_mutated =
                side_effect_summary.change_equip_or_model_live_creatures_mutated,
            change_equip_or_model_model_validation_unavailable =
                side_effect_summary.change_equip_or_model_model_validation_unavailable,
            update_event_quests_actions = side_effect_summary.update_event_quests_actions,
            update_event_quests_creature_records_seen =
                side_effect_summary.update_event_quests_creature_records_seen,
            update_event_quests_gameobject_records_seen =
                side_effect_summary.update_event_quests_gameobject_records_seen,
            update_event_quests_creature_inserted =
                side_effect_summary.update_event_quests_creature_inserted,
            update_event_quests_gameobject_inserted =
                side_effect_summary.update_event_quests_gameobject_inserted,
            update_event_quests_creature_removed =
                side_effect_summary.update_event_quests_creature_removed,
            update_event_quests_gameobject_removed =
                side_effect_summary.update_event_quests_gameobject_removed,
            update_event_quests_creature_skipped_active_other_event =
                side_effect_summary.update_event_quests_creature_skipped_active_other_event,
            update_event_quests_gameobject_skipped_active_other_event =
                side_effect_summary.update_event_quests_gameobject_skipped_active_other_event,
            update_world_states_actions = side_effect_summary.update_world_states_actions,
            update_world_states_no_holiday = side_effect_summary.update_world_states_no_holiday,
            update_world_states_missing_event =
                side_effect_summary.update_world_states_missing_event,
            update_world_states_store_missing =
                side_effect_summary.update_world_states_store_missing,
            update_world_states_holiday_not_weekend_battleground =
                side_effect_summary.update_world_states_holiday_not_weekend_battleground,
            update_world_states_battlemaster_list_missing =
                side_effect_summary.update_world_states_battlemaster_list_missing,
            update_world_states_holiday_world_state_zero =
                side_effect_summary.update_world_states_holiday_world_state_zero,
            update_world_states_holiday_lookup_unrepresented =
                side_effect_summary.update_world_states_holiday_lookup_unrepresented,
            update_world_states_set_value_represented =
                side_effect_summary.update_world_states_set_value_represented,
            update_world_states_last_world_state_id =
                side_effect_summary.update_world_states_last_world_state_id,
            update_world_states_last_world_state_value =
                side_effect_summary.update_world_states_last_world_state_value,
            update_npc_flags_actions = side_effect_summary.update_npc_flags_actions,
            update_npc_flags_records_seen = side_effect_summary.update_npc_flags_records_seen,
            update_npc_flags_maps_matched = side_effect_summary.update_npc_flags_maps_matched,
            update_npc_flags_live_creatures_mutated =
                side_effect_summary.update_npc_flags_live_creatures_mutated,
            update_npc_flags2_applied = side_effect_summary.update_npc_flags2_applied,
            update_npc_vendor_actions = side_effect_summary.update_npc_vendor_actions,
            update_npc_vendor_records_seen = side_effect_summary.update_npc_vendor_records_seen,
            update_npc_vendor_items_added = side_effect_summary.update_npc_vendor_items_added,
            update_npc_vendor_items_removed = side_effect_summary.update_npc_vendor_items_removed,
            update_npc_vendor_missing_event_buckets =
                side_effect_summary.update_npc_vendor_missing_event_buckets,
            update_npc_vendor_remove_misses = side_effect_summary.update_npc_vendor_remove_misses,
            update_npc_vendor_no_match = side_effect_summary.update_npc_vendor_no_match,
            reset_event_seasonal_quests_actions =
                side_effect_summary.reset_event_seasonal_quests_actions,
            reset_event_seasonal_quests_character_db_delete_executed =
                side_effect_summary.reset_event_seasonal_quests_character_db_delete_executed,
            reset_event_seasonal_quests_character_db_delete_failed =
                side_effect_summary.reset_event_seasonal_quests_character_db_delete_failed,
            "GameEventMgr::StartSystem complete: active events initialized, WUPDATE_EVENTS scheduled, and live spawn/unspawn/announce/world-state/SmartAI/seasonal-quest side effects applied"
        );
        CanonicalGameEventSchedulerLikeCpp::start_system(
            event_now,
            game_event_outcome.next_update_delay_millis,
        )
        .with_event_announce_like_cpp(wc_bool!(
            world_configs,
            "CONFIG_EVENT_ANNOUNCE",
            false
        ))
    };
    let (game_event_quest_complete_tx, game_event_quest_complete_rx) = flume::bounded(1024);
    let game_event_quest_complete_handle =
        tokio::spawn(run_game_event_quest_complete_processor_like_cpp(
            game_event_quest_complete_rx,
            Arc::clone(&items.canonical_spawn_metadata),
            Arc::clone(&items.game_event_persistence),
        ));
    let world_listener_policy = WorldListenerPolicyLikeCpp {
        max_overspeed_pings: world_config_u32(&world_configs, "CONFIG_MAX_OVERSPEED_PINGS", 2),
        socket_timeouts: SocketTimeoutsLikeCpp {
            unauthenticated_secs: u64::from(wc_u32!(
                world_configs,
                "CONFIG_SOCKET_TIMEOUTTIME",
                900
            )),
            active_secs: u64::from(wc_u32!(
                world_configs,
                "CONFIG_SOCKET_TIMEOUTTIME_ACTIVE",
                60
            )),
        },
        ip_location_store: Some(Arc::clone(&ip_location_store)),
    };
    // The Player lifecycle port is composed here, before any session is
    // accepted, so a build that cannot persist lifecycle state fails at
    // startup rather than silently dropping offline marks at logout (#200).
    let (character_identity_cache, player_name_query_persistence_port) =
        wow_database::build_player_name_query_port_like_cpp(Arc::clone(&char_db), &login_db)
            .await
            .context("Failed to load C++ character identity cache")?;
    let player_lifecycle_port: Arc<dyn wow_persistence::PlayerLifecyclePortLikeCpp> = Arc::new(
        wow_database::player::lifecycle_adapter::MariaDbPlayerLifecycleAdapterLikeCpp::new(
            Arc::clone(&char_db),
            Arc::clone(&login_db),
            Arc::clone(&world_db),
        ),
    );
    let character_administration_persistence_port: Arc<
        dyn wow_persistence::CharacterAdministrationPersistencePortLikeCpp,
    > = Arc::new(
        wow_database::MariaDbCharacterAdministrationPersistenceAdapterLikeCpp::new(
            Arc::clone(&char_db),
            Arc::clone(&world_db),
            Arc::clone(&character_identity_cache),
        )
        .with_login_db_like_cpp(Arc::clone(&login_db)),
    );
    let character_enumeration_persistence_port = Arc::new(
        wow_database::MariaDbCharacterEnumerationPersistenceAdapterLikeCpp::new(Arc::clone(
            &char_db,
        )),
    )
        as Arc<dyn wow_persistence::CharacterEnumerationPersistencePortLikeCpp>;
    let item_template_addon_catalog_persistence_port = Arc::new(
        wow_database::MariaDbItemTemplateAddonCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        )),
    )
        as Arc<dyn wow_persistence::ItemTemplateAddonCatalogPersistencePortLikeCpp>;
    let loot_template_catalog_persistence_port = Arc::new(
        wow_database::MariaDbLootTemplateCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        )),
    )
        as Arc<dyn wow_persistence::LootTemplateCatalogPersistencePortLikeCpp>;
    let vendor_catalog_persistence_port = Arc::new(
        wow_database::MariaDbVendorCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db))
            .with_hotfix_db(Arc::clone(&hotfix_db)),
    )
        as Arc<dyn wow_persistence::VendorCatalogPersistencePortLikeCpp>;
    let visibility_spawn_catalog_persistence_port = Arc::new(
        wow_database::MariaDbVisibilitySpawnCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        )),
    )
        as Arc<dyn wow_persistence::VisibilitySpawnCatalogPersistencePortLikeCpp>;
    let gossip_catalog_persistence_port: Arc<
        dyn wow_persistence::GossipCatalogPersistencePortLikeCpp,
    > = core.gossip_catalog_adapter.clone();
    let session_account_state_port: Arc<dyn wow_persistence::SessionAccountStatePortLikeCpp> =
        Arc::new(
            wow_database::session_account_state_adapter::MariaDbSessionAccountStateAdapterLikeCpp::new(
                Arc::clone(&char_db),
            ),
        );
    let packet_spoof_ban_persistence_port: Arc<
        dyn wow_persistence::PacketSpoofBanPersistencePortLikeCpp,
    > = Arc::new(
        wow_database::packet_spoof_ban_adapter::MariaDbPacketSpoofBanPersistenceAdapterLikeCpp::new(
            Arc::clone(&login_db),
        ),
    );
    let void_storage_persistence_port: Arc<dyn wow_persistence::VoidStoragePersistencePortLikeCpp> =
        Arc::new(
            wow_database::void_storage_adapter::MariaDbVoidStoragePersistenceAdapterLikeCpp::new(
                Arc::clone(&char_db),
            ),
        );
    let social_persistence_port: Arc<dyn wow_persistence::SocialPersistencePortLikeCpp> = Arc::new(
        wow_database::social_adapter::MariaDbSocialPersistenceAdapterLikeCpp::new(Arc::clone(
            &char_db,
        )),
    );
    let map_corpse_persistence_port: Arc<dyn wow_persistence::MapCorpsePersistencePortLikeCpp> =
        Arc::new(
            wow_database::map_corpse_adapter::MariaDbMapCorpsePersistenceAdapterLikeCpp::new(
                Arc::clone(&char_db),
            ),
        );
    let quest_poi_persistence_port: Arc<dyn wow_persistence::QuestPoiPersistencePortLikeCpp> =
        Arc::new(
            wow_database::quest::poi_adapter::MariaDbQuestPoiPersistenceAdapterLikeCpp::new(
                Arc::clone(&world_db),
            ),
        );
    let stored_item_money_persistence_port: Arc<
        dyn wow_persistence::StoredItemMoneyPersistencePortLikeCpp,
    > = Arc::new(
        wow_database::stored_item_money_adapter::MariaDbStoredItemMoneyPersistenceAdapterLikeCpp::new(
            Arc::clone(&char_db),
        ),
    );
    let group_loot_money_persistence_port: Arc<
        dyn wow_persistence::GroupLootMoneyPersistencePortLikeCpp,
    > = Arc::new(group_loot_money_adapter);
    let represented_group_persistence_port: Arc<
        dyn wow_persistence::RepresentedGroupPersistencePortLikeCpp,
    > = represented_group_persistence_adapter;
    let support_bug_report_persistence_port: Arc<
        dyn wow_persistence::SupportBugReportPersistencePortLikeCpp,
    > = Arc::new(
        wow_database::support_bug_report_adapter::MariaDbSupportBugReportPersistenceAdapterLikeCpp::new(
            Arc::clone(&char_db),
        ),
    );
    let spell_acquisition_port = spell_acquisition_port(Arc::clone(&char_db));
    let battle_pet_purchase_persistence_port = Arc::new(
        wow_database::CharacterBattlePetPurchasePersistenceAdapterLikeCpp::new(Arc::clone(
            &char_db,
        )),
    )
        as Arc<dyn wow_persistence::BattlePetPurchasePersistencePortLikeCpp>;
    // Build session resources
    let stored_item_persistence_port = Arc::new(
        wow_database::MariaDbStoredItemPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
    )
        as Arc<dyn wow_persistence::StoredItemPersistencePortLikeCpp>;
    let player_inventory_persistence_port = Arc::new(
        wow_database::MariaDbPlayerInventoryPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
    )
        as Arc<dyn wow_persistence::PlayerInventoryPersistencePortLikeCpp>;
    let player_quest_persistence_port = Arc::new(
        wow_database::MariaDbPlayerQuestPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
    )
        as Arc<dyn wow_persistence::PlayerQuestPersistencePortLikeCpp>;
    let player_quest_reward_persistence_port = Arc::new(
        wow_database::MariaDbPlayerQuestRewardPersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
    )
        as Arc<dyn wow_persistence::PlayerQuestRewardPersistencePortLikeCpp>;
    let vendor_trade_persistence_port = Arc::new(
        wow_database::MariaDbVendorTradePersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
    )
        as Arc<dyn wow_persistence::VendorTradePersistencePortLikeCpp>;
    let persistence = wow_world::session::SessionPersistencePortsLikeCpp::required_like_cpp(
        wow_world::session::SessionAdmissionPersistenceLikeCpp::required_like_cpp(
            Arc::clone(&character_administration_persistence_port),
            Arc::clone(&character_enumeration_persistence_port),
            Arc::clone(&session_account_state_port),
            Arc::clone(&packet_spoof_ban_persistence_port),
            Arc::clone(&player_name_query_persistence_port),
            Arc::clone(&support_bug_report_persistence_port),
        ),
        wow_world::session::PlayerPersistenceCapabilitiesLikeCpp::required_like_cpp(
            Arc::clone(&player_lifecycle_port),
            Arc::clone(&void_storage_persistence_port),
            Arc::clone(&social_persistence_port),
            Arc::clone(&stored_item_money_persistence_port),
            Arc::clone(&stored_item_persistence_port),
            Arc::clone(&player_inventory_persistence_port),
            Arc::clone(&player_quest_persistence_port),
            Arc::clone(&player_quest_reward_persistence_port),
            Arc::clone(&vendor_trade_persistence_port),
            Arc::clone(&spell_acquisition_port),
            Arc::clone(&instance_lock_persistence_port),
            Arc::clone(&battle_pet_purchase_persistence_port),
        )
        .with_player_trade_like_cpp(Arc::new(
            wow_database::MariaDbPlayerTradePersistenceAdapterLikeCpp::new(Arc::clone(&char_db)),
        ))
        .with_player_mail_like_cpp(Arc::clone(&player_mail_persistence_port)),
        wow_world::session::WorldPersistenceCapabilitiesLikeCpp::required_like_cpp(
            Arc::clone(&map_corpse_persistence_port),
            Arc::clone(&group_loot_money_persistence_port),
            Arc::clone(&represented_group_persistence_port),
        ),
        wow_world::session::CatalogPersistenceCapabilitiesLikeCpp::required_like_cpp(
            Arc::clone(&quest_poi_persistence_port),
            Arc::clone(&item_template_addon_catalog_persistence_port),
            Arc::clone(&loot_template_catalog_persistence_port),
            Arc::clone(&vendor_catalog_persistence_port),
            Arc::clone(&visibility_spawn_catalog_persistence_port),
            Arc::clone(&gossip_catalog_persistence_port),
        ),
    );
    let grid_canonical_map_manager = Arc::clone(&canonical_map_manager);
    let grid_spawn_metadata = Arc::clone(&items.canonical_spawn_metadata);
    let grid_loaded_caches = loaded_grid_creature_respawn_caches.clone();
    let grid_map_store = Arc::clone(&core.map_store);
    let grid_area_trigger_template_store = Arc::clone(&skills.area_trigger_template_store);
    let player_grid_loader = Arc::new(move |map_id, instance_id, position| {
        ensure_login_player_grid_loaded_like_cpp(
            &grid_canonical_map_manager,
            &grid_spawn_metadata,
            &grid_loaded_caches,
            grid_area_trigger_template_store.as_ref(),
            Some(grid_map_store.as_ref()),
            map_id,
            instance_id,
            position,
        )
    });
    let session_resources = SessionResources {
        core: SessionCoreCapabilitiesLikeCpp {
            packet_handlers: Arc::clone(&packet_handler_registry),
            handler_catalogs: Arc::new(wow_world::session::SessionHandlerCatalogsLikeCpp {
                object_mgr: Arc::clone(&items.object_mgr_catalogs),
                player_grid_loader,
                area_triggers: Arc::new(wow_world::session::AreaTriggerCatalogsLikeCpp {
                    db2: Arc::clone(&core.area_trigger_db2_store),
                    destinations: Arc::clone(&items.area_trigger_store),
                    scripts: Arc::clone(&items.area_trigger_script_store),
                    taverns: Arc::clone(&items.tavern_area_trigger_store),
                    script_dispatcher: None,
                }),
                item_valuation: Arc::new(wow_world::session::ItemValuationCatalogsLikeCpp {
                    import_prices: Arc::clone(&core.import_price_stores),
                    price_base: Arc::clone(&core.item_price_base_store),
                    item_classes: Arc::clone(&core.item_class_store),
                    currency_costs: Arc::clone(&core.item_currency_cost_store),
                    disenchant_loot: Arc::clone(&items.item_disenchant_loot_store),
                }),
                player_bootstrap: Arc::new(wow_world::session::PlayerBootstrapCatalogsLikeCpp {
                    create_info: Arc::clone(&items.player_create_info_store),
                    glyph_properties: Arc::clone(&skills.glyph_properties_store),
                    talent_tabs: Arc::clone(&skills.talent_tab_store),
                    trait_node_entries: Arc::clone(&skills.trait_node_entry_store),
                    cast_spells: Arc::clone(&items.player_create_cast_spell_store),
                    custom_spells: Arc::clone(&items.player_create_custom_spell_store),
                    start_all_spells: wc_bool!(world_configs, "CONFIG_START_ALL_SPELLS", false),
                    start_all_explored: wc_bool!(world_configs, "CONFIG_START_ALL_EXPLORED", false),
                    start_all_reputation: wc_bool!(world_configs, "CONFIG_START_ALL_REP", false),
                }),
                player_rest_rates: Arc::new(wow_world::session::PlayerRestRatePolicyLikeCpp {
                    offline_wilderness: wc_f32!(
                        world_configs,
                        "RATE_REST_OFFLINE_IN_WILDERNESS",
                        1.0
                    ),
                    offline_tavern_or_city: wc_f32!(
                        world_configs,
                        "RATE_REST_OFFLINE_IN_TAVERN_OR_CITY",
                        1.0
                    ),
                    ingame: world_config_f32(&world_configs, "RATE_REST_INGAME", 1.0),
                }),
                creature_spawns: Arc::new(wow_world::session::CreatureSpawnCatalogsLikeCpp {
                    difficulty: Arc::clone(&core.creature_difficulty_store),
                    base_stats: Arc::clone(&core.creature_base_stats_store),
                    health_rates: core.creature_health_rates,
                    addons: Arc::clone(&skills.creature_addon_store),
                    equipment: Arc::clone(&items.creature_equipment_store),
                    power_types: Arc::clone(&skills.power_type_store),
                    localized_names: Arc::clone(&items.object_mgr_catalogs.creature),
                }),
                progression: Arc::new(wow_world::session::ProgressionCatalogsLikeCpp {
                    no_reset_talent_cost: wc_bool!(
                        world_configs,
                        "CONFIG_NO_RESET_TALENT_COST",
                        false
                    ),
                    player_xp: Arc::clone(&world.player_xp_table),
                    exploration_base_xp: Arc::clone(&world.exploration_base_xp_store),
                    exploration_xp_rate: world_config_f32(&world_configs, "RATE_XP_EXPLORE", 1.0),
                    min_discovered_scaled_xp_ratio: wc_u32!(
                        world_configs,
                        "CONFIG_MIN_DISCOVERED_SCALED_XP_RATIO",
                        0
                    ),
                }),
                battle_pet_trainer_selection: Arc::clone(&world.battle_pet_selection_store),
                quest_info: Arc::clone(&world.quest_info_store),
                chat_policy: Arc::new(wow_world::session::ChatPolicyCatalogsLikeCpp {
                    addon_channel: world_config_bool(&world_configs, "CONFIG_ADDON_CHANNEL", true),
                    fake_message_preventing: wc_bool!(
                        world_configs,
                        "CONFIG_CHAT_FAKE_MESSAGE_PREVENTING",
                        false
                    ),
                    strict_link_checking_kick: wc_u8!(
                        world_configs,
                        "CONFIG_CHAT_STRICT_LINK_CHECKING_KICK",
                        0
                    ) != 0,
                    level_requirements: ChatLevelRequirementsLikeCpp {
                        channel: wc_u8!(world_configs, "CONFIG_CHAT_CHANNEL_LEVEL_REQ", 1),
                        whisper: wc_u8!(world_configs, "CONFIG_CHAT_WHISPER_LEVEL_REQ", 1),
                        emote: world_config_u8(&world_configs, "CONFIG_CHAT_EMOTE_LEVEL_REQ", 1),
                        say: world_config_u8(&world_configs, "CONFIG_CHAT_SAY_LEVEL_REQ", 1),
                        yell: world_config_u8(&world_configs, "CONFIG_CHAT_YELL_LEVEL_REQ", 1),
                    },
                    listen_ranges: ChatListenRangesLikeCpp {
                        say: world_config_f32(&world_configs, "CONFIG_LISTEN_RANGE_SAY", 25.0),
                        text_emote: wc_f32!(world_configs, "CONFIG_LISTEN_RANGE_TEXTEMOTE", 25.0),
                        yell: world_config_f32(&world_configs, "CONFIG_LISTEN_RANGE_YELL", 300.0),
                    },
                    flood: ChatFloodConfigLikeCpp {
                        message_count: wc_u32!(world_configs, "CONFIG_CHATFLOOD_MESSAGE_COUNT", 10),
                        message_delay_secs: wc_u32!(
                            world_configs,
                            "CONFIG_CHATFLOOD_MESSAGE_DELAY",
                            1
                        ),
                        addon_message_count: wc_u32!(
                            world_configs,
                            "CONFIG_CHATFLOOD_ADDON_MESSAGE_COUNT",
                            100
                        ),
                        addon_message_delay_secs: wc_u32!(
                            world_configs,
                            "CONFIG_CHATFLOOD_ADDON_MESSAGE_DELAY",
                            1
                        ),
                        mute_time_secs: wc_u32!(world_configs, "CONFIG_CHATFLOOD_MUTE_TIME", 10),
                    },
                    party_raid_warnings: wc_bool!(
                        world_configs,
                        "CONFIG_CHAT_PARTY_RAID_WARNINGS",
                        false
                    ),
                }),
                group_invite_policy: Arc::new(wow_world::session::GroupInvitePolicyLikeCpp {
                    allow_gm_group: wc_bool!(world_configs, "CONFIG_ALLOW_GM_GROUP", false),
                    allow_two_side_interaction: wc_bool!(
                        world_configs,
                        "CONFIG_ALLOW_TWO_SIDE_INTERACTION_GROUP",
                        false
                    ),
                    minimum_level: world_config_u32(&world_configs, "CONFIG_PARTY_LEVEL_REQ", 1),
                }),
                trade_policy: Arc::new(trade_policy_like_cpp(&world_configs)),
                support_feature_policy: Arc::new(wow_world::session::SupportFeaturePolicyLikeCpp {
                    support_enabled: wc_bool!(world_configs, "CONFIG_SUPPORT_ENABLED", true),
                    tickets_enabled: wc_bool!(
                        world_configs,
                        "CONFIG_SUPPORT_TICKETS_ENABLED",
                        false
                    ),
                    bugs_enabled: wc_bool!(world_configs, "CONFIG_SUPPORT_BUGS_ENABLED", false),
                    complaints_enabled: wc_bool!(
                        world_configs,
                        "CONFIG_SUPPORT_COMPLAINTS_ENABLED",
                        false
                    ),
                    suggestions_enabled: wc_bool!(
                        world_configs,
                        "CONFIG_SUPPORT_SUGGESTIONS_ENABLED",
                        false
                    ),
                    character_undelete_enabled: wc_bool!(
                        world_configs,
                        "CONFIG_FEATURE_SYSTEM_CHARACTER_UNDELETE_ENABLED",
                        false
                    ),
                    character_undelete_cooldown_secs: wc_u32!(
                        world_configs,
                        "CONFIG_FEATURE_SYSTEM_CHARACTER_UNDELETE_COOLDOWN",
                        2_592_000
                    ),
                    bpay_store_enabled: wc_bool!(
                        world_configs,
                        "CONFIG_FEATURE_SYSTEM_BPAY_STORE_ENABLED",
                        false
                    ),
                    max_characters_per_realm: wc_u32!(
                        world_configs,
                        "CONFIG_CHARACTERS_PER_REALM",
                        60
                    ),
                    declined_names_used: declined_names_used_like_cpp(
                        &world_configs,
                        &core.cfg_categories_store,
                    ),
                }),
                player_regeneration_rates: Arc::new(player_regeneration_rates_like_cpp(
                    &world_configs,
                )),
                bank_bag_slot_prices: Arc::clone(&core.bank_bag_slot_prices_store),
                adventure_map_pois: Arc::clone(&items.adventure_map_poi_store),
                battlemaster_lists: Arc::clone(&items.battlemaster_list_typed_store),
                emotes: Arc::clone(&core.emotes_store),
                emotes_text: Arc::clone(&core.emotes_text_store),
                graveyards: Arc::clone(&graveyard_store),
                lfg_dungeons: Arc::clone(&world.lfg_dungeon_store_like_cpp),
                tact_keys: Arc::clone(&items.tact_key_store),
                hotfixes: Arc::clone(&items.hotfix_blob_cache),
                modules: Arc::clone(&modules),
                id_generators: Arc::new(wow_world::session::SessionIdGeneratorsLikeCpp {
                    player: Arc::clone(&guid_generator),
                    item: Arc::clone(&item_guid_generator),
                    equipment_set: Arc::clone(&equipment_set_guid_generator),
                    void_storage_item: Arc::clone(&void_storage_item_id_generator),
                }),
            }),
            gameobject_template_lifecycle_store: Arc::clone(
                &core.gameobject_template_lifecycle_store,
            ),
            persistence,
            trainer_store: Arc::clone(&world.trainer_data_store),
            instance_lock_mgr: Arc::clone(&instance_lock_mgr),
        },
        inventory: SessionInventoryCapabilitiesLikeCpp {
            currency_types_store: Arc::clone(&core.currency_types_store),
            item_extended_cost_store: Arc::clone(&core.item_extended_cost_store),
            item_store: Arc::clone(&core.item_store),
            item_child_equipment_store: Arc::clone(&core.item_child_equipment_store),
            item_appearance_store: Arc::clone(&items.item_appearance_store),
            item_modified_appearance_store: Arc::clone(&items.item_modified_appearance_store),
            item_search_name_store: Arc::clone(&items.item_search_name_store),
            trinity_string_store: Arc::clone(&items.trinity_string_store),
            heirloom_store: Arc::clone(&items.heirloom_store),
            toy_store: Arc::clone(&items.toy_store),
            combat_ratings_game_table: Arc::clone(&items.combat_ratings_game_table),
            regen_game_tables: crate::session_resources::load_regen_game_tables(&core.data_dir)?,
            shield_block_regular_game_table: Arc::clone(&items.shield_block_regular_game_table),
            transmog_set_item_store: Arc::clone(&items.transmog_set_item_store),
            item_limit_category_store: Arc::clone(&core.item_limit_category_store),
            item_limit_category_condition_store: Arc::clone(
                &core.item_limit_category_condition_store,
            ),
            player_stats: Arc::clone(&items.player_stats),
            item_bonus_db2_store: Arc::clone(&core.item_bonus_db2_store),
            pvp_item_store: Arc::clone(&core.pvp_item_store),
            item_set_store: Arc::clone(&core.item_set_store),
            item_set_spell_store: Arc::clone(&core.item_set_spell_store),
            item_stats_store: Arc::clone(&items.item_stats_store),
            durability_costs_store: Arc::clone(&items.durability_costs_store),
            durability_quality_store: Arc::clone(&items.durability_quality_store),
            item_effect_store: Arc::clone(&items.item_effect_store),
            item_random_suffix_store: Arc::clone(&items.item_random_suffix_store),
            item_random_properties_store: Arc::clone(&items.item_random_properties_store),
            item_spec_override_store: Arc::clone(&items.item_spec_override_store),
            rand_prop_points_store: Arc::clone(&items.rand_prop_points_store),
            item_random_enchantment_template_store: Arc::clone(
                &items.item_random_enchantment_template_store,
            ),
            loot_stores: Arc::clone(&world.loot_stores),
        },
        player: SessionPlayerCatalogCapabilitiesLikeCpp {
            condition_store: Arc::clone(&condition_store),
            player_condition_store: Arc::clone(&items.player_condition_store),
            condition_presence_catalog: Arc::clone(&items.condition_presence_catalog),
            content_tuning_store: Arc::clone(&items.content_tuning_store),
            curve_store: Arc::clone(&skills.curve_store),
            curve_point_store: Arc::clone(&skills.curve_point_store),
            scaling_stat_distribution_store: Arc::clone(&skills.scaling_stat_distribution_store),
            scaling_stat_values_store: Arc::clone(&skills.scaling_stat_values_store),
            disable_mgr: Arc::clone(&world.disable_mgr),
            difficulty_store: Arc::clone(&core.difficulty_store),
            lock_store: Arc::clone(&items.lock_store),
            spell_item_enchantment_store: Arc::clone(&items.spell_item_enchantment_store),
            spell_item_enchantment_condition_store: Arc::clone(
                &items.spell_item_enchantment_condition_store,
            ),
            gem_properties_store: Arc::clone(&items.gem_properties_store),
            skill_store: Arc::clone(&skills.skill_store),
            trait_definition_store: Arc::clone(&skills.trait_definition_store),
            trait_tree_skill_line_index: Arc::clone(&skills.trait_tree_skill_line_index),
            skill_line_store: Arc::clone(&skills.skill_line_store),
            skill_tiers_store: Arc::clone(&skills.skill_tiers_store),
            talent_store: Arc::clone(&skills.talent_store),
            num_talents_at_level_store: Arc::clone(&skills.num_talents_at_level_store),
            chr_races_store: Arc::clone(&skills.chr_races_store),
            chr_classes_store: Arc::clone(&skills.chr_classes_store),
            shapeshift_display_links_absent: skills.shapeshift_display_links_absent,
            power_type_store: Arc::clone(&skills.power_type_store),
            character_creation_catalogs: Arc::new(
                wow_world::session::CharacterCreationCatalogsLikeCpp {
                    loadouts: items.character_loadout_store,
                    loadout_items: items.character_loadout_item_store,
                    items: Arc::clone(&core.item_store),
                    item_stats: Arc::clone(&items.item_stats_store),
                    modified_appearances: Arc::clone(&items.item_modified_appearance_store),
                    appearances: Arc::clone(&items.item_appearance_store),
                },
            ),
        },
        spells: SessionSpellCatalogCapabilitiesLikeCpp {
            spell_chain_store: Arc::clone(&items.spell_chain_store),
            spell_store: Arc::clone(&spell_store),
            serverside_spell_store: Arc::clone(&items.serverside_spell_store),
            spell_acquisition_catalog: Arc::clone(&items.spell_acquisition_catalog),
            spell_acquisition_safe_cast_spell_ids: Arc::clone(
                &spell_acquisition_safe_cast_spell_ids,
            ),
            spell_acquisition_valid_craft_spell_ids: Arc::clone(
                &spell_acquisition_valid_craft_spell_ids,
            ),
            spell_script_exact_spell_ids: Arc::clone(&spell_script_exact_spell_ids),
            spell_script_all_rank_root_spell_ids: Arc::clone(&spell_script_all_rank_root_spell_ids),
            legacy_spell_script_spell_ids: Arc::clone(&legacy_spell_script_spell_ids),
            spell_linked_rejected_trigger_spell_ids: Arc::clone(
                &spell_linked_rejected_trigger_spell_ids,
            ),
            spell_levels_store: Arc::clone(&skills.spell_levels_store),
            spell_category_store: Arc::clone(&skills.spell_category_store),
            spell_class_options_store: Arc::clone(&skills.spell_class_options_store),
            spell_label_store: Arc::clone(&skills.spell_label_store),
            npc_spell_click_store: Arc::clone(&npc_spell_click_store),
            spell_aura_options_store: Arc::clone(&skills.spell_aura_options_store),
            spell_aura_restrictions_store: Arc::clone(&skills.spell_aura_restrictions_store),
            spell_target_restrictions_store: Arc::clone(&skills.spell_target_restrictions_store),
            spell_equipped_items_store: Arc::clone(&skills.spell_equipped_items_store),
            spell_misc_store: Arc::clone(&skills.spell_misc_store),
            spell_group_store: Arc::clone(&spell_group_store),
            spell_group_stack_rule_store: Arc::clone(&spell_group_stack_rule_store),
            spell_linked_store: Arc::clone(&spell_linked_store),
            spell_pet_aura_store: Arc::clone(&spell_pet_aura_store),
            spell_area_store: Arc::clone(&world.spell_area_store),
            spell_script_names_store: Arc::clone(&world.spell_script_names_store),
            spell_custom_attribute_store: Arc::clone(&items.spell_custom_attribute_store),
            spell_learn_skill_store: Arc::clone(&items.spell_learn_skill_store),
            spell_learn_spell_store: Arc::clone(&items.spell_learn_spell_store),
            spell_proc_store: Arc::clone(&spell_proc_store),
            spell_required_store: Arc::clone(&spell_required_store),
            spell_threat_store: Arc::clone(&spell_threat_store),
            spell_duration_store: Arc::clone(&skills.spell_duration_store),
            spell_radius_store: Arc::clone(&items.spell_radius_store),
            summon_properties_store: Arc::clone(&items.summon_properties_store),
            spell_range_store: Arc::clone(&items.spell_range_store),
            spell_target_position_store: Arc::clone(&spell_target_position_store),
            movie_store: Arc::clone(&core.movie_store),
            script_name_interner: Arc::clone(&items.script_name_interner),
        },
        world: SessionWorldCatalogCapabilitiesLikeCpp {
            area_table_store: Arc::clone(&core.area_table_store),
            scene_template_store: Arc::clone(&core.scene_template_store),
            scene_script_package_store: Arc::clone(&items.scene_script_package_store),
            broadcast_text_store: Arc::clone(&core.broadcast_text_store),
            broadcast_text_locale_store: Arc::clone(&core.broadcast_text_locale_store),
            liquid_type_store: Arc::clone(&core.liquid_type_store),
            fishing_base_skill_store: Arc::clone(&core.fishing_base_skill_store),
            chr_specialization_store: Arc::clone(&core.chr_specialization_store),
            map_store: Arc::clone(&core.map_store),
            dungeon_encounter_store: Arc::clone(&core.dungeon_encounter_store),
            world_safe_loc_store: Arc::clone(&core.world_safe_loc_store),
            graveyards: Arc::clone(&graveyard_store),
            map_difficulty_store: Arc::clone(&skills.map_difficulty_store),
            map_difficulty_x_condition_store: Arc::clone(&skills.map_difficulty_x_condition_store),
            access_requirement_store: Arc::clone(&world.access_requirement_store),
            lfg_dungeons_store: Arc::clone(&skills.lfg_dungeons_store),
            creature_template_lifecycle_store: Arc::clone(&core.creature_template_lifecycle_store),
            creature_template_mount_store: Arc::clone(&core.creature_template_mount_store),
            creature_display_info_store: Arc::clone(&core.creature_display_info_store),
            creature_display_info_extra_store: Arc::clone(&core.creature_display_info_extra_store),
            gameobject_display_info_store: Arc::clone(&core.gameobject_display_info_store),
            creature_model_info_store: Arc::clone(&core.creature_model_info_store),
            creature_model_data_store: Arc::clone(&core.creature_model_data_store),
            mount_store: Arc::clone(&items.mount_store),
            mount_definition_store: Arc::clone(&items.mount_definition_store),
            mount_capability_store: Arc::clone(&items.mount_capability_store),
            mount_type_x_capability_store: Arc::clone(&items.mount_type_x_capability_store),
            mount_x_display_store: Arc::clone(&items.mount_x_display_store),
            spell_shapeshift_form_store: Arc::clone(&skills.spell_shapeshift_form_store),
            vehicle_store: Arc::clone(&core.vehicle_store),
            vehicle_seat_store: Arc::clone(&core.vehicle_seat_store),
            vehicle_accessory_store: Arc::clone(&core.vehicle_accessory_store),
            terrain_swap_store: Arc::clone(&core.terrain_swap_store),
            phase_store: Arc::clone(&core.phase_store),
            phase_group_store: Arc::clone(&core.phase_group_store),
            player_area_phases: session_resources::player_area_phases_like_cpp(
                core.phase_info_store,
                Arc::clone(&items.canonical_spawn_metadata),
            ),
            taxi_network_catalog: Arc::clone(&items.taxi_network_catalog),
            cinematic_sequences_store: Arc::clone(&items.cinematic_sequences_store),
        },
        progression: SessionProgressionCapabilitiesLikeCpp {
            quest_xp_store: Arc::clone(&world.quest_xp_store),
            quest_money_reward_store: Arc::clone(&world.quest_money_reward_store),
            quest_store: Arc::clone(&world.quest_store),
            quest_pool_store: Arc::clone(&world.quest_pool_store),
            char_titles_store: Arc::clone(&items.char_titles_typed_store),
            quest_v2_store: Arc::clone(&world.quest_v2_store),
            quest_info_store: Arc::clone(&world.quest_info_store),
            quest_package_item_store: Arc::clone(&world.quest_package_item_store),
            quest_faction_reward_store: Arc::clone(&world.quest_faction_reward_store),
            progression_faction_store: Arc::clone(&world.progression_faction_store),
            faction_template_store: Arc::clone(&world.faction_template_store),
            friendship_rep_reaction_store: Arc::clone(&world.friendship_rep_reaction_store),
            paragon_reputation_store: Arc::clone(&world.paragon_reputation_store),
            reputation_reward_rate_store: Arc::clone(&world.reputation_reward_rate_store),
            creature_onkill_reputation_store: Arc::clone(&world.creature_onkill_reputation_store),
            reputation_spillover_template_store: Arc::clone(
                &world.reputation_spillover_template_store,
            ),
            min_quest_scaled_xp_ratio: wc_u32!(
                world_configs,
                "CONFIG_MIN_QUEST_SCALED_XP_RATIO",
                0
            ),
            max_player_level_config: wc_u32!(world_configs, "CONFIG_MAX_PLAYER_LEVEL", 80),
            max_primary_trade_skills: max_primary_trade_skills_like_cpp(&world_configs),
            is_pvp_realm: is_pvp_realm_type_like_cpp(wc_u32!(
                world_configs,
                "CONFIG_GAME_TYPE",
                u32::from(REALM_TYPE_NORMAL_LIKE_CPP)
            )),
            is_ffa_pvp_realm: is_ffa_pvp_realm_type_like_cpp(wc_u32!(
                world_configs,
                "CONFIG_GAME_TYPE",
                u32::from(REALM_TYPE_NORMAL_LIKE_CPP)
            )),
            max_recruit_a_friend_bonus_player_level: wc_u32!(
                world_configs,
                "CONFIG_MAX_RECRUIT_A_FRIEND_BONUS_PLAYER_LEVEL",
                85
            ),
            max_recruit_a_friend_bonus_player_level_difference: wc_u32!(
                world_configs,
                "CONFIG_MAX_RECRUIT_A_FRIEND_BONUS_PLAYER_LEVEL_DIFFERENCE",
                4
            ),
        },
        runtime: SessionRuntimePolicyCapabilitiesLikeCpp {
            player_registry: Arc::clone(&player_registry),
            game_event_quest_complete_tx,
            group_registry: Arc::clone(&group_registry),
            pending_invites: Arc::clone(&pending_invites),
            guild_registry: Arc::clone(&guild_registry),
            channel_registry: Arc::clone(&channel_registry),
            persistence: runtime_persistence,
            criteria_tree_catalog: Arc::clone(&criteria_tree_catalog),
            auction_house: Arc::clone(&auction_house),
            loot_drop_rates: loot_drop_rates_like_cpp(&world_configs),
            reputation_rates: reputation_rates_like_cpp(&world_configs),
            repair_cost_rate: repair_cost_rate_like_cpp(&world_configs),
            durability_loss_on_death_rate: durability_loss_on_death_rate_like_cpp(&world_configs),
            death_policy: death_policy_like_cpp(&world_configs),
            group_visibility_mode: world_configs
                .get_int("CONFIG_GROUP_VISIBILITY")
                .map(|v| v as i32)
                .unwrap_or(1),
            stats_limits: stats_limits_like_cpp(&world_configs),
            reset_schedule: reset_schedule_like_cpp(&world_configs),
            offhand_check_at_spell_unlearn: wc_bool!(
                world_configs,
                "CONFIG_OFFHAND_CHECK_AT_SPELL_UNLEARN",
                true
            ),
            allow_two_side_interaction_auction: wc_bool!(
                world_configs,
                "CONFIG_ALLOW_TWO_SIDE_INTERACTION_AUCTION",
                true
            ),
            vmap_indoor_check: world_config_bool(&world_configs, "CONFIG_VMAP_INDOOR_CHECK", false),
            cast_unstuck_enabled: world_config_bool(&world_configs, "CONFIG_CAST_UNSTUCK", true),
            quest_low_level_hide_diff: wc_u32!(
                world_configs,
                "CONFIG_QUEST_LOW_LEVEL_HIDE_DIFF",
                4
            ),
            quest_high_level_hide_diff: wc_u32!(
                world_configs,
                "CONFIG_QUEST_HIGH_LEVEL_HIDE_DIFF",
                7
            ),
            quest_ignore_auto_complete: wc_bool!(
                world_configs,
                "CONFIG_QUEST_IGNORE_AUTO_COMPLETE",
                false
            ),
            quest_ignore_raid: world_config_bool(&world_configs, "CONFIG_QUEST_IGNORE_RAID", false),
            quest_enable_quest_tracker: wc_bool!(
                world_configs,
                "CONFIG_QUEST_ENABLE_QUEST_TRACKER",
                false
            ),
            quest_status_keep_abandoned: quest_status_keep_abandoned_like_cpp(&world_configs),
            enable_ae_loot: world_config_bool(&world_configs, "CONFIG_ENABLE_AE_LOOT", false),
            server_expansion: world_config_u8(&world_configs, "CONFIG_EXPANSION", 2),
            instance_ignore_raid: wc_bool!(world_configs, "CONFIG_INSTANCE_IGNORE_RAID", false),
            instance_ignore_level: wc_bool!(world_configs, "CONFIG_INSTANCE_IGNORE_LEVEL", false),
            max_instances_per_hour: wc_u32!(world_configs, "CONFIG_MAX_INSTANCES_PER_HOUR", 5),
            packet_spoof_config: PacketSpoofConfigLikeCpp {
                policy: world_config_u32(&world_configs, "CONFIG_PACKET_SPOOF_POLICY", 1),
                ban_mode: world_config_u32(&world_configs, "CONFIG_PACKET_SPOOF_BANMODE", 0),
                ban_duration_secs: wc_u32!(
                    world_configs,
                    "CONFIG_PACKET_SPOOF_BANDURATION",
                    86_400
                ),
            },
            player_save_interval_ms: wc_u32!(world_configs, "CONFIG_INTERVAL_SAVE", 15 * 60 * 1000),
        },
        realm: SessionRealmCapabilitiesLikeCpp {
            realm_id,
            realm_region: world.active_realm.id.region,
            realm_battlegroup: world.active_realm.id.site,
            realm_names: world.realm_names,
            realm_external_address: world.realm_external_address,
            realm_local_address: world.realm_local_address,
        },
    };
    let session_resources = Arc::new(session_resources);
    // Create SessionManager for ConnectTo flow
    let session_mgr = Arc::new(SessionManager::new());
    // Network configuration
    let bind_ip = wow_config::get_string_default("BindIP", "0.0.0.0");
    let world_port = world_config_u16(&world_configs, "CONFIG_PORT_WORLD", 8085);
    let instance_port = world_config_u16(&world_configs, "CONFIG_PORT_INSTANCE", 8086);
    let max_expansion = world_config_u8(&world_configs, "CONFIG_EXPANSION", 2);
    let mmap_runtime_config =
        mmap_runtime_config_like_cpp(&world_configs, world.mmap_disabled_map_ids);
    let mmap_status = if mmap_runtime_config.enabled {
        "enabled"
    } else {
        "disabled"
    };
    info!(
        "WORLD: MMap pathfinding: {mmap_status}, data directory: {}/mmaps",
        mmap_runtime_config.data_dir
    );
    let mmap_pathfinder = mmap_runtime_config.enabled.then(|| {
        Arc::new(
            WorldMMapPathfinderWorkerLikeCpp::spawn_with_parent_map_data_like_cpp(
                &mmap_runtime_config.data_dir,
                core.map_store.parent_child_map_data_like_cpp(),
            ),
        )
    });
    let realm_addr: SocketAddr = format!("{bind_ip}:{world_port}")
        .parse()
        .context("Invalid bind address")?;
    let instance_addr: SocketAddr = format!("{bind_ip}:{instance_port}")
        .parse()
        .context("Invalid instance bind address")?;
    info!("Starting realm listener on {realm_addr}");
    info!("Starting instance listener on {instance_addr}");
    let mut creature_aggro_config = creature_aggro_config_like_cpp(&world_configs);
    creature_aggro_config.expected_stat_store =
        wow_data::ExpectedStatStore::load(&core.data_dir, &core.locale)
            .ok()
            .map(Arc::new);
    creature_aggro_config.faction_template_store = Some(Arc::clone(&world.faction_template_store));
    creature_aggro_config.faction_store = Some(Arc::clone(&world.progression_faction_store));
    creature_aggro_config.map_store = Some(Arc::clone(&core.map_store));
    creature_aggro_config.disable_mgr = Some(Arc::clone(&world.disable_mgr));
    creature_aggro_config.spell_misc_store = Some(Arc::clone(&skills.spell_misc_store));
    creature_aggro_config.spell_range_store = Some(Arc::clone(&items.spell_range_store));
    creature_aggro_config.spell_duration_store = Some(Arc::clone(&skills.spell_duration_store));
    creature_aggro_config.spell_cooldowns_store = Some(Arc::clone(&skills.spell_cooldowns_store));
    creature_aggro_config.spell_category_store = Some(Arc::clone(&skills.spell_category_store));
    creature_aggro_config.spell_x_spell_visual_store =
        Some(Arc::clone(&world.spell_x_spell_visual_store));
    creature_aggro_config.spell_target_restrictions_store =
        Some(Arc::clone(&skills.spell_target_restrictions_store));
    creature_aggro_config.spell_casting_requirements_store =
        Some(Arc::clone(&skills.spell_casting_requirements_store));
    creature_aggro_config.spell_aura_restrictions_store =
        Some(Arc::clone(&skills.spell_aura_restrictions_store));
    creature_aggro_config.spell_store = Some(Arc::clone(&spell_store));
    creature_aggro_config.spell_threat_store = Some(Arc::clone(&spell_threat_store));
    creature_aggro_config.spell_chain_store = Some(Arc::clone(&items.spell_chain_store));
    creature_aggro_config.spell_linked_store = Some(Arc::clone(&spell_linked_store));
    creature_aggro_config.spell_condition_store = Some(Arc::clone(&condition_store));
    creature_aggro_config.spell_script_names_store =
        Some(Arc::clone(&world.spell_script_names_store));
    creature_aggro_config.spell_script_exact_spell_ids_like_cpp =
        Some(Arc::clone(&spell_script_exact_spell_ids));
    creature_aggro_config.spell_script_all_rank_root_spell_ids_like_cpp =
        Some(Arc::clone(&spell_script_all_rank_root_spell_ids));
    creature_aggro_config.legacy_spell_script_spell_ids_like_cpp =
        Some(Arc::clone(&legacy_spell_script_spell_ids));
    creature_aggro_config.spell_linked_rejected_trigger_spell_ids_like_cpp =
        Some(Arc::clone(&spell_linked_rejected_trigger_spell_ids));
    creature_aggro_config.spell_custom_attribute_store =
        Some(Arc::clone(&items.spell_custom_attribute_store));
    creature_aggro_config.difficulty_store = Some(Arc::clone(&core.difficulty_store));
    creature_aggro_config.creature_template_lifecycle_store =
        Some(Arc::clone(&core.creature_template_lifecycle_store));
    creature_aggro_config.chr_races_store = Some(Arc::clone(&skills.chr_races_store));
    creature_aggro_config.area_table_store = Some(Arc::clone(&core.area_table_store));
    creature_aggro_config.spell_shapeshift_form_store =
        Some(Arc::clone(&skills.spell_shapeshift_form_store));
    creature_aggro_config.power_type_store = Some(Arc::clone(&skills.power_type_store));
    creature_aggro_config.spell_levels_store = Some(Arc::clone(&skills.spell_levels_store));
    creature_aggro_config.spell_class_options_store =
        Some(Arc::clone(&skills.spell_class_options_store));
    creature_aggro_config.item_store = Some(Arc::clone(&core.item_store));
    creature_aggro_config.item_modified_appearance_store =
        Some(Arc::clone(&items.item_modified_appearance_store));
    creature_aggro_config.item_appearance_store = Some(Arc::clone(&items.item_appearance_store));
    creature_aggro_config.spell_radius_store = Some(Arc::clone(&items.spell_radius_store));
    let startup_runtime_helpers::WorldListenersStartupLikeCpp {
        realm_handle,
        instance_handle,
        realm_network_abort_handle,
        instance_network_abort_handle,
    } = startup_runtime_helpers::spawn_and_bind_world_listeners_like_cpp(
        realm_addr,
        instance_addr,
        instance_port,
        max_expansion,
        realm_id,
        &login_db,
        &account_lookup,
        world_listener_policy,
        &session_resources,
        &session_mgr,
        &live_terrain,
        &canonical_map_manager,
        &items.canonical_spawn_metadata,
        &active_session_registry,
        &world_runtime_state,
        &battle_pet_account_registry,
        &mmap_runtime_config,
        &mmap_pathfinder,
        &creature_aggro_config,
    )
    .await?;
    let map_update_interval_ms = world_config_u32(&world_configs, "CONFIG_INTERVAL_MAPUPDATE", 10)
        .max(wow_map::MIN_MAP_UPDATE_DELAY_MS);
    // #1263 F6-8D3b-2/F6-8E: the canonical map loop is the only creature
    // runtime; the retired owner keys only warn.
    warn_retired_creature_tick_owner_keys_like_cpp();
    let respawn_condition_interval_ms = wc_u32!(
        world_configs,
        "CONFIG_RESPAWN_MINCHECKINTERVALMS",
        DEFAULT_RESPAWN_MIN_CHECK_INTERVAL_MS
    )
    .max(1);
    let respawn_db_mutation_order = Arc::new(Mutex::new(()));
    let respawn_db_producer_stop = Arc::new(AtomicBool::new(false));
    let (respawn_db_writer_tx, respawn_db_writer_handle) =
        spawn_respawn_db_writer_like_cpp(Arc::clone(&items.respawn_persistence));
    let world_module_hooks = world_module_hooks.with_realm_announcer_like_cpp(
        &player_registry,
        &world.active_realm.id,
        realm_id,
    );
    let map_update_handle = spawn_canonical_map_update_loop(
        Arc::clone(&canonical_map_manager),
        map_update_interval_ms,
        respawn_condition_interval_ms,
        Arc::clone(&items.canonical_spawn_metadata),
        Arc::clone(&condition_store),
        Arc::clone(&core.map_store),
        Arc::clone(&items.game_event_persistence),
        respawn_db_writer_tx.clone(),
        Arc::clone(&respawn_db_mutation_order),
        Arc::clone(&respawn_db_producer_stop),
        loaded_grid_creature_respawn_caches.clone(),
        Arc::clone(&skills.area_trigger_template_store),
        game_event_scheduler,
        Arc::clone(&player_registry),
        CanonicalMapLifecycleOwnersLikeCpp::new(
            Arc::clone(&instance_lock_mgr),
            Arc::clone(&group_registry),
            realm_id,
        ),
        Arc::clone(&active_session_registry),
        Arc::clone(&items.battlemaster_list_typed_store),
        Arc::clone(&items.world_state_mgr),
        Some(
            CanonicalCreatureRuntimeLikeCpp::new_like_cpp(
                items.waypoint_paths.clone(),
                mmap_runtime_config.clone(),
                mmap_pathfinder.clone(),
                creature_aggro_config.clone(),
                Some(Arc::clone(&group_registry)),
                Some(Arc::clone(&live_terrain)),
            )
            .with_creature_texts_like_cpp(
                CanonicalCreatureRuntimeLikeCpp::load_creature_texts_like_cpp(
                    &world_db,
                    &core.data_dir,
                    &core.locale,
                    Arc::clone(&core.broadcast_text_store),
                    Arc::clone(&core.broadcast_text_locale_store),
                    &core.emotes_store,
                    world_config_f32(&world_configs, "ListenRange.Say", 25.0),
                    world_config_f32(&world_configs, "ListenRange.Yell", 300.0),
                    world_config_f32(&world_configs, "ListenRange.TextEmote", 25.0),
                    u32::from(realm_id),
                    Arc::clone(&spell_store),
                    Arc::clone(&items.creature_equipment_store),
                    Some(Arc::clone(&criteria_tree_catalog)),
                    Arc::clone(&core.phase_store),
                    Arc::clone(&core.phase_group_store),
                    items.waypoint_paths.paths_arc_like_cpp(),
                    &loaded_grid_creature_respawn_caches,
                    Arc::clone(&items.canonical_spawn_metadata),
                    Arc::clone(&core.scene_template_store),
                    Arc::clone(&items.scene_script_package_store),
                    &core.gameobject_template_store,
                    Arc::clone(&core.map_store),
                    Arc::clone(&core.area_table_store),
                    Arc::clone(&world.quest_store),
                    Arc::clone(&core.item_store),
                    Arc::clone(&items.item_stats_store),
                    Arc::clone(&items.taxi_network_catalog),
                    Arc::clone(&world.spell_x_spell_visual_store),
                    Arc::clone(&core.difficulty_store),
                    Arc::clone(&skills.spell_duration_store),
                    Arc::clone(&condition_store),
                    Arc::clone(&items.player_condition_store),
                    Arc::clone(&world.progression_faction_store),
                    Arc::clone(&battle_pet_account_registry),
                    wc_u32!(world_configs, "CONFIG_EXPANSION", 2).min(u32::from(u8::MAX)) as u8,
                    wow_world::session::BossEncounterPostLifecycleConfigLikeCpp {
                        encounter_lock: Some(wow_world::session::BossEncounterLockContextLikeCpp {
                            instance_lock_mgr: Arc::clone(&instance_lock_mgr),
                            dungeon_encounter_store: Arc::clone(&core.dungeon_encounter_store),
                            map_store: Arc::clone(&core.map_store),
                            map_difficulty_store: Arc::clone(&skills.map_difficulty_store),
                            difficulty_store: Arc::clone(&core.difficulty_store),
                        }),
                        lfg: Some(wow_world::session::BossEncounterLfgContextLikeCpp {
                            lfg_dungeon_store: Arc::clone(&world.lfg_dungeon_store_like_cpp),
                            quest_store: Arc::clone(&world.quest_store),
                            quest_money_reward_store: Some(Arc::clone(
                                &world.quest_money_reward_store,
                            )),
                            quest_xp_store: Some(Arc::clone(&world.quest_xp_store)),
                            max_player_level: wc_u32!(world_configs, "CONFIG_MAX_PLAYER_LEVEL", 80)
                                .min(u32::from(u8::MAX))
                                as u8,
                            lfg_manager_override: None,
                        }),
                        guild_registry: Some(Arc::clone(&guild_registry)),
                        arena_persistence: Some(boss_arena_persistence),
                    },
                )
                .await,
                Some(Arc::clone(&instance_lock_persistence_port)),
            ),
        ),
        world_module_hooks.clone(),
    );
    let ready_check_tick_handle = spawn_group_ready_check_tick_loop(
        Arc::clone(&group_registry),
        Arc::clone(&player_registry),
        map_update_interval_ms,
    );
    let db_keepalive_handle = spawn_db_keepalive_loop_like_cpp(
        Arc::clone(&char_db),
        Arc::clone(&login_db),
        Arc::clone(&world_db),
        db_keepalive_interval_minutes_like_cpp(&world_configs),
    );
    wow_world_core::account_mute_registry::install_global_account_moderation_port_like_cpp(Some(
        Arc::new(
            wow_database::MariaDbAccountModerationPersistenceAdapterLikeCpp::new(
                Arc::clone(&login_db),
                Arc::clone(&char_db),
            ),
        ),
    ));
    let mail_auction_expiry_handle =
        startup_runtime_helpers::spawn_mail_and_maintenance_loop_like_cpp(
            &world_configs,
            &char_db,
            &canonical_map_manager,
            &player_mail_persistence_port,
            &auction_house,
            &player_registry,
            &guild_registry,
            periodic_calendar_registry,
            periodic_calendar_port,
            &map_corpse_persistence_port,
            &channel_registry,
            &channel_persistence_port,
        );
    let startup_script_summary = wow_script::lifecycle::on_startup_like_cpp();
    world_module_hooks.startup_like_cpp(&worldserver_full_version_like_cpp(), u32::from(realm_id));
    info!(
        callbacks = startup_script_summary.callbacks,
        "Ran ScriptMgr::OnStartup-style lifecycle hooks"
    );
    shutdown::supervise_and_shutdown_like_cpp(shutdown::ShutdownSupervisionHandlesLikeCpp {
        world_runtime_state,
        login_db,
        char_db,
        realm_id,
        world_module_hooks,
        realm_list_update_handle,
        item_guid_allocator_advisory_lock,
        battle_pet_account_registry,
        active_session_registry,
        game_event_quest_complete_handle,
        realm_handle,
        instance_handle,
        realm_network_abort_handle,
        instance_network_abort_handle,
        respawn_db_producer_stop,
        respawn_db_writer_tx,
        respawn_db_writer_handle,
        map_update_handle,
        ready_check_tick_handle,
        db_keepalive_handle,
        mail_auction_expiry_handle,
    })
    .await
}
