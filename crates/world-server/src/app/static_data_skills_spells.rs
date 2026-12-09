use super::super::*;
use super::spawn_and_events;

pub(super) struct StaticDataSkillsSpellsLikeCpp {
    pub skill_line_store: Arc<wow_data::SkillLineStore>,
    pub skill_store: Arc<wow_data::SkillStore>,
    pub trait_tree_skill_line_index: Arc<wow_data::trait_tree::TraitTreeSkillLineIndexLikeCpp>,
    pub trait_definition_store: Arc<wow_data::trait_tree::TraitDefinitionStore>,
    pub trait_definition_locale_store: Arc<wow_data::trait_tree::TraitDefinitionLocaleStore>,
    pub trait_currency_source_locale_store:
        Arc<wow_data::trait_tree::TraitCurrencySourceLocaleStore>,
    pub trait_node_entry_store: Arc<wow_data::trait_tree::TraitNodeEntryStore>,
    pub skill_tiers_store: Arc<wow_data::SkillTiersStoreLikeCpp>,
    pub talent_store: Arc<wow_data::TalentStore>,
    pub talent_tab_store: Arc<wow_data::TalentTabStore>,
    pub num_talents_at_level_store: Arc<wow_data::progression_rewards::NumTalentsAtLevelStore>,
    pub glyph_properties_store: Arc<wow_data::GlyphPropertiesStore>,
    pub chr_races_store: Arc<wow_data::character_progression::ChrRacesStore>,
    pub chr_classes_store: Arc<wow_data::character_progression::ChrClassesStore>,
    pub shapeshift_display_links_absent: bool,
    pub power_type_store: Arc<wow_data::character_progression::PowerTypeStore>,
    pub chr_model_store: wow_data::character_progression::ChrModelStore,
    pub chr_race_x_chr_model_store: wow_data::character_progression::ChrRaceXChrModelStore,
    pub spell_core_hotfix_persistence:
        wow_database::MariaDbSpellCoreDb2HotfixPersistenceAdapterLikeCpp,
    pub spell_levels_store: Arc<wow_data::SpellLevelsStore>,
    pub spell_acquisition_startup_persistence:
        wow_database::MariaDbSpellAcquisitionStartupPersistenceAdapterLikeCpp,
    pub spell_name_store: wow_data::SpellNameStore,
    pub spell_store: wow_data::SpellStore,
    pub spell_category_store: Arc<wow_data::SpellCategoryStore>,
    pub spell_aura_options_store: Arc<wow_data::SpellAuraOptionsStore>,
    pub spell_aura_restrictions_store: Arc<wow_data::SpellAuraRestrictionsStore>,
    pub spell_casting_requirements_store: Arc<wow_data::SpellCastingRequirementsStore>,
    pub spell_class_options_store: Arc<wow_data::SpellClassOptionsStore>,
    pub spell_label_store: Arc<wow_data::SpellLabelStore>,
    pub spell_equipped_items_store: Arc<wow_data::SpellEquippedItemsStore>,
    pub spell_target_restrictions_store: Arc<wow_data::SpellTargetRestrictionsStore>,
    pub spell_misc_store: Arc<wow_data::SpellMiscStore>,
    pub spell_procs_per_minute_store: Arc<wow_data::SpellProcsPerMinuteStore>,
    pub spell_duration_store: Arc<wow_data::SpellDurationStore>,
    pub spell_cooldowns_store: Arc<wow_data::SpellCooldownsStore>,
    pub spell_shapeshift_form_store: Arc<wow_data::SpellShapeshiftFormStore>,
    pub creature_addon_store: Arc<wow_data::CreatureAddonStoreLikeCpp>,
    pub active_event_store: Arc<wow_data::WorldIdStore>,
    pub world_state_store: Arc<wow_data::WorldIdStore>,
    pub trainer_store: Arc<wow_data::WorldIdStore>,
    pub curve_store: Arc<wow_data::progression_rewards::CurveStore>,
    pub curve_point_store: Arc<wow_data::progression_rewards::CurvePointStore>,
    pub scaling_stat_distribution_store:
        Arc<wow_data::progression_rewards::ScalingStatDistributionStore>,
    pub scaling_stat_values_store: Arc<wow_data::progression_rewards::ScalingStatValuesStore>,
    pub area_trigger_template_store: Arc<wow_data::AreaTriggerTemplateStore>,
    pub map_difficulty_store: Arc<wow_data::MapDifficultyStore>,
    pub map_difficulty_x_condition_store: Arc<wow_data::MapDifficultyXConditionStore>,
    pub lfg_dungeons_store: Arc<wow_data::LfgDungeonsStore>,
}

