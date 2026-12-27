// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Application-side aggregate used while constructing world sessions.

use std::sync::Arc;

use anyhow::{Context, Result};
use wow_network::SocketTimeoutsLikeCpp;
use wow_social::group::{GroupRegistry, PendingInvites};
use wow_world::session::directory::PlayerRegistry;
use wow_world::session::mailbox::GameEventQuestCompleteCommandLikeCpp;
use wow_world::{
    LootDropRatesLikeCpp, PacketSpoofConfigLikeCpp, ReputationRatesLikeCpp, WorldSession,
};

pub(super) fn player_area_phases_like_cpp(
    areas: wow_data::PhaseInfoStore,
    metadata: super::SharedCanonicalSpawnMetadataLikeCpp,
) -> Arc<wow_world_core::phasing::PlayerAreaPhaseCatalogLikeCpp> {
    Arc::new(wow_world_core::phasing::PlayerAreaPhaseCatalogLikeCpp::new(
        areas,
        move || {
            let metadata = metadata.lock().ok()?;
            Some(
                metadata
                    .game_event_active_set_like_cpp()
                    .active_event_ids_like_cpp()
                    .map(u32::from)
                    .collect(),
            )
        },
    ))
}

pub(super) fn load_regen_game_tables(
    data_dir: impl AsRef<std::path::Path>,
) -> Result<Arc<wow_data::RegenGameTablesLikeCpp>> {
    Ok(Arc::new(
        wow_data::RegenGameTablesLikeCpp::load(data_dir).context(
            "Failed to load gt/RegenMPPerSpt.txt, gt/RegenHPPerSpt.txt or gt/OCTRegenHP.txt - check DataDir config",
        )?,
    ))
}

/// Application-owned resources used to construct a `WorldSession`.
///
/// The outer world-server callback captures this aggregate; the listener
/// neither receives it nor exposes any field through the `wow-network` API.
pub(super) struct SessionResources {
    pub(super) core: SessionCoreCapabilitiesLikeCpp,
    pub(super) inventory: SessionInventoryCapabilitiesLikeCpp,
    pub(super) player: SessionPlayerCatalogCapabilitiesLikeCpp,
    pub(super) spells: SessionSpellCatalogCapabilitiesLikeCpp,
    pub(super) world: SessionWorldCatalogCapabilitiesLikeCpp,
    pub(super) progression: SessionProgressionCapabilitiesLikeCpp,
    pub(super) runtime: SessionRuntimePolicyCapabilitiesLikeCpp,
    pub(super) realm: SessionRealmCapabilitiesLikeCpp,
}

/// Required process capabilities shared by every admitted session.
pub(super) struct SessionCoreCapabilitiesLikeCpp {
    /// Immutable process-wide opcode registry shared by all constructed sessions.
    pub(super) packet_handlers: Arc<wow_world::session::registry::WorldPacketHandlerRegistry>,
    /// Required immutable capabilities borrowed by the outer driver for one
    /// session pass. Production sessions never retain this aggregate.
    pub(super) handler_catalogs: Arc<wow_world::session::SessionHandlerCatalogsLikeCpp>,
    pub(super) gameobject_template_lifecycle_store:
        Arc<wow_data::GameObjectTemplateLifecycleStoreLikeCpp>,
    /// Complete production persistence graph. Its four nested capabilities
    /// encode the C++ owner boundary and replace the optional resource slots.
    pub(super) persistence: wow_world::session::SessionPersistencePortsLikeCpp,
    /// Process-wide C++ trainer/default-trainer snapshot.
    pub(super) trainer_store: Arc<wow_data::TrainerStoreLikeCpp>,
    pub(super) instance_lock_mgr: Arc<std::sync::RwLock<wow_instances::InstanceLockMgr>>,
}

/// Immutable item, equipment, collection, battle-pet and loot catalogs.
pub(super) struct SessionInventoryCapabilitiesLikeCpp {
    pub(super) currency_types_store: Arc<wow_data::CurrencyTypesStore>,
    pub(super) item_extended_cost_store: Arc<wow_data::ItemExtendedCostStore>,
    pub(super) item_appearance_store: Arc<wow_data::ItemAppearanceStore>,
    pub(super) item_store: Arc<wow_data::ItemStore>,
    pub(super) item_child_equipment_store: Arc<wow_data::ItemChildEquipmentStore>,
    pub(super) item_modified_appearance_store: Arc<wow_data::ItemModifiedAppearanceStore>,
    pub(super) item_search_name_store: Arc<wow_data::ItemSearchNameStore>,
    pub(super) trinity_string_store: Arc<wow_data::TrinityStringStoreLikeCpp>,
    pub(super) heirloom_store: Arc<wow_data::HeirloomStore>,
    pub(super) toy_store: Arc<wow_data::ToyStore>,
    pub(super) combat_ratings_game_table: Arc<wow_data::CombatRatingsGameTableLikeCpp>,
    pub(super) regen_game_tables: Arc<wow_data::RegenGameTablesLikeCpp>,
    pub(super) shield_block_regular_game_table: Arc<wow_data::ShieldBlockRegularGameTableLikeCpp>,
    pub(super) transmog_set_item_store: Arc<wow_data::TransmogSetItemStore>,
    pub(super) item_limit_category_store: Arc<wow_data::ItemLimitCategoryStore>,
    pub(super) item_limit_category_condition_store: Arc<wow_data::ItemLimitCategoryConditionStore>,
    pub(super) player_stats: Arc<wow_data::PlayerStatsStore>,
    pub(super) item_bonus_db2_store: Arc<wow_data::ItemBonusDb2Store>,
    pub(super) pvp_item_store: Arc<wow_data::PvpItemStore>,
    pub(super) item_set_store: Arc<wow_data::ItemSetStore>,
    pub(super) item_set_spell_store: Arc<wow_data::ItemSetSpellStore>,
    pub(super) item_stats_store: Arc<wow_data::ItemStatsStore>,
    pub(super) durability_costs_store: Arc<wow_data::DurabilityCostsStore>,
    pub(super) durability_quality_store: Arc<wow_data::DurabilityQualityStore>,
    pub(super) item_effect_store: Arc<wow_data::ItemEffectStore>,
    pub(super) item_random_suffix_store: Arc<wow_data::ItemRandomSuffixStore>,
    pub(super) item_random_properties_store: Arc<wow_data::ItemRandomPropertiesStore>,
    pub(super) rand_prop_points_store: Arc<wow_data::RandPropPointsStore>,
    pub(super) item_random_enchantment_template_store:
        Arc<wow_data::ItemRandomEnchantmentTemplateStore>,
    pub(super) item_spec_override_store: Arc<wow_data::ItemSpecOverrideStore>,
    pub(super) loot_stores: Arc<wow_loot::LootStores>,
}

