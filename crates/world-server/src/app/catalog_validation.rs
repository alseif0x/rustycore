use super::super::*;

pub(super) async fn load_and_validate_npc_vendor_and_aux_like_cpp(
    world_db: &Arc<WorldDatabase>,
    char_db: &Arc<CharacterDatabase>,
    gameplay_rule_catalog_persistence: &wow_database::MariaDbGameplayRuleCatalogPersistenceAdapterLikeCpp,
    gameobject_template_lifecycle_store: &Arc<wow_data::GameObjectTemplateLifecycleStoreLikeCpp>,
    loot_stores: &Arc<LootStores>,
) -> Result<()> {
    let gameobject_for_quest_store = Arc::new(
        wow_data::GameObjectForQuestStoreLikeCpp::from_templates_like_cpp(
            gameobject_template_lifecycle_store.as_ref(),
            |loot_id| {
                loot_stores
                    .get(&LootStoreKind::Gameobject)
                    .is_some_and(|store| {
                        store.have_quest_loot_for_like_cpp(loot_id, loot_stores.as_ref())
                    })
            },
        ),
    );
    info!(
        "Loaded {} C++ GameObjects for quests",
        gameobject_for_quest_store.len()
    );
    let reserved_name_persistence =
        wow_database::MariaDbReservedNameCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &char_db,
        ));
    let reserved_name_store = Arc::new(
        catalogs::reserved_name::load_reserved_name_catalog_like_cpp(&reserved_name_persistence)
            .await
            .context("Failed to load C++ reserved player names")?,
    );
    info!(
        "Loaded {} C++ reserved player names ({} unique)",
        reserved_name_store.loaded_rows_like_cpp(),
        reserved_name_store.len()
    );
    let game_tele_persistence =
        wow_database::MariaDbGameTeleCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
    let game_tele_outcome =
        catalogs::game_tele::load_game_tele_catalog_like_cpp(&game_tele_persistence)
            .await
            .context("Failed to load C++ game teleport locations")?;
    for (id, name) in &game_tele_outcome.report.skipped_invalid_coordinates {
        tracing::error!(
            "Wrong position for id {} (name: {}) in `game_tele` table, ignoring.",
            id,
            name
        );
    }
    let game_tele_store = Arc::new(game_tele_outcome.store);
    info!(
        "Loaded {} C++ GameTeleports ({} unique ids)",
        game_tele_outcome.report.loaded_rows,
        game_tele_store.len()
    );
    let npc_vendor_outcome =
        catalogs::gameplay_rule::load_npc_vendor_store_like_cpp(gameplay_rule_catalog_persistence)
            .await
            .context("Failed to load C++ NPC vendor item cache")?;
    for (entry, item) in &npc_vendor_outcome
        .report
        .skipped_item_maxcount_without_incrtime
    {
        tracing::error!(
            "Table `(game_event_)npc_vendor` has `maxcount` set for item {} of vendor (Entry: {}) but `incrtime`=0, ignoring",
            item,
            entry
        );
    }
    for (entry, item) in &npc_vendor_outcome
        .report
        .skipped_item_incrtime_without_maxcount
    {
        tracing::error!(
            "Table `(game_event_)npc_vendor` has `maxcount`=0 for item {} of vendor (Entry: {}) but `incrtime`<>0, ignoring",
            item,
            entry
        );
    }
    for (entry, item) in &npc_vendor_outcome.report.skipped_currency_without_maxcount {
        tracing::error!(
            "Table `(game_event_)npc_vendor` has currency item {} with missing maxcount for vendor ({}), ignoring",
            item,
            entry
        );
    }
    for (entry, item, extended_cost, vendor_type) in &npc_vendor_outcome.report.skipped_duplicates {
        tracing::error!(
            "Table `npc_vendor` has duplicate items {} (with extended cost {}, type {}) for vendor (Entry: {}), ignoring",
            item,
            extended_cost,
            vendor_type,
            entry
        );
    }
    for (entry, reference_entry) in &npc_vendor_outcome.report.skipped_reference_cycles {
        tracing::error!(
            "Table `npc_vendor` has cyclic reference vendor {} while loading vendor {}, ignoring nested reference",
            reference_entry,
            entry
        );
    }
    let npc_vendor_store = Arc::new(npc_vendor_outcome.store);
    info!(
        "Loaded {} C++ vendor items across {} NPC vendors ({} reference rows expanded)",
        npc_vendor_outcome.report.loaded_items,
        npc_vendor_store.len(),
        npc_vendor_outcome.report.reference_rows_seen
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn load_trainer_catalog_phase_like_cpp(
    world_db: &Arc<WorldDatabase>,
    spell_store: &wow_data::SpellStore,
    serverside_spell_store: &Arc<wow_data::ServersideSpellStoreLikeCpp>,
    difficulty_store: &Arc<wow_data::DifficultyStore>,
    skill_line_store: &Arc<wow_data::SkillLineStore>,
    creature_template_store: &Arc<wow_data::WorldIdStore>,
    gossip_store: &wow_data::GossipStore,
) -> Result<Arc<wow_data::TrainerStoreLikeCpp>> {
    let trainer_catalog_persistence =
        wow_database::MariaDbTrainerCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
    let trainer_data_outcome = catalogs::trainer::load_trainer_catalog_like_cpp(
        &trainer_catalog_persistence,
        |spell_id| {
            spell_store.contains_spell_info_difficulty_none_like_cpp(
                serverside_spell_store.as_ref(),
                difficulty_store.as_ref(),
                spell_id,
            )
        },
        |skill_line_id| skill_line_store.contains_effective_record_like_cpp(skill_line_id),
        |creature_id| creature_template_store.contains(creature_id),
        |menu_id, option_id| {
            gossip_store
                .menu_items_for_id(menu_id)
                .is_some_and(|items| items.iter().any(|item| item.order_index == option_id))
        },
    )
    .await
    .context("Failed to load C++ trainer cache")?;
    for diagnostic in &trainer_data_outcome
        .report
        .diagnostics_in_load_order_like_cpp
    {
        match diagnostic {
            wow_data::TrainerLoadDiagnosticLikeCpp::TrainerSpellMissingSpell {
                trainer_id,
                spell_id,
            } => tracing::error!(
                "Table `trainer_spell` references non-existing spell (SpellId: {}) for TrainerId {}, ignoring",
                spell_id,
                trainer_id
            ),
            wow_data::TrainerLoadDiagnosticLikeCpp::TrainerSpellMissingSkillLine {
                trainer_id,
                spell_id,
                skill_line_id,
            } => tracing::error!(
                "Table `trainer_spell` references non-existing skill (ReqSkillLine: {}) for TrainerId {} and SpellId {}, ignoring",
                skill_line_id,
                trainer_id,
                spell_id
            ),
            wow_data::TrainerLoadDiagnosticLikeCpp::TrainerSpellMissingRequiredSpell {
                trainer_id,
                spell_id,
                required_index,
                required_spell_id,
            } => tracing::error!(
                "Table `trainer_spell` references non-existing spell (ReqAbility{}: {}) for TrainerId {} and SpellId {}, ignoring",
                required_index,
                required_spell_id,
                trainer_id,
                spell_id
            ),
            wow_data::TrainerLoadDiagnosticLikeCpp::TrainerSpellMissingTrainer {
                trainer_id,
                spell_id,
            } => tracing::error!(
                "Table `trainer_spell` references non-existing trainer (TrainerId: {}) for SpellId {}, ignoring",
                trainer_id,
                spell_id
            ),
            wow_data::TrainerLoadDiagnosticLikeCpp::TrainerLocaleMissingTrainer {
                trainer_id,
                locale,
            } => tracing::error!(
                "Table `trainer_locale` references non-existing trainer (TrainerId: {}) for locale {}, ignoring",
                trainer_id,
                locale
            ),
            wow_data::TrainerLoadDiagnosticLikeCpp::CreatureTrainerMissingCreatureTemplate {
                creature_id,
            } => tracing::error!(
                "Table `creature_trainer` references non-existing creature template (CreatureID: {}), ignoring",
                creature_id
            ),
            wow_data::TrainerLoadDiagnosticLikeCpp::CreatureTrainerMissingTrainer {
                creature_id,
                trainer_id,
                menu_id,
                option_id,
            } => tracing::error!(
                "Table `creature_trainer` references non-existing trainer (TrainerID: {}) for CreatureID {} MenuID {} OptionID {}, ignoring",
                trainer_id,
                creature_id,
                menu_id,
                option_id
            ),
            wow_data::TrainerLoadDiagnosticLikeCpp::CreatureTrainerMissingGossipOption {
                creature_id,
                trainer_id,
                menu_id,
                option_id,
            } => tracing::error!(
                "Table `creature_trainer` references non-existing gossip menu option (MenuID {} OptionID {}) for CreatureID {} and TrainerID {}, ignoring",
                menu_id,
                option_id,
                creature_id,
                trainer_id
            ),
        }
    }
    let trainer_data_store = Arc::new(trainer_data_outcome.store);
    info!(
        "Loaded {} C++ Trainers with {} trainer spells and {} creature trainer bindings",
        trainer_data_store.len(),
        trainer_data_store.spell_count_like_cpp(),
        trainer_data_store.creature_trainer_count_like_cpp()
    );
    Ok(trainer_data_store)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn load_and_validate_faction_change_like_cpp(
    gameplay_rule_catalog_persistence: &wow_database::MariaDbGameplayRuleCatalogPersistenceAdapterLikeCpp,
    achievement_store: &Arc<wow_data::Db2IdStore>,
    quest_store: &Arc<wow_data::quest::QuestStore>,
    faction_store: &Arc<wow_data::Db2IdStore>,
    spell_store: &wow_data::SpellStore,
    char_titles_store: &Arc<wow_data::Db2IdStore>,
    item_stats_store: &Arc<wow_data::ItemStatsStore>,
) -> Result<()> {
    let mut faction_change_outcome = catalogs::gameplay_rule::load_faction_change_store_like_cpp(
        gameplay_rule_catalog_persistence,
        |id| achievement_store.contains(id),
        |id| quest_store.get(id).is_some(),
        |id| faction_store.contains(id),
        |id| spell_store.get(i32::try_from(id).unwrap_or(-1)).is_some(),
        |id| char_titles_store.contains(id),
    )
    .await
    .context("Failed to load C++ faction-change mapping stores")?;
    faction_change_outcome.store = faction_change_outcome.store.with_item_templates_like_cpp(
        item_stats_store
            .sparse_templates_like_cpp()
            .map(
                |(item_id, template)| wow_data::FactionChangeItemTemplateLikeCpp {
                    item_id,
                    other_faction_item_id: template.other_faction_item_id_like_cpp(),
                    flags2: template.flags[1],
                },
            ),
        &mut faction_change_outcome.report,
    );
    for error in &faction_change_outcome.report.validation_errors {
        tracing::error!("{}", error.cpp_message_like_cpp());
    }
    info!(
        "Loaded C++ faction-change pairs: achievements {} rows/{} valid, spells {} rows/{} valid, quests {} rows/{} valid, items {} derived ({} Alliance->Horde, {} Horde->Alliance), reputations {} rows/{} valid, titles {} rows/{} valid ({} validation issues)",
        faction_change_outcome.report.achievement_rows_seen,
        faction_change_outcome.store.achievement_len(),
        faction_change_outcome.report.spell_rows_seen,
        faction_change_outcome.store.spell_len(),
        faction_change_outcome.report.quest_rows_seen,
        faction_change_outcome.store.quest_len(),
        faction_change_outcome.report.item_rows_seen,
        faction_change_outcome.store.item_alliance_to_horde_len(),
        faction_change_outcome.store.item_horde_to_alliance_len(),
        faction_change_outcome.report.reputation_rows_seen,
        faction_change_outcome.store.reputation_len(),
        faction_change_outcome.report.title_rows_seen,
        faction_change_outcome.store.title_len(),
        faction_change_outcome.report.validation_errors.len()
    );
    let _faction_change_store = Arc::new(faction_change_outcome.store);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn load_and_validate_player_choice_like_cpp(
    world_db: &Arc<WorldDatabase>,
    char_titles_store: &Arc<wow_data::Db2IdStore>,
    quest_package_item_store: &Arc<wow_data::progression_rewards::QuestPackageItemStore>,
    skill_line_store: &Arc<wow_data::SkillLineStore>,
    item_stats_store: &Arc<wow_data::ItemStatsStore>,
    faction_store: &Arc<wow_data::Db2IdStore>,
    currency_types_store: &Arc<wow_data::CurrencyTypesStore>,
) -> Result<()> {
    let player_choice_catalog_persistence =
        wow_database::MariaDbPlayerChoiceCatalogPersistenceAdapterLikeCpp::new(Arc::clone(
            &world_db,
        ));
    let mut player_choice_outcome = crate::player::choice_catalog::load_core_like_cpp(
        &player_choice_catalog_persistence,
        |title_id| char_titles_store.contains(title_id),
        |package_id| {
            quest_package_item_store
                .quest_package_items_like_cpp(package_id)
                .next()
                .is_some()
                || quest_package_item_store
                    .quest_package_items_fallback_like_cpp(package_id)
                    .next()
                    .is_some()
        },
        |skill_line_id| {
            skill_line_store.contains_effective_record_like_cpp(skill_line_id)
        },
        |item_id| item_stats_store.sparse_template(item_id).is_some(),
        |currency_id| currency_types_store.has_record(currency_id),
        |faction_id| faction_store.contains(faction_id),
    )
    .await
    .context(
        "Failed to load C++ playerchoice/playerchoice_response/playerchoice_response_reward/playerchoice_response_reward_item/playerchoice_response_reward_currency/playerchoice_response_reward_faction/playerchoice_response_reward_item_choice/playerchoice_response_maw_power rows",
    )?;
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_responses_missing_choice
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response` references non-existing ChoiceId: {} (ResponseId: {}), skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome.report.skipped_rewards_missing_choice {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward` references non-existing ChoiceId: {} (ResponseId: {}), skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_rewards_missing_response
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward` references non-existing ResponseId: {} for ChoiceId {}, skipped",
            response_id,
            choice_id
        );
    }
    for (choice_id, response_id, title_id) in &player_choice_outcome.report.invalid_reward_titles {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward` references non-existing Title {} for ChoiceId {}, ResponseId: {}, set to 0",
            title_id,
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id, package_id) in
        &player_choice_outcome.report.invalid_reward_packages
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward` references non-existing QuestPackage {} for ChoiceId {}, ResponseId: {}, set to 0",
            package_id,
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id, skill_line_id) in
        &player_choice_outcome.report.invalid_reward_skill_lines
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward` references non-existing SkillLine {} for ChoiceId {}, ResponseId: {}, set to 0",
            skill_line_id,
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_items_missing_choice
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_item` references non-existing ChoiceId: {} (ResponseId: {}), skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_items_missing_response
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_item` references non-existing ResponseId: {} for ChoiceId {}, skipped",
            response_id,
            choice_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_items_missing_reward
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_item` references non-existing player choice reward for ChoiceId {}, ResponseId: {}, skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id, item_id) in &player_choice_outcome
        .report
        .skipped_reward_items_missing_item
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_item` references non-existing item {} for ChoiceId {}, ResponseId: {}, skipped",
            item_id,
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_currencies_missing_choice
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_currency` references non-existing ChoiceId: {} (ResponseId: {}), skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_currencies_missing_response
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_currency` references non-existing ResponseId: {} for ChoiceId {}, skipped",
            response_id,
            choice_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_currencies_missing_reward
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_currency` references non-existing player choice reward for ChoiceId {}, ResponseId: {}, skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id, currency_id) in &player_choice_outcome
        .report
        .skipped_reward_currencies_missing_currency
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_currency` references non-existing currency {} for ChoiceId {}, ResponseId: {}, skipped",
            currency_id,
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_factions_missing_choice
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_faction` references non-existing ChoiceId: {} (ResponseId: {}), skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_factions_missing_response
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_faction` references non-existing ResponseId: {} for ChoiceId {}, skipped",
            response_id,
            choice_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_factions_missing_reward
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_faction` references non-existing player choice reward for ChoiceId {}, ResponseId: {}, skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id, faction_id) in &player_choice_outcome
        .report
        .skipped_reward_factions_missing_faction
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_faction` references non-existing faction {} for ChoiceId {}, ResponseId: {}, skipped",
            faction_id,
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_item_choices_missing_choice
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_item_choice` references non-existing ChoiceId: {} (ResponseId: {}), skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_item_choices_missing_response
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_item_choice` references non-existing ResponseId: {} for ChoiceId {}, skipped",
            response_id,
            choice_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_reward_item_choices_missing_reward
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_item_choice` references non-existing player choice reward for ChoiceId {}, ResponseId: {}, skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id, item_id) in &player_choice_outcome
        .report
        .skipped_reward_item_choices_missing_item
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_reward_item_choice` references non-existing item {} for ChoiceId {}, ResponseId: {}, skipped",
            item_id,
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_maw_powers_missing_choice
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_maw_power` references non-existing ChoiceId: {} (ResponseId: {}), skipped",
            choice_id,
            response_id
        );
    }
    for (choice_id, response_id) in &player_choice_outcome
        .report
        .skipped_maw_powers_missing_response
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_response_maw_power` references non-existing ResponseId: {} for ChoiceId {}, skipped",
            response_id,
            choice_id
        );
    }
    info!(
        "Loaded {} C++ player choices with {} responses, {} base rewards, {} reward items, {} reward currencies, {} reward factions, {} reward item choices, and {} maw powers ({} skipped responses, {} skipped rewards, {} skipped reward items, {} skipped reward currencies, {} skipped reward factions, {} skipped reward item choices, {} skipped maw powers, {} invalid reward refs; live DisplayPlayerChoice flow pending)",
        player_choice_outcome.report.choice_rows_seen,
        player_choice_outcome.report.loaded_responses,
        player_choice_outcome.report.loaded_rewards,
        player_choice_outcome.report.loaded_reward_items,
        player_choice_outcome.report.loaded_reward_currencies,
        player_choice_outcome.report.loaded_reward_factions,
        player_choice_outcome.report.loaded_reward_item_choices,
        player_choice_outcome.report.loaded_maw_powers,
        player_choice_outcome
            .report
            .skipped_responses_missing_choice
            .len(),
        player_choice_outcome
            .report
            .skipped_rewards_missing_choice
            .len()
            + player_choice_outcome
                .report
                .skipped_rewards_missing_response
                .len(),
        player_choice_outcome
            .report
            .skipped_reward_items_missing_choice
            .len()
            + player_choice_outcome
                .report
                .skipped_reward_items_missing_response
                .len()
            + player_choice_outcome
                .report
                .skipped_reward_items_missing_reward
                .len()
            + player_choice_outcome
                .report
                .skipped_reward_items_missing_item
                .len(),
        player_choice_outcome
            .report
            .skipped_reward_currencies_missing_choice
            .len()
            + player_choice_outcome
                .report
                .skipped_reward_currencies_missing_response
                .len()
            + player_choice_outcome
                .report
                .skipped_reward_currencies_missing_reward
                .len()
            + player_choice_outcome
                .report
                .skipped_reward_currencies_missing_currency
                .len(),
        player_choice_outcome
            .report
            .skipped_reward_factions_missing_choice
            .len()
            + player_choice_outcome
                .report
                .skipped_reward_factions_missing_response
                .len()
            + player_choice_outcome
                .report
                .skipped_reward_factions_missing_reward
                .len()
            + player_choice_outcome
                .report
                .skipped_reward_factions_missing_faction
                .len(),
        player_choice_outcome
            .report
            .skipped_reward_item_choices_missing_choice
            .len()
            + player_choice_outcome
                .report
                .skipped_reward_item_choices_missing_response
                .len()
            + player_choice_outcome
                .report
                .skipped_reward_item_choices_missing_reward
                .len()
            + player_choice_outcome
                .report
                .skipped_reward_item_choices_missing_item
                .len(),
        player_choice_outcome
            .report
            .skipped_maw_powers_missing_choice
            .len()
            + player_choice_outcome
                .report
                .skipped_maw_powers_missing_response
                .len(),
        player_choice_outcome.report.invalid_reward_titles.len()
            + player_choice_outcome.report.invalid_reward_packages.len()
            + player_choice_outcome
                .report
                .invalid_reward_skill_lines
                .len()
    );
    let player_choice_locale_report = crate::player::choice_catalog::load_locales_like_cpp(
        &mut player_choice_outcome.store,
        &player_choice_catalog_persistence,
    )
    .await
    .context("Failed to load C++ playerchoice_locale/playerchoice_response_locale rows")?;
    for (choice_id, locale_name) in
        &player_choice_locale_report.skipped_choice_locales_missing_choice
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_locale` references non-existing ChoiceId: {} for locale {}, skipped",
            choice_id,
            locale_name
        );
    }
    for (choice_id, response_id, locale_name) in
        &player_choice_locale_report.skipped_response_locales_missing_choice_locale
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_locale` references non-existing ChoiceId: {} for ResponseId {} locale {}, skipped",
            choice_id,
            response_id,
            locale_name
        );
    }
    for (choice_id, response_id, locale_name) in
        &player_choice_locale_report.skipped_response_locales_missing_response
    {
        tracing::error!(
            target: "sql.sql",
            "Table `playerchoice_locale` references non-existing ResponseId: {} for ChoiceId {} locale {}, skipped",
            response_id,
            choice_id,
            locale_name
        );
    }
    info!(
        "Loaded {} Player Choice locale strings ({} rows seen)",
        player_choice_locale_report.loaded_choice_locale_entries,
        player_choice_locale_report.choice_locale_rows_seen
    );
    info!(
        "Loaded {} Player Choice Response locale strings ({} rows seen)",
        player_choice_locale_report.loaded_response_locale_rows,
        player_choice_locale_report.response_locale_rows_seen
    );
    let _player_choice_store = Arc::new(player_choice_outcome.store);
    Ok(())
}