pub(super) async fn load_like_cpp(
    db: &super::databases::DatabaseBootstrapLikeCpp,
    core: &mut super::static_data_core::StaticDataCoreLikeCpp,
) -> Result<StaticDataSkillsSpellsLikeCpp> {
    let (d, l) = (&core.data_dir, &core.locale);
    // C++ skill authority follows table-granular startup order: SkillLine,
    // SkillLineAbility, SkillLineXTraitTree, then SkillRaceClassInfo. Keep the
    // WDC4/SQL stages separate so a failed table cannot be hidden by a combined read.
    let skill_catalog_hotfix_persistence = mdb_adapter!(
        MariaDbSkillCatalogHotfixPersistenceAdapterLikeCpp,
        &db.hotfix_db
    );
    let skill_line_store = load_async_arc!(
        hotfix::skill_catalog::load_skill_line_store_like_cpp(
            d,
            l,
            &skill_catalog_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SkillLine store"
    );
    info!(
        "Loaded {} hydrated SkillLine rows and {} effective C++ lookup identities",
        skill_line_store.len(),
        skill_line_store.effective_record_count_like_cpp()
    );
    let skill_catalog_stages = hotfix::skill_catalog::load_skill_catalog_stages_like_cpp(
        d,
        l,
        &skill_catalog_hotfix_persistence,
        &core.db2_hotfix_removals,
        skill_line_store.as_ref(),
    )
    .await
    .context("Failed to load effective SkillLineAbility/SkillRaceClassInfo stores")?;
    let skill_store_outcome = skill_catalog_stages.skill_store_outcome;
    let skill_store_report = &skill_store_outcome.report;
    info!(
        "Loaded {} effective SkillLineAbility rows ({} indexed, {} invalid, {} removed) and {} effective SkillRaceClassInfo rows ({} indexed, {} invalid, {} missing SkillLine, {} removed)",
        skill_store_report.skill_line_ability_effective_rows,
        skill_store_report.skill_line_ability_indexed_rows,
        skill_store_report.skill_line_ability_invalid_rows,
        skill_store_report.skill_line_ability_removed_rows,
        skill_store_report.skill_race_class_info_effective_rows,
        skill_store_report.skill_race_class_info_indexed_rows,
        skill_store_report.skill_race_class_info_invalid_rows,
        skill_store_report.skill_race_class_info_missing_skill_line_rows,
        skill_store_report.skill_race_class_info_removed_rows,
    );
    let skill_store = Arc::new(skill_store_outcome.store);
    let trait_tree_skill_line_index = skill_catalog_stages.trait_tree_skill_line_index;
    let trait_definition_store = skill_catalog_stages.trait_definition_store;
    let trait_definition_locale_store = skill_catalog_stages.trait_definition_locale_store;
    let trait_currency_source_locale_store =
        skill_catalog_stages.trait_currency_source_locale_store;
    let trait_node_entry_store = Arc::clone(&skill_catalog_stages.trait_node_entry_store);
    let skill_tiers_store = load_async_arc!(
        crate::skill_world_rules::load_skill_tiers_store_like_cpp(
            &db.skill_world_rules_persistence,
        ),
        "Failed to load world.skill_tiers"
    );
    let talent_store = load_db2_ctx!(wow_data::TalentStore, d, l, "Failed to load Talent.db2");
    let talent_tab_store = load_db2_ctx!(
        wow_data::TalentTabStore,
        d,
        l,
        "Failed to load TalentTab.db2"
    );
    let num_talents_at_level_store = load_db2_ctx!(
        wow_data::progression_rewards::NumTalentsAtLevelStore,
        d,
        l,
        "Failed to load NumTalentsAtLevel.db2"
    );
    let glyph_properties_store = load_db2_ctx!(
        wow_data::GlyphPropertiesStore,
        d,
        l,
        "Failed to load GlyphProperties.db2"
    );
    info!(
        "Loaded {} talent rows, {} talent tabs, {} talent-level rows, and {} glyph property rows from DB2",
        talent_store.len(),
        talent_tab_store.len(),
        num_talents_at_level_store.len(),
        glyph_properties_store.len()
    );
    let chr_races_store = load_db2_arc_like_cpp!(
        wow_data::character_progression::ChrRacesStore,
        d,
        l,
        "Failed to load ChrRaces.db2",
        "Loaded {} race rows from ChrRaces.db2",
        len
    );
    // [M0.1/#14] ChrClasses powers the class→display-power map (creature stat setup)
    // and the per-class opening cinematic; without it both fall back to hardcoded
    // defaults. C++ sChrClassesStore (DB2Stores.cpp:94).
    let chr_classes_store = load_db2_ctx!(
        wow_data::character_progression::ChrClassesStore,
        d,
        l,
        "Failed to load ChrClasses.db2"
    );
    let chr_customization_display_info_store = load_db2_ctx!(
        wow_data::character_progression::ChrCustomizationDisplayInfoStore,
        d,
        l,
        "Failed to load ChrCustomizationDisplayInfo.db2"
    );
    let shapeshift_display_links_absent =
        crate::static_data_overlay::shapeshift_display_links_absent(
            &chr_customization_display_info_store,
            &db.static_data_overlay_persistence,
        )
        .await
        .context("Failed to certify effective shapeshift customization display links")?;
    info!(
        "Loaded {} ChrCustomizationDisplayInfo DB2 rows; shapeshift fallback link gate: {}",
        chr_customization_display_info_store.len(),
        shapeshift_display_links_absent
    );
    let power_type_store = load_async_arc!(
        crate::static_data_overlay::load_power_type_store_like_cpp(
            d,
            l,
            &db.static_data_overlay_persistence,
        ),
        "Failed to load PowerType.db2 / hotfix rows"
    );
    info!(
        "Loaded {} class rows and {} effective power-type rows from DB2/hotfixes",
        chr_classes_store.len(),
        power_type_store.len()
    );
    let chr_model_store = wow_data::character_progression::ChrModelStore::load(d, l)
        .context("Failed to load ChrModel.db2")?;
    let chr_race_x_chr_model_store =
        wow_data::character_progression::ChrRaceXChrModelStore::load(d, l)
            .context("Failed to load ChrRaceXChrModel.db2")?;
    info!(
        "Loaded {} character models and {} race/model links from DB2",
        chr_model_store.len(),
        chr_race_x_chr_model_store.len()
    );
    let creature_family_store = load_db2_arc_like_cpp!(
        wow_data::CreatureFamilyStore,
        d,
        l,
        "Failed to load CreatureFamily.db2",
        "Loaded {} creature family rows from CreatureFamily.db2",
        len
    );
    let spell_core_hotfix_persistence = mdb_adapter!(
        MariaDbSpellCoreDb2HotfixPersistenceAdapterLikeCpp,
        &db.hotfix_db
    );
    let spell_levels_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_levels_store(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellLevels store",
        "Loaded {} effective spell level rows"
    );
    let spell_acquisition_startup_persistence =
        wow_database::MariaDbSpellAcquisitionStartupPersistenceAdapterLikeCpp::new(
            Arc::clone(&db.hotfix_db),
            Arc::clone(&db.world_db),
        );
    let (spell_name_store, spell_name_load_report) =
        spell::core_db2_hotfix::load_spell_name_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        )
        .await
        .context("Failed to load effective SpellName store")?;
    info!(
        "Loaded {} effective SpellName rows ({} SQL overlay rows; {} removed rows; {} final DB2 removals total)",
        spell_name_store.len(),
        spell_name_load_report.overlay_rows,
        spell_name_load_report.removed_rows,
        core.db2_hotfix_removals.len()
    );
    let spell_store_seed = spell::info_key_hotfix::load_spell_store_seed_like_cpp(
        d,
        l,
        &mdb_adapter!(
            MariaDbSpellInfoKeyHotfixPersistenceAdapterLikeCpp,
            &db.hotfix_db
        ),
        &spell_name_store,
        &core.db2_hotfix_removals,
    )
    .await
    .context("Failed to load SpellInfo key authority")?;
    let spell_store = spell::core_db2_hotfix::load_spell_store_like_cpp(
        d,
        l,
        spell_store_seed,
        &spell_core_hotfix_persistence,
        &core.db2_hotfix_removals,
    )
    .await
    .context("Failed to load SpellStore")?;
    info!(
        "Loaded {} hydrated spells and {} exact regular SpellInfo keys from SpellStore",
        spell_store.len(),
        spell_store.spell_info_key_count_like_cpp()
    );
    let pet_levelup_spell_store = Arc::new(wow_data::PetLevelupSpellStoreLikeCpp::load_like_cpp(
        creature_family_store.entries_like_cpp(),
        skill_store.as_ref(),
        |spell_id| {
            let spell = spell_store.get(spell_id)?;
            let spell_id = u32::try_from(spell.spell_id).ok()?;
            let spell_level = spell_levels_store
                .entry_for_spell_difficulty_like_cpp(spell_id, 0)
                .map(|entry| u32::try_from(entry.spell_level).unwrap_or(0))
                .unwrap_or(0);
            Some(wow_data::PetLevelupSpellInfoLikeCpp {
                id: spell_id,
                spell_level,
            })
        },
    ));
    info!(
        "Loaded {} pet levelup spells for {} families",
        pet_levelup_spell_store.count(),
        pet_levelup_spell_store.family_count()
    );
    let pet_default_spell_store = Arc::new(wow_data::PetDefaultSpellStoreLikeCpp::load_like_cpp(
        spell_store
            .iter()
            .map(|spell| wow_data::PetDefaultSpellInfoLikeCpp {
                difficulty_none: true,
                effects: spell
                    .effects()
                    .iter()
                    .map(|effect| wow_data::PetDefaultSpellEffectLikeCpp {
                        effect: effect.effect,
                        misc_value: effect.effect_misc_value_1,
                    })
                    .collect(),
            }),
        core.creature_template_lifecycle_store
            .entries_like_cpp()
            .map(|template| {
                let mut spells = [0; wow_data::MAX_CREATURE_SPELL_DATA_SLOT_LIKE_CPP];
                spells.copy_from_slice(
                    &template.spells[..wow_data::MAX_CREATURE_SPELL_DATA_SLOT_LIKE_CPP],
                );
                wow_data::PetDefaultSpellCreatureTemplateLikeCpp {
                    entry: template.entry,
                    family: template.family,
                    spells,
                }
            }),
        pet_levelup_spell_store.as_ref(),
    ));
    info!(
        "Loaded {} summonable creature default spell templates",
        pet_default_spell_store.count()
    );
    let spell_category_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_category_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellCategory authority",
        "Loaded {} spell categories from SpellCategory.db2"
    );
    let spell_aura_options_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_aura_options_store(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellAuraOptions store",
        "Loaded {} effective spell aura options rows"
    );
    let spell_aura_restrictions_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_aura_restrictions_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellAuraRestrictions authority",
        "Loaded {} spell aura restriction rows"
    );
    let spell_casting_requirements_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_casting_requirements_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellCastingRequirements authority",
        "Loaded {} spell casting requirement rows"
    );
    let spell_class_options_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_class_options_store(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellClassOptions store",
        "Loaded {} effective spell class options rows"
    );
    // C++ `sSpellMgr` label authority, read by `SpellInfo::HasLabel`
    // (`SpellInfo.cpp`) for the damage-taken-from-caster-by-label term.
    let spell_label_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_label_store(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellLabel store",
        "Loaded {} effective spell label rows"
    );
    let spell_equipped_items_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_equipped_items_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellEquippedItems authority",
        "Loaded {} spell equipped items rows"
    );
    let spell_target_restrictions_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_target_restrictions_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellTargetRestrictions authority",
        "Loaded {} spell target restriction rows"
    );
    let spell_misc_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_misc_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellMisc authority",
        "Loaded {} effective spell misc rows"
    );
    let pet_family_spell_store = Arc::new(wow_data::PetFamilySpellStoreLikeCpp::load_like_cpp(
        skill_store.as_ref(),
        creature_family_store.entries_like_cpp(),
        spell_levels_store
            .entries_like_cpp()
            .map(|entry| wow_data::PetFamilySpellLevelLikeCpp {
                spell_id: i32::try_from(entry.spell_id).unwrap_or(0),
                difficulty_id: u32::from(entry.difficulty_id),
                spell_level: entry.spell_level,
            }),
        |spell_id| {
            let spell = spell_store.get(spell_id)?;
            let spell_id = u32::try_from(spell.spell_id).ok()?;
            Some(wow_data::PetFamilySpellInfoLikeCpp {
                id: spell_id,
                is_passive: spell_misc_store.is_passive_like_cpp(spell_id),
            })
        },
    ));
    info!(
        "Loaded {} pet family passive spells for {} families",
        pet_family_spell_store.spell_count(),
        pet_family_spell_store.family_count()
    );
    let spell_procs_per_minute_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_procs_per_minute_store(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellProcsPerMinute store",
        "Loaded {} spell procs-per-minute rows"
    );
    let spell_duration_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_duration_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellDuration authority",
        "Loaded {} spell duration rows"
    );
    let spell_cooldowns_store = load_async_arc!(
        spell::core_db2_hotfix::load_spell_cooldowns_store_like_cpp(
            d,
            l,
            &spell_core_hotfix_persistence,
            &core.db2_hotfix_removals,
        ),
        "Failed to load effective SpellCooldowns authority",
        "Loaded {} spell cooldown rows"
    );
    let spell_shapeshift_form_store = load_db2_arc_like_cpp!(
        wow_data::SpellShapeshiftFormStore,
        d,
        l,
        "Failed to load SpellShapeshiftForm.db2",
        "Loaded {} spell shapeshift form rows",
        len
    );
    let creature_addon_store = Arc::new(
        crate::world::object_catalog::load_creature_addons_like_cpp(
            &db.world_object_catalog_persistence,
            core.creature_template_lifecycle_store.as_ref(),
            core.creature_spawn_store.as_ref(),
            core.creature_display_info_store.as_ref(),
            core.emotes_store.as_ref(),
            core.anim_kit_store.as_ref(),
            &spell_store,
            spell_misc_store.as_ref(),
            spell_duration_store.as_ref(),
        )
        .await
        .context("Failed to load represented creature_addon / creature_template_addon rows for C++ Creature::LoadCreaturesAddon")?,
    );
    info!(
        "Loaded {} represented creature addon rows",
        creature_addon_store.len()
    );
    let active_event_store = load_async_arc!(
        crate::world::reference_catalog::load_world_id_store_like_cpp(
            &db.world_reference_catalog_persistence,
            wow_persistence::WorldObjectIdCatalogKindLikeCpp::GameEvent,
        ),
        "Failed to load game_event ids for C++ ConditionMgr validation"
    );
    let world_state_store = load_async_arc!(
        crate::world::reference_catalog::load_world_id_store_like_cpp(
            &db.world_reference_catalog_persistence,
            wow_persistence::WorldObjectIdCatalogKindLikeCpp::WorldState,
        ),
        "Failed to load world_state ids for C++ ConditionMgr validation"
    );
    info!(
        "Loaded condition validation world id stores: {} valid game events, {} world states",
        active_event_store.len(),
        world_state_store.len()
    );
    let trainer_store = load_async_arc!(
        crate::world::reference_catalog::load_world_id_store_like_cpp(
            &db.world_reference_catalog_persistence,
            wow_persistence::WorldObjectIdCatalogKindLikeCpp::Trainer,
        ),
        "Failed to load trainer ids for C++ ConditionMgr validation",
        "Loaded condition validation trainer id store: {} trainers"
    );
    let curve_store = load_db2_ctx!(
        wow_data::progression_rewards::CurveStore,
        d,
        l,
        "Failed to load Curve.db2 for C++ curve validation"
    );
    let curve_point_store = load_db2_ctx!(
        wow_data::progression_rewards::CurvePointStore,
        d,
        l,
        "Failed to load CurvePoint.db2 for C++ curve evaluation"
    );
    let scaling_stat_distribution_store = load_db2_plain!(
        wow_data::progression_rewards::ScalingStatDistributionStore,
        d,
        l,
        "ScalingStatDistribution.db2"
    );
    let scaling_stat_values_store = load_db2_plain!(
        wow_data::progression_rewards::ScalingStatValuesStore,
        d,
        l,
        "ScalingStatValues.db2"
    );
    info!(
        "Loaded {} curves, {} curve points, {} scaling-stat distributions, and {} scaling-stat values from DB2",
        curve_store.len(),
        curve_point_store.len(),
        scaling_stat_distribution_store.len(),
        scaling_stat_values_store.len()
    );
    let area_trigger_template_store = spawn_and_events::load_area_trigger_templates_phase_like_cpp(
        &db.world_db,
        &core.world_safe_loc_store,
        &curve_store,
        &mut core.script_name_interner,
    )
    .await?;
    let map_difficulty_store = load_db2_arc!(
        wow_data::MapDifficultyStore,
        d,
        l,
        "MapDifficulty.db2",
        "map difficulties"
    );
    let map_difficulty_x_condition_store = load_db2_arc!(
        wow_data::MapDifficultyXConditionStore,
        d,
        l,
        "MapDifficultyXCondition.db2",
        "map difficulty conditions"
    );
    let lfg_dungeons_store = load_async_arc!(
        hotfix::lfg_dungeons::load_lfg_dungeons_like_cpp(
            d,
            l,
            &mdb_adapter!(
                MariaDbLfgDungeonsHotfixPersistenceAdapterLikeCpp,
                &db.hotfix_db
            ),
        ),
        "Failed to load LFGDungeons.db2 / hotfix rows — check DataDir and DBC.Locale config",
        "Loaded {} LFG dungeons from LFGDungeons.db2 / hotfix rows"
    );
    Ok(StaticDataSkillsSpellsLikeCpp {
        skill_line_store,
        skill_store,
        trait_tree_skill_line_index,
        trait_definition_store,
        trait_definition_locale_store,
        trait_currency_source_locale_store,
        trait_node_entry_store,
        skill_tiers_store,
        talent_store,
        talent_tab_store,
        num_talents_at_level_store,
        glyph_properties_store,
        chr_races_store,
        chr_classes_store,
        shapeshift_display_links_absent,
        power_type_store,
        chr_model_store,
        chr_race_x_chr_model_store,
        spell_core_hotfix_persistence,
        spell_levels_store,
        spell_acquisition_startup_persistence,
        spell_name_store,
        spell_store,
        spell_category_store,
        spell_aura_options_store,
        spell_aura_restrictions_store,
        spell_casting_requirements_store,
        spell_class_options_store,
        spell_label_store,
        spell_equipped_items_store,
        spell_target_restrictions_store,
        spell_misc_store,
        spell_procs_per_minute_store,
        spell_duration_store,
        spell_cooldowns_store,
        spell_shapeshift_form_store,
        creature_addon_store,
        active_event_store,
        world_state_store,
        trainer_store,
        curve_store,
        curve_point_store,
        scaling_stat_distribution_store,
        scaling_stat_values_store,
        area_trigger_template_store,
        map_difficulty_store,
        map_difficulty_x_condition_store,
        lfg_dungeons_store,
    })
}