impl SessionInventoryCapabilitiesLikeCpp {
    /// Installs the complete immutable inventory/catalog capability as one
    /// composition-root operation. Production startup has already validated
    /// that every member is present before the listener is published.
    pub(super) fn install_into_session_like_cpp(&self, session: &mut WorldSession) {
        session.set_currency_types_store(Arc::clone(&self.currency_types_store));
        session.set_item_extended_cost_store(Arc::clone(&self.item_extended_cost_store));
        session.set_item_store(Arc::clone(&self.item_store));
        session.set_item_child_equipment_store(Arc::clone(&self.item_child_equipment_store));
        session.set_item_appearance_store(Arc::clone(&self.item_appearance_store));
        session
            .set_item_modified_appearance_store(Arc::clone(&self.item_modified_appearance_store));
        session.set_item_search_name_store(Arc::clone(&self.item_search_name_store));
        session.set_trinity_string_store(Arc::clone(&self.trinity_string_store));
        session.set_heirloom_store(Arc::clone(&self.heirloom_store));
        session.set_toy_store(Arc::clone(&self.toy_store));
        session.set_combat_ratings_game_table(Arc::clone(&self.combat_ratings_game_table));
        session.set_regen_game_tables(Arc::clone(&self.regen_game_tables));
        session
            .set_shield_block_regular_game_table(Arc::clone(&self.shield_block_regular_game_table));
        session.set_transmog_set_item_store(Arc::clone(&self.transmog_set_item_store));
        session.set_item_limit_category_store(Arc::clone(&self.item_limit_category_store));
        session.set_item_limit_category_condition_store(Arc::clone(
            &self.item_limit_category_condition_store,
        ));
        session.set_player_stats(Arc::clone(&self.player_stats));
        session.set_item_bonus_db2_store(Arc::clone(&self.item_bonus_db2_store));
        session.set_pvp_item_store(Arc::clone(&self.pvp_item_store));
        session.set_item_set_store(Arc::clone(&self.item_set_store));
        session.set_item_set_spell_store(Arc::clone(&self.item_set_spell_store));
        session.set_item_stats_store(Arc::clone(&self.item_stats_store));
        session.set_durability_costs_store(Arc::clone(&self.durability_costs_store));
        session.set_durability_quality_store(Arc::clone(&self.durability_quality_store));
        session.set_item_effect_store(Arc::clone(&self.item_effect_store));
        session.set_item_random_suffix_store(Arc::clone(&self.item_random_suffix_store));
        session.set_item_random_properties_store(Arc::clone(&self.item_random_properties_store));
        session.set_item_spec_override_store(Arc::clone(&self.item_spec_override_store));
        session.set_rand_prop_points_store(Arc::clone(&self.rand_prop_points_store));
        session.set_item_random_enchantment_template_store(Arc::clone(
            &self.item_random_enchantment_template_store,
        ));
        session.set_loot_stores(Arc::clone(&self.loot_stores));
    }
}

/// Immutable Player creation, condition, stat and skill catalogs.
pub(super) struct SessionPlayerCatalogCapabilitiesLikeCpp {
    pub(super) condition_store: Arc<wow_data::ConditionEntriesByTypeStore>,
    pub(super) player_condition_store: Arc<wow_data::PlayerConditionStore>,
    pub(super) condition_presence_catalog: Arc<wow_data::ConditionPresenceCatalog>,
    pub(super) content_tuning_store: Arc<wow_data::progression_rewards::ContentTuningStore>,
    pub(super) curve_store: Arc<wow_data::progression_rewards::CurveStore>,
    pub(super) curve_point_store: Arc<wow_data::progression_rewards::CurvePointStore>,
    pub(super) scaling_stat_distribution_store:
        Arc<wow_data::progression_rewards::ScalingStatDistributionStore>,
    pub(super) scaling_stat_values_store:
        Arc<wow_data::progression_rewards::ScalingStatValuesStore>,
    pub(super) disable_mgr: Arc<wow_data::DisableMgrLikeCpp>,
    pub(super) difficulty_store: Arc<wow_data::DifficultyStore>,
    pub(super) lock_store: Arc<wow_data::LockStore>,
    pub(super) spell_item_enchantment_store: Arc<wow_data::SpellItemEnchantmentStore>,
    pub(super) spell_item_enchantment_condition_store:
        Arc<wow_data::SpellItemEnchantmentConditionStore>,
    pub(super) gem_properties_store: Arc<wow_data::GemPropertiesStore>,
    pub(super) skill_store: Arc<wow_data::SkillStore>,
    pub(super) trait_definition_store: Arc<wow_data::trait_tree::TraitDefinitionStore>,
    pub(super) trait_tree_skill_line_index:
        Arc<wow_data::trait_tree::TraitTreeSkillLineIndexLikeCpp>,
    pub(super) skill_line_store: Arc<wow_data::SkillLineStore>,
    pub(super) skill_tiers_store: Arc<wow_data::SkillTiersStoreLikeCpp>,
    pub(super) talent_store: Arc<wow_data::TalentStore>,
    pub(super) num_talents_at_level_store:
        Arc<wow_data::progression_rewards::NumTalentsAtLevelStore>,
    pub(super) chr_races_store: Arc<wow_data::character_progression::ChrRacesStore>,
    pub(super) chr_classes_store: Arc<wow_data::character_progression::ChrClassesStore>,
    pub(super) shapeshift_display_links_absent: bool,
    /// C++ `sDB2Manager.GetPowerTypeEntry`: `Unit::EnergizeBySpell` reads the
    /// `UseRegenInterrupt` flag from it and `Player::RegeneratePower` reads the
    /// regen rates (`Unit.cpp:6581-6585`, `Player.cpp:1706`).
    pub(super) power_type_store: Arc<wow_data::character_progression::PowerTypeStore>,
    pub(super) character_creation_catalogs:
        Arc<wow_world::session::CharacterCreationCatalogsLikeCpp>,
}