pub(super) async fn load_and_validate_jump_charge_like_cpp(
    world_db: &Arc<WorldDatabase>,
    spell_visual_store: &wow_data::SpellVisualStore,
    curve_store: &Arc<wow_data::progression_rewards::CurveStore>,
) -> Result<()> {
    let jump_charge_persistence =
        wow_database::MariaDbJumpChargeCatalogPersistenceAdapterLikeCpp::new(Arc::clone(&world_db));
    let jump_charge_params_outcome = catalogs::jump_charge::load_jump_charge_catalog_like_cpp(
        &jump_charge_persistence,
        |id| spell_visual_store.get(id).is_some(),
        |id| curve_store.get(id).is_some(),
    )
    .await
    .context("Failed to load C++ jump_charge_params rows")?;
    for (id, speed) in &jump_charge_params_outcome.report.corrected_invalid_speeds {
        tracing::error!(
            target: "sql.sql",
            "Table `jump_charge_params` has invalid speed {} for id {}, using default {}",
            speed,
            id,
            wow_data::SPEED_CHARGE_LIKE_CPP
        );
    }
    for (id, gravity) in &jump_charge_params_outcome
        .report
        .corrected_invalid_jump_gravities
    {
        tracing::error!(
            target: "sql.sql",
            "Table `jump_charge_params` has invalid jumpGravity {} for id {}, using default {}",
            gravity,
            id,
            wow_data::MOVEMENT_GRAVITY_LIKE_CPP
        );
    }
    for (id, spell_visual_id) in &jump_charge_params_outcome
        .report
        .ignored_missing_spell_visuals
    {
        tracing::error!(
            target: "sql.sql",
            "Table `jump_charge_params` references non-existing SpellVisual {} for id {}, ignored",
            spell_visual_id,
            id
        );
    }
    for (id, progress_curve_id, cpp_logged_spell_visual_id) in &jump_charge_params_outcome
        .report
        .ignored_missing_progress_curves
    {
        tracing::error!(
            target: "sql.sql",
            "Table `jump_charge_params` references non-existing progress Curve {} for id {}, ignored (C++ log typo would print SpellVisual {:?})",
            progress_curve_id,
            id,
            cpp_logged_spell_visual_id
        );
    }
    for (id, parabolic_curve_id) in &jump_charge_params_outcome
        .report
        .ignored_missing_parabolic_curves
    {
        tracing::error!(
            target: "sql.sql",
            "Table `jump_charge_params` references non-existing parabolic Curve {} for id {}, ignored",
            parabolic_curve_id,
            id
        );
    }
    info!(
        "Loaded {} C++ jump charge params from {} rows ({} defaults applied, {} invalid optional refs ignored; live EffectJumpCharge consumption pending)",
        jump_charge_params_outcome.report.loaded_params,
        jump_charge_params_outcome.report.rows_seen,
        jump_charge_params_outcome
            .report
            .corrected_invalid_speeds
            .len()
            + jump_charge_params_outcome
                .report
                .corrected_invalid_jump_gravities
                .len(),
        jump_charge_params_outcome
            .report
            .ignored_missing_spell_visuals
            .len()
            + jump_charge_params_outcome
                .report
                .ignored_missing_progress_curves
                .len()
            + jump_charge_params_outcome
                .report
                .ignored_missing_parabolic_curves
                .len()
    );
    let _jump_charge_params_store = Arc::new(jump_charge_params_outcome.store);
    Ok(())
}