/// Immutable SpellMgr-style catalogs and audited spell authority.
pub(super) struct SessionSpellCatalogCapabilitiesLikeCpp {
    pub(super) spell_chain_store: Arc<wow_data::SpellChainStoreLikeCpp>,
    pub(super) spell_store: Arc<wow_data::SpellStore>,
    pub(super) serverside_spell_store: Arc<wow_data::ServersideSpellStoreLikeCpp>,
    /// Process-wide immutable acquisition projection composed from the
    /// effective spell metadata sources.
    pub(super) spell_acquisition_catalog: Arc<wow_data::SpellAcquisitionCatalogLikeCpp>,
    /// Startup-audited casts/crafts that the immutable acquisition planner may
    /// execute. Missing authority remains fail-closed in `wow-world`.
    pub(super) spell_acquisition_safe_cast_spell_ids: Arc<std::collections::BTreeSet<u32>>,
    pub(super) spell_acquisition_valid_craft_spell_ids: Arc<std::collections::BTreeSet<u32>>,
    /// Effective world-script bindings retained separately from trainer
    /// authority so spell/aura runtimes can prove a candidate has no C++
    /// script hook.
    pub(super) spell_script_exact_spell_ids: Arc<std::collections::BTreeSet<u32>>,
    pub(super) spell_script_all_rank_root_spell_ids: Arc<std::collections::BTreeSet<u32>>,
    pub(super) legacy_spell_script_spell_ids: Arc<std::collections::BTreeSet<u32>>,
    /// Absolute trigger IDs from rejected `spell_linked_spell` rows. The
    /// validated store cannot prove hook absence for these triggers.
    pub(super) spell_linked_rejected_trigger_spell_ids: Arc<std::collections::BTreeSet<u32>>,
    pub(super) spell_levels_store: Arc<wow_data::SpellLevelsStore>,
    pub(super) spell_category_store: Arc<wow_data::SpellCategoryStore>,
    /// C++ `SpellInfo::SpellFamilyName`/`SpellFamilyFlags` source
    /// (`SpellClassOptions.db2`).
    pub(super) spell_class_options_store: Arc<wow_data::SpellClassOptionsStore>,
    /// C++ `sSpellMgr` label authority (`SpellLabel.db2`), read by
    /// `SpellInfo::HasLabel` for the caster-label damage-taken term.
    pub(super) spell_label_store: Arc<wow_data::SpellLabelStore>,
    pub(super) npc_spell_click_store: Arc<wow_data::NpcSpellClickStoreLikeCpp>,
    pub(super) spell_aura_options_store: Arc<wow_data::SpellAuraOptionsStore>,
    pub(super) spell_aura_restrictions_store: Arc<wow_data::SpellAuraRestrictionsStore>,
    pub(super) spell_target_restrictions_store: Arc<wow_data::SpellTargetRestrictionsStore>,
    pub(super) spell_equipped_items_store: Arc<wow_data::SpellEquippedItemsStore>,
    pub(super) spell_misc_store: Arc<wow_data::SpellMiscStore>,
    pub(super) spell_group_store: Arc<wow_data::SpellGroupStoreLikeCpp>,
    pub(super) spell_group_stack_rule_store: Arc<wow_data::SpellGroupStackRuleStoreLikeCpp>,
    pub(super) spell_linked_store: Arc<wow_data::SpellLinkedStoreLikeCpp>,
    pub(super) spell_pet_aura_store: Arc<wow_data::SpellPetAuraStoreLikeCpp>,
    pub(super) spell_area_store: Arc<wow_data::SpellAreaStoreLikeCpp>,
    pub(super) spell_script_names_store: Arc<wow_data::SpellScriptNamesStoreLikeCpp>,
    pub(super) spell_custom_attribute_store: Arc<wow_data::SpellCustomAttributeStoreLikeCpp>,
    pub(super) spell_learn_skill_store: Arc<wow_data::SpellLearnSkillStoreLikeCpp>,
    pub(super) spell_learn_spell_store: Arc<wow_data::SpellLearnSpellStoreLikeCpp>,
    pub(super) spell_proc_store: Arc<wow_data::SpellProcStoreLikeCpp>,
    pub(super) spell_required_store: Arc<wow_data::SpellRequiredStoreLikeCpp>,
    pub(super) spell_threat_store: Arc<wow_data::SpellThreatStoreLikeCpp>,
    pub(super) spell_duration_store: Arc<wow_data::SpellDurationStore>,
    pub(super) spell_radius_store: Arc<wow_data::SpellRadiusStore>,
    pub(super) summon_properties_store: Arc<wow_data::SummonPropertiesStore>,
    pub(super) spell_range_store: Arc<wow_data::SpellRangeStore>,
    pub(super) spell_target_position_store: Arc<wow_data::SpellTargetPositionStoreLikeCpp>,
    pub(super) movie_store: Arc<wow_data::MovieStore>,
    pub(super) script_name_interner: Arc<wow_data::ScriptNameInternerLikeCpp>,
}

/// Immutable map, area, creature, graveyard, mount, vehicle and phase catalogs.
pub(super) struct SessionWorldCatalogCapabilitiesLikeCpp {
    pub(super) area_table_store: Arc<wow_data::AreaTableStore>,
    pub(super) fishing_base_skill_store: Arc<wow_data::FishingBaseSkillStoreLikeCpp>,
    pub(super) chr_specialization_store: Arc<wow_data::ChrSpecializationStore>,
    pub(super) map_store: Arc<wow_data::MapStore>,
    pub(super) dungeon_encounter_store: Arc<wow_data::DungeonEncounterStore>,
    pub(super) world_safe_loc_store: Arc<wow_data::WorldSafeLocStore>,
    /// C++ `ObjectMgr::GraveyardStore` used by EffectStuck's dead-player repop.
    pub(super) graveyards: Arc<wow_data::GraveyardStore>,
    pub(super) map_difficulty_store: Arc<wow_data::MapDifficultyStore>,
    pub(super) map_difficulty_x_condition_store: Arc<wow_data::MapDifficultyXConditionStore>,
    pub(super) access_requirement_store: Arc<wow_data::AccessRequirementStoreLikeCpp>,
    pub(super) lfg_dungeons_store: Arc<wow_data::LfgDungeonsStore>,
    pub(super) creature_template_lifecycle_store:
        Arc<wow_data::CreatureTemplateLifecycleStoreLikeCpp>,
    pub(super) creature_template_mount_store: Arc<wow_data::CreatureTemplateMountStoreLikeCpp>,
    pub(super) creature_display_info_store: Arc<wow_data::CreatureDisplayInfoStore>,
    pub(super) creature_display_info_extra_store: Arc<wow_data::CreatureDisplayInfoExtraStore>,
    pub(super) gameobject_display_info_store: Arc<wow_data::GameObjectDisplayInfoStore>,
    pub(super) creature_model_info_store: Arc<wow_data::CreatureModelInfoStoreLikeCpp>,
    pub(super) creature_model_data_store: Arc<wow_data::CreatureModelDataStore>,
    pub(super) mount_store: Arc<wow_data::MountStore>,
    pub(super) mount_definition_store: Arc<wow_data::MountDefinitionStoreLikeCpp>,
    pub(super) mount_capability_store: Arc<wow_data::MountCapabilityStore>,
    pub(super) mount_type_x_capability_store: Arc<wow_data::MountTypeXCapabilityStore>,
    pub(super) mount_x_display_store: Arc<wow_data::MountXDisplayStore>,
    pub(super) spell_shapeshift_form_store: Arc<wow_data::SpellShapeshiftFormStore>,
    pub(super) vehicle_store: Arc<wow_data::VehicleStore>,
    pub(super) vehicle_seat_store: Arc<wow_data::VehicleSeatStore>,
    pub(super) vehicle_accessory_store: Arc<wow_data::VehicleAccessoryStoreLikeCpp>,
    pub(super) terrain_swap_store: Arc<wow_data::TerrainSwapStore>,
    pub(super) phase_store: Arc<wow_data::PhaseStore>,
    pub(super) phase_group_store: Arc<wow_data::PhaseGroupStore>,
    pub(super) player_area_phases: Arc<wow_world_core::phasing::PlayerAreaPhaseCatalogLikeCpp>,
    pub(super) taxi_network_catalog: Arc<wow_data::TaxiNetworkCatalogLikeCpp>,
    pub(super) cinematic_sequences_store: Arc<wow_data::CinematicSequencesStore>,
    pub(super) scene_template_store: Arc<wow_data::SceneTemplateStoreLikeCpp>,
    pub(super) scene_script_package_store: Arc<wow_data::Db2IdStore>,
    pub(super) broadcast_text_store: Arc<wow_data::BroadcastTextStore>,
    pub(super) broadcast_text_locale_store: Arc<wow_data::BroadcastTextLocaleStoreLikeCpp>,
    pub(super) liquid_type_store: Arc<wow_data::LiquidTypeStore>,
}

/// Immutable quest and reputation catalogs not yet borrowed by their owning
/// operation. Player-level and exploration XP already travel through the
/// owning progression capability instead of being installed into `WorldSession`.
pub(super) struct SessionProgressionCapabilitiesLikeCpp {
    pub(super) quest_xp_store: Arc<wow_data::quest_xp::QuestXpStore>,
    pub(super) quest_money_reward_store: Arc<wow_data::progression_rewards::QuestMoneyRewardStore>,
    pub(super) quest_store: Arc<wow_data::quest::QuestStore>,
    pub(super) quest_pool_store: Arc<wow_data::quest::QuestPoolStoreLikeCpp>,
    pub(super) char_titles_store: Arc<wow_data::CharTitlesStore>,
    pub(super) quest_v2_store: Arc<wow_data::progression_rewards::QuestV2Store>,
    pub(super) quest_info_store: Arc<wow_data::progression_rewards::QuestInfoStore>,
    pub(super) quest_package_item_store: Arc<wow_data::progression_rewards::QuestPackageItemStore>,
    pub(super) quest_faction_reward_store:
        Arc<wow_data::progression_rewards::QuestFactionRewardStore>,
    pub(super) progression_faction_store: Arc<wow_data::progression_rewards::FactionStore>,
    pub(super) faction_template_store: Arc<wow_data::progression_rewards::FactionTemplateStore>,
    pub(super) friendship_rep_reaction_store:
        Arc<wow_data::progression_rewards::FriendshipRepReactionStore>,
    pub(super) paragon_reputation_store: Arc<wow_data::progression_rewards::ParagonReputationStore>,
    pub(super) reputation_reward_rate_store:
        Arc<wow_data::reputation::ReputationRewardRateStoreLikeCpp>,
    pub(super) creature_onkill_reputation_store:
        Arc<wow_data::reputation::CreatureOnKillReputationStoreLikeCpp>,
    pub(super) reputation_spillover_template_store:
        Arc<wow_data::reputation::RepSpilloverTemplateStoreLikeCpp>,
    pub(super) min_quest_scaled_xp_ratio: u32,
    pub(super) max_player_level_config: u32,
    pub(super) max_primary_trade_skills: u8,
    pub(super) is_pvp_realm: bool,
    pub(super) is_ffa_pvp_realm: bool,
    pub(super) max_recruit_a_friend_bonus_player_level: u32,
    pub(super) max_recruit_a_friend_bonus_player_level_difference: u32,
}

/// Bundled Character-DB runtime persistence ports installed on every `SessionDirectory`.
pub(super) struct RuntimePersistenceAdaptersLikeCpp {
    pub(super) guild: Arc<dyn wow_persistence::GuildPersistencePortLikeCpp>,
    pub(super) arena: Arc<dyn wow_persistence::ArenaTeamPersistencePortLikeCpp>,
    pub(super) pet_stable: Arc<dyn wow_persistence::PetStablePersistencePortLikeCpp>,
    pub(super) bg_data: Arc<dyn wow_persistence::BattlegroundDataPersistencePortLikeCpp>,
    pub(super) achievement_criteria:
        Arc<dyn wow_persistence::AchievementCriteriaPersistencePortLikeCpp>,
    pub(super) glyph_and_pet_talent:
        Arc<dyn wow_persistence::GlyphAndPetTalentPersistencePortLikeCpp>,
    pub(super) calendar_registry: Arc<wow_social::calendar::CalendarRegistryLikeCpp>,
    pub(super) calendar: Arc<dyn wow_persistence::CalendarPersistencePortLikeCpp>,
}

impl RuntimePersistenceAdaptersLikeCpp {
    pub(super) fn from_char_db(char_db: &Arc<wow_database::CharacterDatabase>) -> Self {
        Self {
            guild: Arc::new(wow_database::MariaDbGuildPersistenceAdapterLikeCpp::new(
                Arc::clone(char_db),
            )),
            arena: Arc::new(
                wow_database::MariaDbArenaTeamPersistenceAdapterLikeCpp::new(Arc::clone(char_db)),
            ),
            pet_stable: Arc::new(
                wow_database::MariaDbPetStablePersistenceAdapterLikeCpp::new(Arc::clone(char_db)),
            ),
            bg_data: Arc::new(
                wow_database::MariaDbBattlegroundDataPersistenceAdapterLikeCpp::new(Arc::clone(
                    char_db,
                )),
            ),
            achievement_criteria: Arc::new(
                wow_database::MariaDbAchievementCriteriaAdapterLikeCpp::new(Arc::clone(char_db)),
            ),
            glyph_and_pet_talent: Arc::new(
                wow_database::MariaDbGlyphAndPetTalentPersistenceAdapterLikeCpp::new(Arc::clone(
                    char_db,
                )),
            ),
            calendar_registry: Arc::new(wow_social::calendar::CalendarRegistryLikeCpp::new()),
            calendar: Arc::new(wow_database::MariaDbCalendarPersistenceAdapterLikeCpp::new(
                Arc::clone(char_db),
            )),
        }
    }
}

/// Runtime registries, module seams and immutable world/session policy.
pub(super) struct SessionRuntimePolicyCapabilitiesLikeCpp {
    /// Shared registry of all active player sessions (for broadcast).
    pub(super) player_registry: Arc<PlayerRegistry>,
    /// Session -> world-server bridge for C++ GameEventMgr::HandleQuestComplete.
    pub(super) game_event_quest_complete_tx: flume::Sender<GameEventQuestCompleteCommandLikeCpp>,
    /// Shared registry of all active groups.
    pub(super) group_registry: Arc<GroupRegistry>,
    pub(super) pending_invites: Arc<PendingInvites>,
    pub(super) guild_registry: Arc<wow_social::guild::GuildRegistry>,
    pub(super) channel_registry: Arc<wow_social::channel::ChannelRegistry>,
    pub(super) persistence: RuntimePersistenceAdaptersLikeCpp,
    pub(super) criteria_tree_catalog: Arc<wow_world_core::session::CriteriaTreeCatalogLikeCpp>,
    pub(super) auction_house: Arc<wow_world_core::auction::AuctionHouseMgrLikeCpp>,
    pub(super) loot_drop_rates: LootDropRatesLikeCpp,
    pub(super) reputation_rates: ReputationRatesLikeCpp,
    pub(super) repair_cost_rate: f32,
    /// C++ `RATE_DURABILITY_LOSS_ON_DEATH` fraction (`DurabilityLoss.OnDeath`).
    pub(super) durability_loss_on_death_rate: f32,
    /// C++ `CONFIG_DEATH_*` policy (`Death.*`).
    pub(super) death_policy: wow_world::DeathPolicyLikeCpp,
    /// C++ `CONFIG_GROUP_VISIBILITY` Player visibility policy.
    pub(super) group_visibility_mode: i32,
    /// C++ `CONFIG_STATS_LIMITS_*` caps (`Stats.Limits.*`).
    pub(super) stats_limits: wow_data::StatsLimitsLikeCpp,
    /// C++ `CONFIG_RESET_SCHEDULE_{HOUR,WEEK_DAY}` for instance lock expiry.
    pub(super) reset_schedule: wow_instances::ResetSchedule,
    /// C++ `CONFIG_OFFHAND_CHECK_AT_SPELL_UNLEARN` / `OffhandCheckAtSpellUnlearn`.
    pub(super) offhand_check_at_spell_unlearn: bool,
    /// C++ `CONFIG_ALLOW_TWO_SIDE_INTERACTION_AUCTION` auction-house policy.
    pub(super) allow_two_side_interaction_auction: bool,
    /// C++ `CONFIG_VMAP_INDOOR_CHECK` / `vmap.enableIndoorCheck`.
    pub(super) vmap_indoor_check: bool,
    /// C++ `CONFIG_CAST_UNSTUCK` / `CastUnstuck`.
    pub(super) cast_unstuck_enabled: bool,
    pub(super) quest_low_level_hide_diff: u32,
    pub(super) quest_high_level_hide_diff: u32,
    pub(super) quest_ignore_auto_complete: bool,
    pub(super) quest_ignore_raid: bool,
    pub(super) quest_enable_quest_tracker: bool,
    pub(super) quest_status_keep_abandoned: Option<bool>,
    pub(super) enable_ae_loot: bool,
    /// C++ `CONFIG_EXPANSION`; used by map-entry expansion gates.
    pub(super) server_expansion: u8,
    /// C++ `CONFIG_INSTANCE_IGNORE_RAID` / `Instance.IgnoreRaid`.
    pub(super) instance_ignore_raid: bool,
    /// C++ `CONFIG_INSTANCE_IGNORE_LEVEL` / `Instance.IgnoreLevel`.
    pub(super) instance_ignore_level: bool,
    /// C++ `CONFIG_MAX_INSTANCES_PER_HOUR` / `AccountInstancesPerHour`.
    pub(super) max_instances_per_hour: u32,
    pub(super) packet_spoof_config: PacketSpoofConfigLikeCpp,
    /// C++ `CONFIG_INTERVAL_SAVE` / `PlayerSaveInterval` in milliseconds.
    pub(super) player_save_interval_ms: u32,
}

/// Immutable identity and address snapshot for the selected realm.
pub(super) struct SessionRealmCapabilitiesLikeCpp {
    pub(super) realm_id: u16,
    /// Region from `realmlist.Region`, used in C++ `RealmHandle::GetAddress()`.
    pub(super) realm_region: u8,
    /// Battlegroup/site from `realmlist.Battlegroup`, used in C++ `RealmHandle::GetAddress()`.
    pub(super) realm_battlegroup: u8,
    /// `(RealmHandle::GetAddress(), Name, NormalizedName)` records from the current realm-list snapshot.
    pub(super) realm_names: Arc<Vec<(u32, String, String)>>,
    /// External (public) IP from `realmlist.address`.
    pub(super) realm_external_address: [u8; 4],
    /// Local (LAN) IP from `realmlist.localAddress`.
    pub(super) realm_local_address: [u8; 4],
}

impl SessionCoreCapabilitiesLikeCpp {
    /// Installs the required process capabilities as one composition-root operation.
    pub(super) fn install_into_session_like_cpp(&self, session: &mut WorldSession) {
        session.set_gameobject_template_lifecycle_store(Arc::clone(
            &self.gameobject_template_lifecycle_store,
        ));
        session.set_required_persistence_capabilities_like_cpp(self.persistence.clone());
        session.set_instance_lock_mgr(Arc::clone(&self.instance_lock_mgr));
        session.set_trainer_store_like_cpp(Arc::clone(&self.trainer_store));
    }
}

impl SessionPlayerCatalogCapabilitiesLikeCpp {
    /// Installs this complete capability group after bootstrap construction.
    pub(super) fn install_into_session_like_cpp(&self, session: &mut WorldSession) {
        session.set_condition_store(Arc::clone(&self.condition_store));
        session.set_player_condition_store(Arc::clone(&self.player_condition_store));
        wow_world::session::install_condition_presence_catalog(
            session,
            Arc::clone(&self.condition_presence_catalog),
        );
        session.set_content_tuning_store(Arc::clone(&self.content_tuning_store));
        session.set_curve_store(Arc::clone(&self.curve_store));
        session.set_curve_point_store(Arc::clone(&self.curve_point_store));
        session
            .set_scaling_stat_distribution_store(Arc::clone(&self.scaling_stat_distribution_store));
        session.set_scaling_stat_values_store(Arc::clone(&self.scaling_stat_values_store));
        session.set_disable_mgr(Arc::clone(&self.disable_mgr));
        session.set_difficulty_store(Arc::clone(&self.difficulty_store));
        session.set_lock_store(Arc::clone(&self.lock_store));
        session.set_spell_item_enchantment_store(Arc::clone(&self.spell_item_enchantment_store));
        session.set_spell_item_enchantment_condition_store(Arc::clone(
            &self.spell_item_enchantment_condition_store,
        ));
        session.set_gem_properties_store(Arc::clone(&self.gem_properties_store));
        session.set_skill_store(Arc::clone(&self.skill_store));
        session.set_trait_definition_store(Arc::clone(&self.trait_definition_store));
        session.set_trait_tree_skill_line_index(Arc::clone(&self.trait_tree_skill_line_index));
        session.set_skill_line_store(Arc::clone(&self.skill_line_store));
        session.set_skill_tiers_store(Arc::clone(&self.skill_tiers_store));
        session.set_talent_store(Arc::clone(&self.talent_store));
        session.set_num_talents_at_level_store(Arc::clone(&self.num_talents_at_level_store));
        session.set_chr_races_store(Arc::clone(&self.chr_races_store));
        session.set_chr_classes_store(Arc::clone(&self.chr_classes_store));
        session.set_shapeshift_display_links_absent(self.shapeshift_display_links_absent);
        session.set_power_type_store(Arc::clone(&self.power_type_store));
        session.set_character_creation_catalogs_like_cpp(Arc::clone(
            &self.character_creation_catalogs,
        ));
    }
}

impl SessionSpellCatalogCapabilitiesLikeCpp {
    /// Installs this complete capability group after bootstrap construction.
    pub(super) fn install_into_session_like_cpp(&self, session: &mut WorldSession) {
        session.set_spell_store(Arc::clone(&self.spell_store));
        wow_world::session::install_serverside_spell_catalog(
            session,
            Arc::clone(&self.serverside_spell_store),
        );
        session.set_spell_acquisition_catalog(Arc::clone(&self.spell_acquisition_catalog));
        session.set_spell_acquisition_static_authority_like_cpp(
            self.spell_acquisition_safe_cast_spell_ids.iter().copied(),
            self.spell_acquisition_valid_craft_spell_ids.iter().copied(),
        );
        session.set_spell_runtime_script_authority_like_cpp(
            Arc::clone(&self.spell_script_exact_spell_ids),
            Arc::clone(&self.spell_script_all_rank_root_spell_ids),
            Arc::clone(&self.legacy_spell_script_spell_ids),
            Arc::clone(&self.spell_linked_rejected_trigger_spell_ids),
        );
        session.set_spell_levels_store(Arc::clone(&self.spell_levels_store));
        session.set_spell_chain_store(Arc::clone(&self.spell_chain_store));
        session.set_spell_category_store(Arc::clone(&self.spell_category_store));
        session.set_spell_class_options_store(Arc::clone(&self.spell_class_options_store));
        session.set_spell_label_store(Arc::clone(&self.spell_label_store));
        session.set_npc_spell_click_store(Arc::clone(&self.npc_spell_click_store));
        session.set_spell_aura_options_store(Arc::clone(&self.spell_aura_options_store));
        session.set_spell_aura_restrictions_store(Arc::clone(&self.spell_aura_restrictions_store));
        session
            .set_spell_target_restrictions_store(Arc::clone(&self.spell_target_restrictions_store));
        session.set_spell_equipped_items_store(Arc::clone(&self.spell_equipped_items_store));
        session.set_spell_misc_store(Arc::clone(&self.spell_misc_store));
        session.set_spell_group_store(Arc::clone(&self.spell_group_store));
        session.set_spell_group_stack_rule_store(Arc::clone(&self.spell_group_stack_rule_store));
        session.set_spell_linked_store(Arc::clone(&self.spell_linked_store));
        session.set_spell_pet_aura_store(Arc::clone(&self.spell_pet_aura_store));
        session.set_spell_area_store(Arc::clone(&self.spell_area_store));
        wow_world::install_spell_script_names_store_like_cpp(
            session,
            Arc::clone(&self.spell_script_names_store),
        );
        session.set_spell_custom_attribute_store(Arc::clone(&self.spell_custom_attribute_store));
        session.set_spell_learn_skill_store(Arc::clone(&self.spell_learn_skill_store));
        session.set_spell_learn_spell_store(Arc::clone(&self.spell_learn_spell_store));
        session.set_spell_proc_store(Arc::clone(&self.spell_proc_store));
        session.set_spell_required_store(Arc::clone(&self.spell_required_store));
        session.set_spell_threat_store(Arc::clone(&self.spell_threat_store));
        session.set_spell_duration_store(Arc::clone(&self.spell_duration_store));
        session.set_spell_radius_store(Arc::clone(&self.spell_radius_store));
        wow_world::install_summon_properties_store_like_cpp(
            session,
            Arc::clone(&self.summon_properties_store),
        );
        session.set_spell_range_store(Arc::clone(&self.spell_range_store));
        session.set_spell_target_position_store(Arc::clone(&self.spell_target_position_store));
        session.set_movie_store(Arc::clone(&self.movie_store));
        session.set_script_name_interner(Arc::clone(&self.script_name_interner));
    }
}

impl SessionWorldCatalogCapabilitiesLikeCpp {
    /// Installs this complete capability group after bootstrap construction.
    pub(super) fn install_into_session_like_cpp(&self, session: &mut WorldSession) {
        session.set_area_table_store(Arc::clone(&self.area_table_store));
        session.set_fishing_base_skill_store(Arc::clone(&self.fishing_base_skill_store));
        session.set_chr_specialization_store(Arc::clone(&self.chr_specialization_store));
        session.set_map_store(Arc::clone(&self.map_store));
        session.set_dungeon_encounter_store(Arc::clone(&self.dungeon_encounter_store));
        session.set_world_safe_loc_store_like_cpp(Arc::clone(&self.world_safe_loc_store));
        session.set_graveyard_store(Arc::clone(&self.graveyards));
        session.set_map_difficulty_store(Arc::clone(&self.map_difficulty_store));
        session.set_map_difficulty_x_condition_store(Arc::clone(
            &self.map_difficulty_x_condition_store,
        ));
        session.set_access_requirement_store(Arc::clone(&self.access_requirement_store));
        session.set_lfg_dungeons_store(Arc::clone(&self.lfg_dungeons_store));
        session.set_creature_template_lifecycle_store_like_cpp(Arc::clone(
            &self.creature_template_lifecycle_store,
        ));
        session.set_creature_template_mount_store(Arc::clone(&self.creature_template_mount_store));
        session.set_creature_display_info_store(Arc::clone(&self.creature_display_info_store));
        session.set_creature_display_info_extra_store(Arc::clone(
            &self.creature_display_info_extra_store,
        ));
        session.set_gameobject_display_info_store(Arc::clone(&self.gameobject_display_info_store));
        session.set_creature_model_info_store(Arc::clone(&self.creature_model_info_store));
        session.set_creature_model_data_store(Arc::clone(&self.creature_model_data_store));
        session.set_mount_store(Arc::clone(&self.mount_store));
        session.set_mount_definition_store_like_cpp(Arc::clone(&self.mount_definition_store));
        session.set_mount_capability_store(Arc::clone(&self.mount_capability_store));
        session.set_mount_type_x_capability_store(Arc::clone(&self.mount_type_x_capability_store));
        session.set_mount_x_display_store(Arc::clone(&self.mount_x_display_store));
        session.set_spell_shapeshift_form_store(Arc::clone(&self.spell_shapeshift_form_store));
        session.set_vehicle_store(Arc::clone(&self.vehicle_store));
        session.set_vehicle_seat_store(Arc::clone(&self.vehicle_seat_store));
        session.set_vehicle_accessory_store(Arc::clone(&self.vehicle_accessory_store));
        session.set_terrain_swap_store(Arc::clone(&self.terrain_swap_store));
        session.set_phase_store(Arc::clone(&self.phase_store));
        session.set_phase_group_store(Arc::clone(&self.phase_group_store));
        session.set_player_area_phases_like_cpp(Arc::clone(&self.player_area_phases));
        wow_world::session::install_taxi_network_catalog(
            session,
            Arc::clone(&self.taxi_network_catalog),
        );
        wow_world::session::install_cinematic_sequences_store(
            session,
            Arc::clone(&self.cinematic_sequences_store),
        );
        wow_world::install_scene_stores_like_cpp(
            session,
            Arc::clone(&self.scene_template_store),
            Arc::clone(&self.scene_script_package_store),
        );
        wow_world::install_broadcast_text_stores_like_cpp(
            session,
            Some(Arc::clone(&self.broadcast_text_store)),
            Arc::clone(&self.broadcast_text_locale_store),
        );
        wow_world::install_liquid_type_store_like_cpp(
            session,
            Some(Arc::clone(&self.liquid_type_store)),
        );
    }
}

impl SessionProgressionCapabilitiesLikeCpp {
    pub(super) fn install_into_session_like_cpp(&self, session: &mut WorldSession) {
        session.set_quest_xp_store(Arc::clone(&self.quest_xp_store));
        session.set_quest_money_reward_store(Arc::clone(&self.quest_money_reward_store));
        session.set_quest_store(Arc::clone(&self.quest_store));
        wow_world::install_quest_pool_store_like_cpp(session, Arc::clone(&self.quest_pool_store));
        wow_world::install_char_titles_store_like_cpp(session, Arc::clone(&self.char_titles_store));
        session.set_quest_v2_store(Arc::clone(&self.quest_v2_store));
        session.set_quest_info_store(Arc::clone(&self.quest_info_store));
        session.set_quest_package_item_store(Arc::clone(&self.quest_package_item_store));
        session.set_quest_faction_reward_store(Arc::clone(&self.quest_faction_reward_store));
        session.set_faction_store(Arc::clone(&self.progression_faction_store));
        session.set_faction_template_store(Arc::clone(&self.faction_template_store));
        session.set_friendship_rep_reaction_store(Arc::clone(&self.friendship_rep_reaction_store));
        session.set_paragon_reputation_store(Arc::clone(&self.paragon_reputation_store));
        session.set_reputation_reward_rate_store(Arc::clone(&self.reputation_reward_rate_store));
        session.set_creature_onkill_reputation_store(Arc::clone(
            &self.creature_onkill_reputation_store,
        ));
        session.set_reputation_spillover_template_store(Arc::clone(
            &self.reputation_spillover_template_store,
        ));
        session.set_min_quest_scaled_xp_ratio_like_cpp(self.min_quest_scaled_xp_ratio);
        session.set_max_player_level_config_like_cpp(self.max_player_level_config);
        session.set_max_primary_trade_skills_like_cpp(self.max_primary_trade_skills);
        session.set_pvp_realm_like_cpp(self.is_pvp_realm);
        session.set_ffa_pvp_realm_like_cpp(self.is_ffa_pvp_realm);
        session.set_recruit_a_friend_xp_config_like_cpp(
            self.max_recruit_a_friend_bonus_player_level,
            self.max_recruit_a_friend_bonus_player_level_difference,
        );
    }
}

impl SessionRuntimePolicyCapabilitiesLikeCpp {
    /// Installs this complete capability group after bootstrap construction.
    pub(super) fn install_into_session_like_cpp(
        &self,
        session: &mut WorldSession,
        socket_timeouts: SocketTimeoutsLikeCpp,
    ) {
        session.set_quest_low_level_hide_diff_like_cpp(self.quest_low_level_hide_diff);
        session.set_quest_high_level_hide_diff_like_cpp(self.quest_high_level_hide_diff);
        session.set_quest_status_save_policy_like_cpp(
            self.quest_ignore_auto_complete,
            self.quest_status_keep_abandoned,
        );
        session.set_quest_ignore_raid_like_cpp(self.quest_ignore_raid);
        session.set_quest_enable_quest_tracker_like_cpp(self.quest_enable_quest_tracker);
        session.set_player_registry(Arc::clone(&self.player_registry));
        session.set_game_event_quest_complete_sender_like_cpp(
            self.game_event_quest_complete_tx.clone(),
        );
        session.set_loot_drop_rates_like_cpp(self.loot_drop_rates);
        session.set_reputation_rates_like_cpp(self.reputation_rates);
        session.set_repair_cost_rate_like_cpp(self.repair_cost_rate);
        session.set_durability_loss_on_death_rate_like_cpp(self.durability_loss_on_death_rate);
        session.set_death_policy_like_cpp(self.death_policy);
        session.set_group_visibility_mode(self.group_visibility_mode);
        session.set_stats_limits_like_cpp(self.stats_limits);
        session.set_reset_schedule_like_cpp(self.reset_schedule);
        session.set_offhand_check_at_spell_unlearn_like_cpp(self.offhand_check_at_spell_unlearn);
        session.set_allow_two_side_interaction_auction_like_cpp(
            self.allow_two_side_interaction_auction,
        );
        session.set_vmap_indoor_check_like_cpp(self.vmap_indoor_check);
        session.set_cast_unstuck_enabled_like_cpp(self.cast_unstuck_enabled);
        session.set_enable_ae_loot_like_cpp(self.enable_ae_loot);
        session.set_server_expansion_like_cpp(self.server_expansion);
        session.set_instance_ignore_raid_like_cpp(self.instance_ignore_raid);
        session.set_instance_ignore_level_like_cpp(self.instance_ignore_level);
        session.set_max_instances_per_hour_like_cpp(self.max_instances_per_hour);
        session.set_socket_timeouts_like_cpp(socket_timeouts);
        session.set_packet_spoof_config_like_cpp(self.packet_spoof_config);
        session.set_player_save_interval_ms_like_cpp(self.player_save_interval_ms);
        session.set_group_registry(
            Arc::clone(&self.group_registry),
            Arc::clone(&self.pending_invites),
        );
        let dir = &mut wow_world_core::session::SessionHubHostLikeCpp::core_mut(session).directory;
        dir.guild_registry = Some(Arc::clone(&self.guild_registry));
        dir.channel_registry = Some(Arc::clone(&self.channel_registry));
        dir.guild_persistence = Some(Arc::clone(&self.persistence.guild));
        dir.arena_persistence = Some(Arc::clone(&self.persistence.arena));
        dir.pet_stable_persistence = Some(Arc::clone(&self.persistence.pet_stable));
        dir.bg_data_persistence = Some(Arc::clone(&self.persistence.bg_data));
        dir.achievement_criteria_persistence =
            Some(Arc::clone(&self.persistence.achievement_criteria));
        dir.glyph_and_pet_talent_persistence =
            Some(Arc::clone(&self.persistence.glyph_and_pet_talent));
        dir.calendar_registry = Some(Arc::clone(&self.persistence.calendar_registry));
        dir.calendar_persistence = Some(Arc::clone(&self.persistence.calendar));
        dir.criteria_tree_catalog = Some(Arc::clone(&self.criteria_tree_catalog));
        dir.auction_house = Some(Arc::clone(&self.auction_house));
    }
}

impl SessionRealmCapabilitiesLikeCpp {
    /// Installs this complete capability group after bootstrap construction.
    pub(super) fn install_into_session_like_cpp(&self, session: &mut WorldSession) {
        session.set_realm_handle_like_cpp(self.realm_region, self.realm_battlegroup, self.realm_id);
        session.set_realm_names_like_cpp(self.realm_names.iter().cloned());
    }
}
