// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Game data file readers (DB2/WDC4).

pub mod access_requirement;
pub mod area;
pub mod area_trigger;
pub mod area_trigger_template;
pub mod artifact_azerite;
pub mod battle_pet_selection;
pub mod battlemaster_list;
pub mod character_progression;
pub mod chr_specialization;
pub mod condition_attachments;
pub mod condition_presence;
pub mod conditions;
pub mod creature;
pub mod broadcast_text_locales;
pub mod creature_text;
pub mod currency;
pub mod db2_hotfix;
pub mod db2_id_store;
pub mod difficulty;
pub mod disable_mgr;
pub mod dungeon_encounter;
pub mod entities_movement;
pub mod event_scripts;
pub mod faction_change;
pub mod game_tables;
pub mod game_tele;
pub mod gameobject_template;
pub mod gossip;
pub mod graveyard;
pub mod hotfix_cache;
pub mod import_price;
pub mod item;
pub mod jump_charge;
pub mod lfg;
pub mod lock;
pub mod mail;
pub mod map;
pub mod maps_world;
pub mod misc_generated;
pub mod mount;
pub mod phase;
pub mod phasing;
pub mod player;
pub mod poi;
pub mod progression_rewards;
pub mod quest;
pub mod quest_item;
pub mod quest_xp;
pub mod rand_prop_points;
pub mod rbac;
pub mod reputation;
pub mod reserved_names;
pub mod conversation;
pub mod creature_summon_groups;
pub mod scene_template;
pub mod script_name;
pub mod skill;
pub mod skill_talent;
pub mod spawn_group;
pub mod spell;
pub mod spell_acquisition;
pub mod spell_click;
pub mod spell_db2;
mod spell_info_keys;
pub mod spell_item_enchantment;
pub mod taxi_network;
pub mod terrain_swap;
pub mod trainer;
pub mod trait_tree;
pub mod transport_animation;
pub mod trinity_string;
pub mod ui_map;
pub mod unit_condition;
pub mod vehicle;
pub mod vendor;
pub mod wdc4;
pub mod world;
pub mod xp;

pub use access_requirement::{
    AccessRequirementLikeCpp, AccessRequirementLoadOutcomeLikeCpp,
    AccessRequirementLoadReportLikeCpp, AccessRequirementRowLikeCpp, AccessRequirementStoreLikeCpp,
};
pub use area::{
    AREA_FLAG_ALLIANCE_RESTING_LIKE_CPP, AREA_FLAG_ALLOW_DUELING_LIKE_CPP,
    AREA_FLAG_FORCE_INDOORS_LIKE_CPP, AREA_FLAG_FORCE_OUTDOORS_LIKE_CPP,
    AREA_FLAG_ALLOW_HEARTH_AND_RESURRECT_FROM_AREA_LIKE_CPP, AREA_FLAG_HORDE_RESTING_LIKE_CPP,
    AREA_FLAG_LINKED_CHAT_LIKE_CPP, AREA_FLAG_NO_PVP_LIKE_CPP, AreaTableEntry, AreaTableStore,
    FishingBaseSkillRowLikeCpp, FishingBaseSkillStoreLikeCpp,
};
pub use area_trigger::{
    AreaTriggerData, AreaTriggerDestinationRowLikeCpp, AreaTriggerScriptLoadOutcomeLikeCpp,
    AreaTriggerScriptLoadReportLikeCpp, AreaTriggerScriptRowLikeCpp, AreaTriggerScriptStoreLikeCpp,
    AreaTriggerStore, AreaTriggerTeleport, AreaTriggerTeleportLoadOutcomeLikeCpp,
    AreaTriggerTeleportLoadReportLikeCpp, AreaTriggerTeleportRowLikeCpp,
    AreaTriggerTeleportStoreLikeCpp, QuestAreaTriggerLoadOutcomeLikeCpp,
    QuestAreaTriggerLoadReportLikeCpp, QuestAreaTriggerRowLikeCpp, QuestAreaTriggerStoreLikeCpp,
    TavernAreaTriggerLoadOutcomeLikeCpp, TavernAreaTriggerLoadReportLikeCpp,
    TavernAreaTriggerStoreLikeCpp, TriggerShape, load_area_triggers,
};
pub use area_trigger_template::{
    AreaTriggerActionLikeCpp, AreaTriggerCreatePropertiesLikeCpp,
    AreaTriggerCreatePropertiesOrbitRowLikeCpp, AreaTriggerCreatePropertiesRowLikeCpp,
    AreaTriggerCurveFieldLikeCpp, AreaTriggerIdLikeCpp, AreaTriggerOrbitFloatFieldLikeCpp,
    AreaTriggerOrbitInfoLikeCpp, AreaTriggerPolygonVertexRowLikeCpp, AreaTriggerPosition2LikeCpp,
    AreaTriggerPosition3LikeCpp, AreaTriggerShapeInfoLikeCpp, AreaTriggerSplinePointRowLikeCpp,
    AreaTriggerTemplateActionRowLikeCpp, AreaTriggerTemplateLikeCpp,
    AreaTriggerTemplateLoadOutcomeLikeCpp, AreaTriggerTemplateLoadReportLikeCpp,
    AreaTriggerTemplateRowLikeCpp, AreaTriggerTemplateStore,
};
pub use battlemaster_list::{
    BATTLEGROUND_AA_LIKE_CPP, BATTLEGROUND_AB_LIKE_CPP, BATTLEGROUND_AV_LIKE_CPP,
    BATTLEGROUND_BFG_LIKE_CPP, BATTLEGROUND_EY_LIKE_CPP, BATTLEGROUND_IC_LIKE_CPP,
    BATTLEGROUND_RB_LIKE_CPP, BATTLEGROUND_SA_LIKE_CPP, BATTLEGROUND_TP_LIKE_CPP,
    BATTLEGROUND_TYPE_NONE_LIKE_CPP, BATTLEGROUND_WS_LIKE_CPP,
    BATTLEMASTER_LIST_FLAG_INTERNAL_ONLY_LIKE_CPP, BattlemasterListEntry,
    BattlemasterListQueueMetaLikeCpp, BattlemasterListStore, HOLIDAY_CALL_TO_ARMS_AB_LIKE_CPP,
    default_battlemaster_queue_meta_like_cpp, HOLIDAY_CALL_TO_ARMS_AV_LIKE_CPP,
    HOLIDAY_CALL_TO_ARMS_BG_LIKE_CPP, HOLIDAY_CALL_TO_ARMS_ES_LIKE_CPP,
    HOLIDAY_CALL_TO_ARMS_IC_LIKE_CPP, HOLIDAY_CALL_TO_ARMS_SA_LIKE_CPP,
    HOLIDAY_CALL_TO_ARMS_TP_LIKE_CPP, HOLIDAY_CALL_TO_ARMS_WG_LIKE_CPP, HOLIDAY_NONE_LIKE_CPP,
    HolidayWorldStateLookupLikeCpp, MAP_ARENA_LIKE_CPP, MAP_BATTLEGROUND_LIKE_CPP,
    weekend_holiday_id_to_bg_type_like_cpp,
};
pub use character_progression::{CharTitlesEntry, CharTitlesStore};
pub use chr_specialization::{ChrSpecializationEntry, ChrSpecializationStore};
pub use condition_attachments::{
    ConditionAttachmentReportLikeCpp, attach_loaded_conditions_like_cpp,
};
pub use condition_presence::{ConditionPresenceCatalog, ConditionPresenceCatalogFiles};
pub use conditions::{
    Condition, ConditionContainer, ConditionEntriesByTypeStore, ConditionId, ConditionLoadReport,
    ConditionsByEntryMap, ConditionsReference,
};
pub use creature::{
    CREATURE_CURRENT_EXPANSION_LIKE_CPP, CREATURE_EXPANSION_LEVEL_CURRENT_LIKE_CPP,
    CreatureAddonRowLikeCpp, CreatureAddonStoreLikeCpp, CreatureBaseStatsRecordLikeCpp,
    CreatureBaseStatsStoreLikeCpp, CreatureClassificationDamageRatesLikeCpp,
    CreatureClassificationHealthRatesLikeCpp, CreatureDifficultyRecordLikeCpp,
    CreatureDifficultyStoreLikeCpp, CreatureModelSelectionRandomLikeCpp,
    CreatureTemplateClassificationStoreLikeCpp, CreatureTemplateLifecycleModelLikeCpp,
    CreatureTemplateLifecycleRecordLikeCpp, CreatureTemplateLifecycleStoreLikeCpp,
    CreatureTemplateMountEntryLikeCpp, CreatureTemplateMountModelLikeCpp,
    CreatureTemplateMountStoreLikeCpp, CreatureTemplateSparringStoreLikeCpp,
    MAX_CREATURE_SPELLS_LIKE_CPP,
};
pub use creature::{
    CreatureDisplayInfoEntry, CreatureDisplayInfoStore, CreatureModelDataEntry,
    CreatureModelDataStore, DEFAULT_COLLISION_HEIGHT_LIKE_CPP, unit_collision_height_like_cpp,
};
pub use creature::{
    CreatureEquipmentInfoLikeCpp, CreatureEquipmentItemLikeCpp, CreatureEquipmentRowLikeCpp,
    CreatureEquipmentStoreLikeCpp,
};
pub use creature::{
    CreatureModelInfoLikeCpp, CreatureModelInfoRowLikeCpp, CreatureModelInfoStoreLikeCpp,
};
pub use broadcast_text_locales::{
    BroadcastTextLocaleStoreLikeCpp, resolve_broadcast_text_value_like_cpp,
};
pub use creature_text::{
    CreatureTextEntryLikeCpp, CreatureTextRangeLikeCpp, CreatureTextStoreLikeCpp,
    DEFAULT_LISTEN_RANGE_SAY_LIKE_CPP, DEFAULT_LISTEN_RANGE_TEXTEMOTE_LIKE_CPP,
    DEFAULT_LISTEN_RANGE_YELL_LIKE_CPP, SMART_ACTION_TALK_LIKE_CPP, SMART_EVENT_AGGRO_LIKE_CPP,
    SMART_EVENT_DEATH_LIKE_CPP, SMART_EVENT_EVADE_LIKE_CPP, SMART_EVENT_JUST_CREATED_LIKE_CPP,
    SMART_EVENT_JUST_SUMMONED_LIKE_CPP, SMART_EVENT_RESPAWN_LIKE_CPP,
    SMART_SCRIPT_TYPE_CREATURE_LIKE_CPP, SmartTalkBindingLikeCpp, SmartTalkCatalogLikeCpp,
    SmartTalkTriggerKindLikeCpp, SoundKitPlayTypeLikeCpp,
};
pub use currency::{CurrencyTypesEntry, CurrencyTypesStore};
pub use db2_hotfix::Db2HotfixRemovalStoreLikeCpp;
pub use db2_id_store::Db2IdStore;
pub use difficulty::{DifficultyEntry, DifficultyStore};
pub use disable_mgr::{
    CreatureSpellDisableDecisionLikeCpp, DISABLE_TYPE_BATTLEGROUND, DISABLE_TYPE_CRITERIA,
    DISABLE_TYPE_LFG_MAP, DISABLE_TYPE_MAP, DISABLE_TYPE_MMAP, DISABLE_TYPE_OUTDOORPVP,
    DISABLE_TYPE_QUEST, DISABLE_TYPE_SPELL, DISABLE_TYPE_VMAP, DisableDbRowLikeCpp,
    DisableLoadReportLikeCpp, DisableMgrLikeCpp, DisableMgrRefsLikeCpp,
    DisableWorldObjectRefLikeCpp, SPELL_DISABLE_CREATURE,
};
pub use dungeon_encounter::{DungeonEncounterEntry, DungeonEncounterStore};
pub use entities_movement::{
    AnimKitEntry, AnimKitStore, AnimationDataEntry, AnimationDataStore,
    CreatureDisplayInfoExtraEntry, CreatureDisplayInfoExtraStore, CreatureFamilyEntry,
    CreatureFamilyStore, CreatureTypeEntry, CreatureTypeStore, Db2Pos3, DestructibleModelDataEntry,
    DestructibleModelDataStore, EmotesEntry, EmotesStore, EmotesTextEntry, EmotesTextSoundEntry,
    EmotesTextSoundStore, EmotesTextStore, GameObjectArtKitEntry, GameObjectArtKitStore,
    GameObjectDisplayInfoEntry, GameObjectDisplayInfoStore, GameObjectsEntry, GameObjectsStore,
    UnitConditionEntry, UnitConditionStore, UnitPowerBarEntry, UnitPowerBarStore,
};
pub use event_scripts::{
    EventScriptStepLikeCpp, EventScriptStoreLikeCpp, ScriptCommandLikeCpp,
    SpellScriptStoreLikeCpp, pack_spell_script_key_like_cpp,
};
pub use faction_change::{
    FactionChangeItemTemplateLikeCpp, FactionChangeLoadOutcomeLikeCpp,
    FactionChangeLoadReportLikeCpp, FactionChangePairKindLikeCpp, FactionChangePairRowLikeCpp,
    FactionChangeSideLikeCpp, FactionChangeStoreLikeCpp, FactionChangeValidationErrorLikeCpp,
};
pub use game_tables::{
    BaseMpEntryLikeCpp, BaseMpGameTableLikeCpp, BattlePetXpEntryLikeCpp,
    BattlePetXpGameTableLikeCpp, CombatRatingsEntryLikeCpp, CombatRatingsGameTableLikeCpp,
    OctRegenHpEntryLikeCpp, OctRegenHpGameTableLikeCpp, REGEN_CLASS_COLUMN_COUNT,
    RegenGameTablesLikeCpp, RegenHpPerSptEntryLikeCpp, RegenHpPerSptGameTableLikeCpp,
    RegenMpPerSptEntryLikeCpp, RegenMpPerSptGameTableLikeCpp, ShieldBlockRegularEntryLikeCpp,
    ShieldBlockRegularGameTableLikeCpp, battle_pet_xp_per_level_like_cpp,
    combat_rating_column_for_rating_like_cpp, combat_rating_multiplier_like_cpp,
    shield_block_regular_column_for_quality_like_cpp,
};
pub use game_tele::{
    GameTeleLikeCpp, GameTeleLoadOutcomeLikeCpp, GameTeleLoadReportLikeCpp, GameTeleRowLikeCpp,
    GameTeleStoreLikeCpp,
};
pub use gameobject_template::{
    GameObjectForQuestStoreLikeCpp, GameObjectOverrideLifecycleRecordLikeCpp,
    GameObjectOverrideLifecycleStoreLikeCpp, GameObjectTemplateAddonLifecycleRecordLikeCpp,
    GameObjectTemplateLifecycleRecordLikeCpp, GameObjectTemplateLifecycleStoreLikeCpp,
    gameobject_template_lifecycle_record_like_cpp,
};
pub use gossip::{
    GossipConditionAttachmentReport, GossipLoadReport, GossipMenu, GossipMenuAddonRowLikeCpp,
    GossipMenuItem, GossipMenuItemsLocaleRowLikeCpp, GossipMenuRowLikeCpp, GossipStore,
};
pub use graveyard::{
    ALLIANCE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP, GraveyardConditionAttachmentReport, GraveyardData,
    GraveyardLoadReport, GraveyardLookupContextLikeCpp, GraveyardStore, GraveyardZoneRow,
    HORDE_GRAVEYARD_SAFE_LOC_ID_LIKE_CPP, TEAM_ALLIANCE_LIKE_CPP, TEAM_HORDE_LIKE_CPP,
};
pub use hotfix_cache::{
    HotfixBlobCache, HotfixId, HotfixRecord, HotfixRecordStatus, build_hotfix_blob_cache,
    hotfix_locale_mask,
};
pub use import_price::{
    ImportPriceArmorEntry, ImportPriceArmorStore, ImportPriceQualityEntry, ImportPriceQualityStore,
    ImportPriceShieldEntry, ImportPriceShieldStore, ImportPriceStores, ImportPriceWeaponEntry,
    ImportPriceWeaponStore,
};
pub use item::{
    ArmorLocationEntry, ArmorLocationStore, DurabilityCostsEntry, DurabilityCostsStore,
    DurabilityQualityEntry, DurabilityQualityStore, ItemArmorQualityEntry, ItemArmorQualityStore,
    ItemArmorShieldEntry, ItemArmorShieldStore, ItemArmorTotalEntry, ItemArmorTotalStore,
    ItemBagFamilyEntry, ItemBagFamilyStore, ItemChildEquipmentEntry, ItemChildEquipmentStore,
    ItemDamageAmmoStore, ItemDamageEntry, ItemDamageOneHandCasterStore, ItemDamageOneHandStore,
    ItemDamageTwoHandCasterStore, ItemDamageTwoHandStore, ItemEffectEntry, ItemEffectStore,
};
pub use item::{
    BATTLE_PET_SPECIES_FLAG_CANT_BATTLE_LIKE_CPP,
    BATTLE_PET_SPECIES_FLAG_LEGACY_ACCOUNT_UNIQUE_LIKE_CPP,
    BATTLE_PET_SPECIES_FLAG_NOT_ACCOUNT_WIDE_LIKE_CPP,
    BATTLE_PET_SPECIES_FLAG_NOT_TRADABLE_LIKE_CPP, BATTLE_PET_SPECIES_FLAG_WELL_KNOWN_LIKE_CPP,
    BATTLE_PET_STATE_STAT_POWER_LIKE_CPP, BATTLE_PET_STATE_STAT_SPEED_LIKE_CPP,
    BATTLE_PET_STATE_STAT_STAMINA_LIKE_CPP, BattlePetBreedQualityEntry, BattlePetBreedQualityStore,
    BattlePetBreedStateEntry, BattlePetBreedStateStore, BattlePetCalculatedStatsLikeCpp,
    BattlePetSpeciesEntry, BattlePetSpeciesStateEntry, BattlePetSpeciesStateStore,
    BattlePetSpeciesStore, HeirloomEntry, HeirloomStore, ToyEntry, ToyStore, TransmogSetEntry,
    TransmogSetItemEntry, TransmogSetItemStore, TransmogSetStore,
    calculate_battle_pet_stats_like_cpp,
};
pub use item::{BankBagSlotPricesEntry, BankBagSlotPricesStore};
pub use item::{ItemAppearanceEntry, ItemAppearanceStore};
pub use item::{
    ItemBonusDb2Entry, ItemBonusDb2Store, ItemBonusListLevelDeltaEntry,
    ItemBonusListLevelDeltaStore, ItemBonusTreeNodeEntry, ItemBonusTreeNodeStore,
    ItemContextPickerEntry, ItemContextPickerStore, ItemLevelSelectorEntry,
    ItemLevelSelectorQualityEntry, ItemLevelSelectorQualitySetEntry,
    ItemLevelSelectorQualitySetStore, ItemLevelSelectorQualityStore, ItemLevelSelectorStore,
    ItemLimitCategoryConditionEntry, ItemLimitCategoryConditionStore, ItemLimitCategoryEntry,
    ItemLimitCategoryStore, ItemModifiedAppearanceExtraEntry, ItemModifiedAppearanceExtraStore,
    ItemNameDescriptionEntry, ItemNameDescriptionStore, ItemSearchNameEntry, ItemSearchNameStore,
    ItemSetEntry, ItemSetSpellEntry, ItemSetSpellStore, ItemSetStore, ItemSpecEntry,
    ItemSpecOverrideEntry, ItemSpecOverrideStore, ItemSpecStore, ItemXBonusTreeEntry,
    ItemXBonusTreeStore,
};
pub use item::{ItemClassEntry, ItemClassStore};
pub use item::{ItemCurrencyCostEntry, ItemCurrencyCostStore};
pub use item::{ItemDisenchantLootEntry, ItemDisenchantLootStore};
pub use item::{
    ItemExtendedCostEntry, ItemExtendedCostStore, MAX_ITEM_EXT_COST_CURRENCIES,
    MAX_ITEM_EXT_COST_ITEMS,
};
pub use item::{ItemModifiedAppearanceEntry, ItemModifiedAppearanceStore};
pub use item::{ItemPriceBaseEntry, ItemPriceBaseStore};
pub use item::{ItemRandomEnchantmentTemplateEntry, ItemRandomEnchantmentTemplateStore};
pub use item::{ItemRandomPropertiesEntry, ItemRandomPropertiesStore};
pub use item::{
    ItemRandomPropertyTemplateEntry, ItemSocketTemplateEntry, ItemSparseTemplateEntry,
    ItemStatEntry, ItemStatsStore, ItemWeaponTemplateEntry,
};
pub use item::{ItemRandomSuffixEntry, ItemRandomSuffixStore};
pub use item::{ItemRecord, ItemStore};
pub use jump_charge::{
    JumpChargeParamsEntryLikeCpp, JumpChargeParamsLoadOutcomeLikeCpp,
    JumpChargeParamsLoadReportLikeCpp, JumpChargeParamsRowLikeCpp, JumpChargeParamsStoreLikeCpp,
    JumpChargeSpecLikeCpp, MOVEMENT_GRAVITY_LIKE_CPP, SPEED_CHARGE_LIKE_CPP,
};
pub use lfg::{
    LFG_FLAG_SEASONAL_LIKE_CPP, LFG_TYPE_DUNGEON_LIKE_CPP, LFG_TYPE_HEROIC_LIKE_CPP,
    LFG_TYPE_RAID_LIKE_CPP, LFG_TYPE_RANDOM_LIKE_CPP, LfgDungeonDataLikeCpp,
    LfgDungeonRewardLikeCpp, LfgDungeonRewardRowLikeCpp, LfgDungeonStoreLikeCpp,
    LfgDungeonTemplateRowLikeCpp, LfgLoadOutcomeLikeCpp, LfgLoadReportLikeCpp,
    lfg_dungeon_is_known_map_like_cpp,
};
pub use lock::{LockEntry, LockStore};
pub use mail::{
    MAX_LEVEL_LIKE_CPP, MailLevelRewardLikeCpp, MailLevelRewardLoadOutcomeLikeCpp,
    MailLevelRewardLoadReportLikeCpp, MailLevelRewardRowLikeCpp, MailLevelRewardStoreLikeCpp,
};
pub use map::{
    MapDifficultyEntry, MapDifficultyStore, MapDifficultyXConditionEntry,
    MapDifficultyXConditionStore, MapEntry, MapStore,
};
pub use maps_world::{
    AreaGroupMemberEntry, AreaGroupMemberStore, AreaTriggerDb2Entry, AreaTriggerDb2Store,
    Db2Position2, Db2Position3, LightEntry, LightStore, LiquidTypeEntry, LiquidTypeStore,
    MapChallengeModeEntry, MapChallengeModeStore, TaxiNodesDb2Entry, TaxiNodesDb2Store,
    TaxiPathEntry, TaxiPathNodeEntry, TaxiPathNodeStore, TaxiPathStore, TransportAnimationEntry,
    TransportAnimationStore, TransportRotationEntry, TransportRotationStore, UiMapAssignmentEntry,
    UiMapAssignmentStore, UiMapEntry, UiMapLinkEntry, UiMapLinkStore, UiMapStore,
    WmoAreaTableEntry, WmoAreaTableLookupLikeCpp, WmoAreaTableStore, WorldEffectEntry,
    WorldEffectStore, WorldMapOverlayEntry,
    WorldMapOverlayStore,
};
pub use misc_generated::{
    AdventureJournalEntry, AdventureJournalStore, AdventureMapPoiEntry, AdventureMapPoiStore,
    BannedAddonsEntry, BannedAddonsStore, BroadcastTextEntry, BroadcastTextStore,
    CfgCategoriesEntry, CfgCategoriesStore, CfgRegionsEntry, CfgRegionsStore, ChatChannelsEntry,
    ChatChannelsStore, CinematicCameraEntry, CinematicCameraStore, CinematicSequencesEntry,
    CinematicSequencesStore, ConditionalChrModelEntry, ConditionalChrModelStore,
    ConditionalContentTuningEntry, ConditionalContentTuningStore, ExpectedStatEntry,
    ExpectedStatModEntry, ExpectedStatModStore, ExpectedStatStore, GarrAbilityEntry,
    GarrAbilityStore, GarrBuildingEntry, GarrBuildingPlotInstEntry, GarrBuildingPlotInstStore,
    GarrBuildingStore, GarrClassSpecEntry, GarrClassSpecStore, GarrFollowerEntry,
    GarrFollowerStore, GarrFollowerXAbilityEntry, GarrFollowerXAbilityStore, GarrMissionEntry,
    GarrMissionStore, GarrPlotBuildingEntry, GarrPlotBuildingStore, GarrPlotEntry,
    GarrPlotInstanceEntry, GarrPlotInstanceStore, GarrPlotStore, GarrSiteLevelEntry,
    GarrSiteLevelPlotInstEntry, GarrSiteLevelPlotInstStore, GarrSiteLevelStore,
    GarrTalentTreeEntry, GarrTalentTreeStore, GemPropertiesEntry, GemPropertiesStore,
    GossipNpcOptionEntry, GossipNpcOptionStore, GuildColorBackgroundStore, GuildColorBorderStore,
    GuildColorEmblemStore, GuildColorEntry, GuildPerkSpellsEntry, GuildPerkSpellsStore,
    HolidaysEntry, HolidaysStore, KEYCHAIN_SIZE, KeychainEntry, KeychainStore, KeystoneAffixEntry,
    KeystoneAffixStore, LanguageWordsEntry, LanguageWordsStore, LanguagesEntry, LanguagesStore,
    LfgDungeonsEntry, LfgDungeonsStore, MAX_BROADCAST_TEXT_EMOTES, MAX_HOLIDAY_DATES,
    MAX_HOLIDAY_DURATIONS, MAX_HOLIDAY_FLAGS, MAX_OVERRIDE_SPELL, MailTemplateEntry,
    MailTemplateStore, MovieEntry, MovieStore, MythicPlusSeasonEntry, MythicPlusSeasonStore,
    NamesProfanityEntry, NamesProfanityStore, NamesReservedEntry, NamesReservedLocaleEntry,
    NamesReservedLocaleStore, NamesReservedStore, OverrideSpellDataEntry, OverrideSpellDataStore,
    PrestigeLevelInfoEntry, PrestigeLevelInfoStore, PvpDifficultyEntry, PvpDifficultyStore,
    PvpItemEntry, PvpItemStore, ScenarioEntry, ScenarioStore, SceneScriptEntry,
    SceneScriptGlobalTextStore, SceneScriptStore, SceneScriptTextEntry, SceneScriptTextStore,
    ServerMessagesEntry, ServerMessagesStore, SoundKitEntry, SoundKitStore, SpecSetMemberEntry,
    SpecSetMemberStore, SpecializationSpellsEntry, SpecializationSpellsStore,
    SummonPropertiesEntry, SummonPropertiesStore, TACTKEY_SIZE, TactKeyEntry, TactKeyStore,
    TotemCategoryEntry, TotemCategoryStore,
};
pub use mount::{
    AREA_MOUNT_FLAG_ALLOW_FLYING_MOUNTS, AREA_MOUNT_FLAG_ALLOW_GROUND_MOUNTS,
    AREA_MOUNT_FLAG_ALLOW_SURFACE_SWIMMING_MOUNTS,
    AREA_MOUNT_FLAG_ALLOW_UNDERWATER_SWIMMING_MOUNTS, DISPLAYID_HIDDEN_MOUNT,
    MOUNT_CAPABILITY_FLAG_FLOAT, MOUNT_CAPABILITY_FLAG_FLYING, MOUNT_CAPABILITY_FLAG_GROUND,
    MOUNT_CAPABILITY_FLAG_IGNORE_RESTRICTIONS, MOUNT_CAPABILITY_FLAG_UNDERWATER,
    MOUNT_FLAG_SELF_MOUNT, MountCapabilityContextLikeCpp, MountCapabilityEntry,
    MountCapabilityRejectLikeCpp, MountCapabilityStore, MountDefinitionStoreLikeCpp, MountEntry,
    MountStore, MountTypeXCapabilityEntry, MountTypeXCapabilityStore, MountXDisplayEntry,
    MountXDisplayStore,
};
pub use phase::{PhaseEntry, PhaseGroupStore, PhaseStore, PhaseXPhaseGroupEntry};
pub use phasing::{
    PhaseAreaInfo, PhaseConditionAttachmentReport, PhaseConditionContainer, PhaseInfoStore,
    PhaseInfoStruct, PhaseNameStoreLikeCpp,
};
pub use player::{ClassPowerIndexRecord, Db2PlayerPowerIndexResolver, PlayerClassPowerIndexStore};
pub use player::{
    PLAYER_CREATE_MODE_MAX_LIKE_CPP, PLAYER_CREATE_MODE_NORMAL_LIKE_CPP,
    PLAYER_CREATE_MODE_NPE_LIKE_CPP, PlayerCreateInfoCastSpellLoadReportLikeCpp,
    PlayerCreateInfoCastSpellRowLikeCpp, PlayerCreateInfoCastSpellStoreLikeCpp,
    PlayerCreateInfoCustomSpellLoadReportLikeCpp, PlayerCreateInfoCustomSpellRowLikeCpp,
    PlayerCreateInfoCustomSpellStoreLikeCpp, PlayerCreateInfoLikeCpp,
    PlayerCreateInfoLoadReportLikeCpp, PlayerCreateInfoRowLikeCpp, PlayerCreateInfoStoreLikeCpp,
    PlayerCreatePositionLikeCpp, player_create_npe_transport_template_valid_like_cpp,
};
pub use player::{
    PlayerChoiceLikeCpp, PlayerChoiceLoadOutcomeLikeCpp, PlayerChoiceLoadReportLikeCpp,
    PlayerChoiceLocaleLikeCpp, PlayerChoiceLocaleLoadReportLikeCpp, PlayerChoiceLocaleRowLikeCpp,
    PlayerChoiceResponseLikeCpp, PlayerChoiceResponseLocaleLikeCpp,
    PlayerChoiceResponseLocaleRowLikeCpp, PlayerChoiceResponseMawPowerLikeCpp,
    PlayerChoiceResponseMawPowerRowLikeCpp, PlayerChoiceResponseRewardCurrencyRowLikeCpp,
    PlayerChoiceResponseRewardEntryLikeCpp, PlayerChoiceResponseRewardFactionRowLikeCpp,
    PlayerChoiceResponseRewardItemLikeCpp, PlayerChoiceResponseRewardItemRowLikeCpp,
    PlayerChoiceResponseRewardLikeCpp, PlayerChoiceResponseRewardRowLikeCpp,
    PlayerChoiceResponseRowLikeCpp, PlayerChoiceRowLikeCpp, PlayerChoiceStoreLikeCpp,
};
pub use player::{
    PlayerClassLevelStatsRowLikeCpp, PlayerClassLevelStatsRowsLikeCpp, PlayerLevelStats,
    PlayerRaceStatsRowLikeCpp, PlayerRaceStatsRowsLikeCpp, PlayerSpellBonusInputLikeCpp,
    PlayerStatSystemInputLikeCpp, PlayerStatSystemProjectionLikeCpp, PlayerStatsStore,
    StatsLimitsLikeCpp, calculate_player_stat_system_like_cpp,
};
pub use player::{
    PlayerConditionAuraLikeCpp, PlayerConditionContextLikeCpp, PlayerConditionCountLikeCpp,
    PlayerConditionEntry, PlayerConditionPartyStatusLikeCpp, PlayerConditionQuestKillLikeCpp,
    PlayerConditionReputationLikeCpp, PlayerConditionSkillLikeCpp, PlayerConditionStore,
    is_player_meeting_condition_like_cpp, player_condition_compare_like_cpp,
    player_condition_logic_like_cpp,
};
pub use poi::{
    PointOfInterestCatalogLikeCpp, PointOfInterestLikeCpp, PointOfInterestLoadOutcomeLikeCpp,
    PointOfInterestLoadReportLikeCpp, PointOfInterestLocaleLikeCpp,
    PointOfInterestLocaleRowLikeCpp, PointOfInterestLocaleStoreLikeCpp, PointOfInterestRowLikeCpp,
    PointOfInterestStoreLikeCpp, clear_global_poi_catalog_for_tests_like_cpp,
    global_poi_catalog_like_cpp, install_global_poi_catalog_like_cpp, locale_from_name_like_cpp,
};
pub use quest_item::{
    CreatureQuestItemLoadOutcomeLikeCpp, CreatureQuestItemLoadReportLikeCpp,
    CreatureQuestItemStoreLikeCpp, GameObjectQuestItemLoadOutcomeLikeCpp,
    GameObjectQuestItemLoadReportLikeCpp, GameObjectQuestItemStoreLikeCpp,
};
pub use rand_prop_points::{RandPropPointsEntry, RandPropPointsStore};
pub use reserved_names::ReservedNameStoreLikeCpp;
pub use conversation::{
    CONVERSATION_FLAG_ALLOW_WITHOUT_SPAWNED_ACTOR_LIKE_CPP, ConversationActorDataLikeCpp,
    ConversationActorRowLikeCpp, ConversationActorTemplateLikeCpp, ConversationDataStoreLikeCpp,
    ConversationLineEntryLikeCpp, ConversationLineTemplateLikeCpp, ConversationTemplateLikeCpp,
    ConversationTemplateRowLikeCpp, load_conversation_lines_db2_like_cpp,
};
pub use creature_summon_groups::{
    CreatureSummonGroupRowLikeCpp, CreatureSummonGroupStoreLikeCpp,
    SUMMONER_TYPE_CREATURE_LIKE_CPP, SUMMONER_TYPE_GAMEOBJECT_LIKE_CPP,
    SUMMONER_TYPE_MAP_LIKE_CPP, TEMPSUMMON_MANUAL_DESPAWN_LIKE_CPP, TempSummonDataLikeCpp,
};
pub use scene_template::{
    SceneTemplateLikeCpp, SceneTemplateLoadOutcomeLikeCpp, SceneTemplateLoadReportLikeCpp,
    SceneTemplateRowLikeCpp, SceneTemplateStoreLikeCpp,
};
pub use script_name::{
    ScriptIdLikeCpp, ScriptNameEntryLikeCpp, ScriptNameInternerLikeCpp,
    build_template_script_name_interner_like_cpp,
};
pub use skill::{
    MAX_CREATURE_SPELL_DATA_SLOT_LIKE_CPP, MAX_SKILL_STEP_LIKE_CPP,
    PetDefaultSpellCreatureTemplateLikeCpp, PetDefaultSpellEffectLikeCpp,
    PetDefaultSpellInfoLikeCpp, PetDefaultSpellStoreLikeCpp, PetDefaultSpellsEntryLikeCpp,
    PetFamilySpellInfoLikeCpp, PetFamilySpellLevelLikeCpp, PetFamilySpellStoreLikeCpp,
    PetLevelupSpellInfoLikeCpp, PetLevelupSpellSetLikeCpp, PetLevelupSpellStoreLikeCpp,
    SKILL_CATEGORY_ARMOR_LIKE_CPP, SKILL_CATEGORY_CLASS_LIKE_CPP,
    SKILL_CATEGORY_LANGUAGES_LIKE_CPP, SKILL_FLAG_ALWAYS_MAX_VALUE_LIKE_CPP,
    SKILL_FLAG_UNLEARNABLE_LIKE_CPP,
    SKILL_RUNEFORGING_LIKE_CPP, SkillInfoEntry, SkillLineAbilityCoverageLikeCpp,
    SkillLineAbilityRankRowLikeCpp, SkillLineAbilityRecord, SkillLineAbilitySourceRecordLikeCpp,
    SkillRaceClassInfoCoverageLikeCpp, SkillRaceClassInfoMatchCoverageLikeCpp,
    SkillRaceClassInfoRecord, SkillRaceClassInfoSourceRecordLikeCpp, SkillRangeTypeLikeCpp,
    SkillRewardedSpellChangesLikeCpp, SkillStore, SkillStoreEffectiveLoadOutcomeLikeCpp,
    SkillStoreEffectiveLoadReportLikeCpp, SkillStoreLoadDiagnosticLikeCpp,
    SkillStoreLoadSourceLikeCpp, SkillStoreTableLikeCpp, SkillStoreWdc4AbilityBaseLikeCpp,
    SkillStoreWdc4RaceClassInfoBaseLikeCpp, SkillTiersEntryLikeCpp, SkillTiersRowLikeCpp,
    SkillTiersStoreLikeCpp,
};
pub use skill_talent::{
    GlyphBindableSpellEntry, GlyphBindableSpellStore, GlyphPropertiesEntry, GlyphPropertiesStore,
    GlyphRequiredSpecEntry, GlyphRequiredSpecStore, GlyphSlotEntry, GlyphSlotStore,
    JournalEncounterEntry, JournalEncounterSectionEntry, JournalEncounterSectionStore,
    JournalEncounterStore, JournalInstanceEntry, JournalInstanceStore, JournalTierEntry,
    JournalTierStore, PvpSeasonEntry, PvpSeasonStore, PvpTalentCategoryEntry,
    PvpTalentCategoryStore, PvpTalentEntry, PvpTalentSlotUnlockEntry, PvpTalentSlotUnlockStore,
    PvpTalentStore, PvpTierEntry, PvpTierStore, SkillLineAcquisitionFieldsLikeCpp,
    SkillLineAcquisitionPayloadLikeCpp, SkillLineEntry, SkillLineHotfixOverlayLikeCpp,
    SkillLineStore, SkillLineXTraitTreeEntry, SkillLineXTraitTreeStore, TalentEntry, TalentStore,
    TalentTabEntry, TalentTabStore,
};
pub use spawn_group::{
    SpawnGroupTemplate, SpawnGroupTemplateLoadReport, SpawnGroupTemplateRow,
    SpawnGroupTemplateStore,
};
pub use spell::{
    EffectiveCoreSpellDb2StoresLikeCpp, GENDER_FEMALE_LIKE_CPP, GENDER_MALE_LIKE_CPP,
    GENDER_NONE_LIKE_CPP, ImplicitSpellProcEffectLikeCpp, ImplicitSpellProcSourceLikeCpp,
    MAX_SPELL_EFFECTS_LIKE_CPP, PrimaryProfessionSpellClassificationErrorLikeCpp,
    SKILL_DUAL_WIELD_LIKE_CPP, SPELL_AREA_FLAG_AUTOCAST_LIKE_CPP,
    SPELL_AREA_FLAG_AUTOREMOVE_LIKE_CPP,
    SPELL_AREA_FLAG_IGNORE_AUTOCAST_ON_QUEST_STATUS_CHANGE_LIKE_CPP,
    SPELL_ATTR0_CU_CAN_CRIT_LIKE_CPP, SPELL_ATTR0_CU_DIRECT_DAMAGE_LIKE_CPP,
    SPELL_ATTR0_CU_IS_TALENT_LIKE_CPP, SPELL_ATTR0_CU_NO_INITIAL_THREAT_LIKE_CPP,
    SPELL_ATTR0_CU_SHARE_DAMAGE_LIKE_CPP, SPELL_AURA_DUMMY_LIKE_CPP,
    ServersideSpellEffectKeyLikeCpp, ServersideSpellEffectLikeCpp,
    ServersideSpellEffectLoadErrorKindLikeCpp, ServersideSpellEffectLoadErrorLikeCpp,
    ServersideSpellEffectLoadOutcomeLikeCpp, ServersideSpellEffectLoadWarningKindLikeCpp,
    ServersideSpellEffectLoadWarningLikeCpp, ServersideSpellEffectRowLikeCpp,
    ServersideSpellEffectStoreLikeCpp, ServersideSpellInfoLikeCpp,
    ServersideSpellLoadErrorKindLikeCpp, ServersideSpellLoadErrorLikeCpp,
    ServersideSpellLoadOutcomeLikeCpp, ServersideSpellRowLikeCpp, ServersideSpellStoreLikeCpp,
    SpellAreaLikeCpp, SpellAreaLoadErrorKindLikeCpp, SpellAreaLoadErrorLikeCpp,
    SpellAreaLoadOutcomeLikeCpp, SpellAreaRowLikeCpp, SpellAreaStoreLikeCpp,
    SpellCastCostStoreLikeCpp, SpellCategoryReadError, SpellChainLoadDiagnosticLikeCpp,
    SpellChainLoadOutcomeLikeCpp, SpellChainLookupLikeCpp, SpellChainNodeLikeCpp,
    SpellChainStoreLikeCpp, SpellCurrencyCostLikeCpp, SpellCustomAttributeKeyLikeCpp,
    SpellCustomAttributeLoadErrorKindLikeCpp, SpellCustomAttributeLoadErrorLikeCpp,
    SpellCustomAttributeLoadOutcomeLikeCpp, SpellCustomAttributeRowLikeCpp,
    SpellCustomAttributeSourceSpellInfoLikeCpp, SpellCustomAttributeSourceVariantLikeCpp,
    SpellCustomAttributeStoreLikeCpp, SpellEffectInfo, SpellEffectPolarityMetadata,
    SpellGroupLoadErrorKindLikeCpp, SpellGroupLoadErrorLikeCpp, SpellGroupLoadOutcomeLikeCpp,
    SpellGroupRowLikeCpp, SpellGroupStackRuleLikeCpp, SpellGroupStackRuleLoadErrorKindLikeCpp,
    SpellGroupStackRuleLoadErrorLikeCpp, SpellGroupStackRuleLoadOutcomeLikeCpp,
    SpellGroupStackRuleRowLikeCpp, SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp,
    SpellHitMetadataLikeCpp, SpellInfo, SpellLearnSkillEffectLikeCpp,
    SpellLearnSkillIndeterminateReasonLikeCpp, SpellLearnSkillLoadErrorKindLikeCpp,
    SpellLearnSkillLoadErrorLikeCpp, SpellLearnSkillLoadOutcomeLikeCpp,
    SpellLearnSkillLookupLikeCpp, SpellLearnSkillNodeLikeCpp,
    SpellLearnSkillSourceSpellInfoLikeCpp, SpellLearnSkillStoreLikeCpp,
    SpellLearnSourceSpellInfoLikeCpp, SpellLearnSpellEffectLikeCpp,
    SpellLearnSpellLoadErrorKindLikeCpp, SpellLearnSpellLoadErrorLikeCpp,
    SpellLearnSpellLoadOutcomeLikeCpp, SpellLearnSpellLoadWarningKindLikeCpp,
    SpellLearnSpellLoadWarningLikeCpp, SpellLearnSpellNodeLikeCpp, SpellLearnSpellSqlRowLikeCpp,
    SpellLearnSpellStoreLikeCpp, SpellLinkedLoadErrorKindLikeCpp, SpellLinkedLoadErrorLikeCpp,
    SpellLinkedLoadOutcomeLikeCpp, SpellLinkedLoadWarningKindLikeCpp,
    SpellLinkedLoadWarningLikeCpp, SpellLinkedRowLikeCpp, SpellLinkedSpellInfoLikeCpp,
    SpellLinkedStoreLikeCpp, SpellLinkedTypeLikeCpp, SpellPetAuraLoadErrorKindLikeCpp,
    SpellPetAuraLoadErrorLikeCpp, SpellPetAuraLoadOutcomeLikeCpp, SpellPetAuraRowLikeCpp,
    SpellPetAuraSourceEffectLikeCpp, SpellPetAuraSourceLookupLikeCpp, SpellPetAuraStoreLikeCpp,
    SpellPowerCostInfoLikeCpp, SpellPowerCostLikeCpp, SpellProcEntryLikeCpp, SpellProcKeyLikeCpp,
    SpellProcLoadErrorKindLikeCpp, SpellProcLoadErrorLikeCpp, SpellProcLoadOutcomeLikeCpp,
    SpellProcRowLikeCpp, SpellProcSourceSpellInfoLikeCpp, SpellProcStoreLikeCpp,
    SpellRankEdgeLikeCpp, SpellReagentCostLikeCpp, SpellRequiredLoadErrorKindLikeCpp,
    SpellRequiredLoadErrorLikeCpp, SpellRequiredLoadOutcomeLikeCpp, SpellRequiredRowLikeCpp,
    SpellRequiredStoreLikeCpp, SpellStore, SpellTargetPositionLikeCpp,
    SpellTargetPositionLoadReportLikeCpp, SpellTargetPositionRowLikeCpp,
    SpellTargetPositionStoreLikeCpp, SpellThreatEntryLikeCpp, SpellThreatLoadErrorLikeCpp,
    SpellThreatLoadOutcomeLikeCpp, SpellThreatRowLikeCpp, SpellThreatStoreLikeCpp,
    SpellTotemModelLoadErrorKindLikeCpp, SpellTotemModelLoadErrorLikeCpp,
    SpellTotemModelLoadOutcomeLikeCpp, SpellTotemModelRowLikeCpp, SpellTotemModelStoreLikeCpp,
    TARGET_UNIT_PET_LIKE_CPP, TOTAL_AURAS_LIKE_CPP, TOTAL_SPELL_EFFECTS_LIKE_CPP,
    TOTAL_SPELL_TARGETS_LIKE_CPP, player_target_spell_effect_is_hit_inert_like_cpp,
    represented_spell_is_positive_like_cpp, represented_spell_power_has_power_like_cpp,
    represented_spell_valid_with_seen_like_cpp,
};
pub use spell_acquisition::{
    AcquisitionValueDomainLikeCpp, BattlePetClassificationLikeCpp,
    BattlePetIndeterminateReasonLikeCpp, ComposedEffectiveTableLikeCpp,
    EffectiveSpellAcquisitionRowsLikeCpp, InvalidAcquisitionValueLikeCpp,
    SpellAcquisitionBattlePetSpeciesLikeCpp, SpellAcquisitionCatalogLikeCpp,
    SpellAcquisitionCoverageSeedLikeCpp, SpellAcquisitionDependenciesLookupLikeCpp,
    SpellAcquisitionDependencyLikeCpp, SpellAcquisitionDiagnosticKindLikeCpp,
    SpellAcquisitionDiagnosticLikeCpp, SpellAcquisitionDiagnosticSeverityLikeCpp,
    SpellAcquisitionEffectLikeCpp, SpellAcquisitionEffectsLookupLikeCpp,
    SpellAcquisitionIndeterminateReasonLikeCpp, SpellAcquisitionLevelsLikeCpp,
    SpellAcquisitionMetadataLookupLikeCpp, SpellAcquisitionMiscLikeCpp,
    SpellAcquisitionRemovedRowLikeCpp, SpellAcquisitionResolvedEffectsLookupLikeCpp,
    SpellAcquisitionResolvedMetadataLookupLikeCpp, SpellAcquisitionSourceCoverageLikeCpp,
    SpellAcquisitionSummonPropertiesLikeCpp, SpellAcquisitionTableHashesLikeCpp,
    SpellAcquisitionTableLikeCpp, SpellAcquisitionTalentLikeCpp,
    SpellAcquisitionTalentLookupLikeCpp, compose_effective_table_like_cpp,
    compose_effective_table_with_removed_like_cpp,
};
pub use spell_click::{
    NpcSpellClickLoadReportLikeCpp, NpcSpellClickRowLikeCpp, NpcSpellClickStoreLikeCpp,
    SPELL_CLICK_USER_ANY_LIKE_CPP, SPELL_CLICK_USER_FRIEND_LIKE_CPP, SPELL_CLICK_USER_MAX_LIKE_CPP,
    SPELL_CLICK_USER_PARTY_LIKE_CPP, SPELL_CLICK_USER_RAID_LIKE_CPP, SpellClickInfoLikeCpp,
    UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP,
};
pub use spell_db2::{
    MAX_SHAPESHIFT_SPELLS, MAX_SPELL_AURA_INTERRUPT_FLAGS, MAX_SPELL_REAGENTS, MAX_SPELL_TOTEMS,
    SpellAuraOptionsEntry, SpellAuraOptionsStore, SpellAuraRestrictionsEntry,
    SpellAuraRestrictionsStore, SpellCastTimesEntry, SpellCastTimesStore,
    SpellCastingRequirementsEntry, SpellCastingRequirementsStore, SpellCategoriesEntry,
    SpellCategoriesStore, SpellCategoryEntry, SpellCategoryStore, SpellClassOptionsEntry,
    SpellClassOptionsStore, SpellCooldownsEntry, SpellCooldownsStore, SpellDurationEntry,
    SpellDurationStore, SpellEffectDb2Entry, SpellEffectDb2Store, SpellEquippedItemsEntry,
    SpellEquippedItemsStore, SpellFocusObjectEntry, SpellFocusObjectStore, SpellInterruptsEntry,
    SpellInterruptsStore, SpellItemEnchantmentConditionEntry, SpellItemEnchantmentConditionStore,
    SpellKeyboundOverrideEntry, SpellKeyboundOverrideStore, SpellLabelEntry, SpellLabelStore,
    SpellLearnSpellEntry, SpellLearnSpellStore, SpellLevelsEntry, SpellLevelsStore, SpellMiscEntry,
    SpellMiscStore, SpellNameEffectiveLoadReportLikeCpp, SpellNameEntry, SpellNameStore,
    SpellPowerDifficultyEntry, SpellPowerDifficultyStore, SpellPowerEntry, SpellPowerStore,
    SpellProcsPerMinuteEntry, SpellProcsPerMinuteModEntry, SpellProcsPerMinuteModStore,
    SpellProcsPerMinuteStore, SpellRadiusEntry, SpellRadiusStore, SpellRangeEntry, SpellRangeStore,
    SpellReagentsCurrencyEntry, SpellReagentsCurrencyStore, SpellReagentsEntry, SpellReagentsStore,
    SpellScalingEntry, SpellScalingStore, SpellShapeshiftEntry, SpellShapeshiftFormEntry,
    SpellShapeshiftFormStore, SpellShapeshiftStore, SpellTargetRestrictionsEntry,
    SpellTargetRestrictionsStore, SpellTotemsEntry, SpellTotemsStore, SpellVisualEffectNameEntry,
    SpellVisualEffectNameStore, SpellVisualEntry, SpellVisualKitEntry, SpellVisualKitStore,
    SpellVisualMissileEntry, SpellVisualMissileStore, SpellVisualStore, SpellXSpellVisualEntry,
    SpellXSpellVisualStore, spell_duration_ms_like_cpp, spell_effect_radius_like_cpp,
    spell_max_duration_ms_like_cpp,
};
pub use spell_info_keys::{
    SPELL_INFO_KEY_CONTRIBUTOR_ORDER_LIKE_CPP, SpellInfoKeyContributorLikeCpp,
    SpellInfoKeyHotfixOverlayBatchLikeCpp, SpellInfoKeyHotfixOverlayRowLikeCpp,
    SpellInfoKeyHotfixOverlaysLikeCpp, SpellInfoPowerDifficultyHotfixOverlayRowLikeCpp,
};
pub use spell_item_enchantment::{
    SpellEnchantProcEntryLikeCpp, SpellEnchantProcLoadErrorLikeCpp,
    SpellEnchantProcLoadOutcomeLikeCpp, SpellEnchantProcRowLikeCpp, SpellEnchantProcStoreLikeCpp,
    SpellItemEnchantmentEntry, SpellItemEnchantmentStore,
};
pub use taxi_network::{
    TAXI_NODE_FLAG_IGNORE_FOR_FIND_NEAREST, TAXI_NODE_FLAG_SHOW_ON_ALLIANCE_MAP,
    TAXI_NODE_FLAG_SHOW_ON_HORDE_MAP, TAXI_NODE_FLAG_USE_PLAYER_FAVORITE_MOUNT,
    TAXI_PATH_NODE_FLAG_STOP, TAXI_PATH_NODE_FLAG_TELEPORT, TaxiNetworkCatalogLikeCpp,
};
pub use terrain_swap::{TerrainSwapInfo, TerrainSwapStore};
pub use trainer::{
    CreatureTrainerRowLikeCpp, TRAINER_SPELL_STATE_AVAILABLE_LIKE_CPP,
    TRAINER_SPELL_STATE_KNOWN_LIKE_CPP, TRAINER_SPELL_STATE_UNAVAILABLE_LIKE_CPP,
    TRAINER_TYPE_NONE_LIKE_CPP, TRAINER_TYPE_PET_LIKE_CPP, TRAINER_TYPE_TALENT_LIKE_CPP,
    TRAINER_TYPE_TRADESKILL_LIKE_CPP, TrainerLikeCpp, TrainerLoadDiagnosticLikeCpp,
    TrainerLoadOutcomeLikeCpp, TrainerLoadReportLikeCpp, TrainerLocaleRowLikeCpp,
    TrainerRowLikeCpp, TrainerSpellLikeCpp, TrainerSpellRowLikeCpp, TrainerStoreLikeCpp,
};
pub use trinity_string::{
    LANG_LEVEL_MINREQUIRED_AND_ITEM_LIKE_CPP, LANG_LEVEL_MINREQUIRED_LIKE_CPP,
    TrinityStringEntryLikeCpp, TrinityStringStoreLikeCpp, locale_index_like_cpp,
};
pub use ui_map::{UiMapXMapArtEntry, UiMapXMapArtStore};
pub use vehicle::{
    VEHICLE_SEAT_FLAG_ALLOW_TURNING, VEHICLE_SEAT_FLAG_B_EJECTABLE,
    VEHICLE_SEAT_FLAG_B_USABLE_FORCED, VEHICLE_SEAT_FLAG_CAN_ATTACK, VEHICLE_SEAT_FLAG_CAN_CONTROL,
    VEHICLE_SEAT_FLAG_CAN_ENTER_OR_EXIT, VEHICLE_SEAT_FLAG_CAN_SWITCH,
    VehicleAccessoryStoreLikeCpp, VehicleEntry, VehicleSeatEntry, VehicleSeatStore, VehicleStore,
    VehicleTemplateStoreLikeCpp, vehicle_seat_flags_allow_turning_like_cpp,
    vehicle_seat_flags_can_enter_or_exit_like_cpp,
    vehicle_seat_flags_can_switch_from_seat_like_cpp,
};
pub use vendor::{
    ITEM_VENDOR_TYPE_CURRENCY_LIKE_CPP, ITEM_VENDOR_TYPE_ITEM_LIKE_CPP,
    NpcVendorLoadOutcomeLikeCpp, NpcVendorLoadReportLikeCpp, NpcVendorRowLikeCpp,
    NpcVendorStoreLikeCpp, VendorItemDataLikeCpp, VendorItemLikeCpp,
};
pub use world::WorldIdStore;
pub use world::WorldSpawnIdStore;
pub use world::*;
pub use world::{WorldSafeLoc, WorldSafeLocLoadReport, WorldSafeLocRow, WorldSafeLocStore};
pub use world::{
    WorldStateExpressionContextLikeCpp, WorldStateExpressionEntry, WorldStateExpressionStore,
    WorldStateExpressionTimeLikeCpp, WorldStateExpressionWorldState,
    is_meeting_world_state_expression_like_cpp,
};
pub use rbac::{
    RBAC_GROUP_ADMINISTRATOR, RBAC_GROUP_GAMEMASTER, RBAC_GROUP_MODERATOR, RBAC_GROUP_PLAYER,
    RBAC_PERM_CANNOT_EARN_ACHIEVEMENTS, RBAC_PERM_CANNOT_EARN_REALM_FIRST_ACHIEVEMENTS,
    RBAC_PERM_CHAT_USE_STAFF_BADGE, RBAC_PERM_COMMAND_ADDITEM, RBAC_PERM_COMMAND_APPEAR,
    RBAC_PERM_COMMAND_AURA, RBAC_PERM_COMMAND_BAN_ACCOUNT, RBAC_PERM_COMMAND_BAN_CHARACTER,
    RBAC_PERM_COMMAND_BAN_PLAYERACCOUNT, RBAC_PERM_COMMAND_CHANNEL, RBAC_PERM_COMMAND_CHANNEL_SET,
    RBAC_PERM_COMMAND_CHANNEL_SET_OWNERSHIP, RBAC_PERM_COMMAND_CHEAT_CASTTIME,
    RBAC_PERM_COMMAND_CHEAT_COOLDOWN, RBAC_PERM_COMMAND_CHEAT_EXPLORE, RBAC_PERM_COMMAND_CHEAT_GOD,
    RBAC_PERM_COMMAND_CHEAT_POWER, RBAC_PERM_COMMAND_CHEAT_STATUS, RBAC_PERM_COMMAND_CHEAT_TAXI,
    RBAC_PERM_COMMAND_CHEAT_WATERWALK, RBAC_PERM_COMMAND_COMMANDS, RBAC_PERM_COMMAND_COOLDOWN,
    RBAC_PERM_COMMAND_DAMAGE, RBAC_PERM_COMMAND_DEV, RBAC_PERM_COMMAND_DIE,
    RBAC_PERM_COMMAND_EVENT_ACTIVELIST, RBAC_PERM_COMMAND_EVENT_INFO,
    RBAC_PERM_COMMAND_EVENT_START, RBAC_PERM_COMMAND_EVENT_STOP, RBAC_PERM_COMMAND_GM,
    RBAC_PERM_COMMAND_GM_CHAT, RBAC_PERM_COMMAND_GM_FLY, RBAC_PERM_COMMAND_GM_INGAME,
    RBAC_PERM_COMMAND_GM_LIST, RBAC_PERM_COMMAND_GM_VISIBLE, RBAC_PERM_COMMAND_GO,
    RBAC_PERM_COMMAND_GOBJECT_ACTIVATE, RBAC_PERM_COMMAND_GOBJECT_ADD,
    RBAC_PERM_COMMAND_GOBJECT_ADD_TEMP, RBAC_PERM_COMMAND_GOBJECT_DELETE,
    RBAC_PERM_COMMAND_GOBJECT_NEAR, RBAC_PERM_COMMAND_GOBJECT_TARGET, RBAC_PERM_COMMAND_GPS,
    RBAC_PERM_COMMAND_GUILD_CREATE, RBAC_PERM_COMMAND_GUILD_DELETE,
    RBAC_PERM_COMMAND_GUILD_INVITE, RBAC_PERM_COMMAND_GUILD_RANK, RBAC_PERM_COMMAND_GUILD_RENAME,
    RBAC_PERM_COMMAND_GUILD_UNINVITE, RBAC_PERM_COMMAND_HELP, RBAC_PERM_COMMAND_INSTANCE_LISTBINDS,
    RBAC_PERM_COMMAND_INSTANCE_STATS, RBAC_PERM_COMMAND_INSTANCE_UNBIND, RBAC_PERM_COMMAND_KICK,
    RBAC_PERM_COMMAND_LEARN, RBAC_PERM_COMMAND_LEVELUP, RBAC_PERM_COMMAND_LOOKUP_CREATURE,
    RBAC_PERM_COMMAND_LOOKUP_ITEM, RBAC_PERM_COMMAND_LOOKUP_OBJECT, RBAC_PERM_COMMAND_LOOKUP_QUEST,
    RBAC_PERM_COMMAND_LOOKUP_SPELL, RBAC_PERM_COMMAND_LOOKUP_TELE, RBAC_PERM_COMMAND_MODIFY,
    RBAC_PERM_COMMAND_MODIFY_ENERGY, RBAC_PERM_COMMAND_MODIFY_HP, RBAC_PERM_COMMAND_MODIFY_MANA,
    RBAC_PERM_COMMAND_MODIFY_MONEY, RBAC_PERM_COMMAND_MODIFY_RAGE,
    RBAC_PERM_COMMAND_MODIFY_RUNICPOWER, RBAC_PERM_COMMAND_MODIFY_SCALE,
    RBAC_PERM_COMMAND_MODIFY_SPEED, RBAC_PERM_COMMAND_MODIFY_SPEED_ALL,
    RBAC_PERM_COMMAND_MODIFY_SPEED_BACKWALK, RBAC_PERM_COMMAND_MODIFY_SPEED_FLY,
    RBAC_PERM_COMMAND_MODIFY_SPEED_SWIM, RBAC_PERM_COMMAND_MODIFY_SPEED_WALK,
    RBAC_PERM_COMMAND_MUTE, RBAC_PERM_COMMAND_NPC_ADD, RBAC_PERM_COMMAND_NPC_ADD_TEMP,
    RBAC_PERM_COMMAND_NPC_DELETE, RBAC_PERM_COMMAND_NPC_INFO, RBAC_PERM_COMMAND_NPC_NEAR,
    RBAC_PERM_COMMAND_QUEST, RBAC_PERM_COMMAND_QUEST_ADD, RBAC_PERM_COMMAND_QUEST_COMPLETE,
    RBAC_PERM_COMMAND_QUEST_REMOVE, RBAC_PERM_COMMAND_QUEST_REWARD, RBAC_PERM_COMMAND_REVIVE,
    RBAC_PERM_COMMAND_SAVE, RBAC_PERM_COMMAND_SEND_ITEMS, RBAC_PERM_COMMAND_SEND_MAIL,
    RBAC_PERM_COMMAND_SEND_MESSAGE, RBAC_PERM_COMMAND_SEND_MONEY, RBAC_PERM_COMMAND_SERVER,
    RBAC_PERM_COMMAND_SERVER_INFO, RBAC_PERM_COMMAND_SUMMON, RBAC_PERM_COMMAND_TELE,
    RBAC_PERM_COMMAND_TICKET, RBAC_PERM_COMMAND_TICKET_BUG, RBAC_PERM_COMMAND_TICKET_BUG_ASSIGN,
    RBAC_PERM_COMMAND_TICKET_BUG_CLOSE, RBAC_PERM_COMMAND_TICKET_BUG_CLOSEDLIST,
    RBAC_PERM_COMMAND_TICKET_BUG_COMMENT, RBAC_PERM_COMMAND_TICKET_BUG_DELETE,
    RBAC_PERM_COMMAND_TICKET_BUG_LIST, RBAC_PERM_COMMAND_TICKET_BUG_UNASSIGN,
    RBAC_PERM_COMMAND_TICKET_BUG_VIEW, RBAC_PERM_COMMAND_TICKET_COMPLAINT,
    RBAC_PERM_COMMAND_TICKET_COMPLAINT_ASSIGN, RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSE,
    RBAC_PERM_COMMAND_TICKET_COMPLAINT_CLOSEDLIST, RBAC_PERM_COMMAND_TICKET_COMPLAINT_COMMENT,
    RBAC_PERM_COMMAND_TICKET_COMPLAINT_DELETE, RBAC_PERM_COMMAND_TICKET_COMPLAINT_LIST,
    RBAC_PERM_COMMAND_TICKET_COMPLAINT_UNASSIGN, RBAC_PERM_COMMAND_TICKET_COMPLAINT_VIEW,
    RBAC_PERM_COMMAND_TICKET_RESET, RBAC_PERM_COMMAND_TICKET_RESET_ALL,
    RBAC_PERM_COMMAND_TICKET_RESET_BUG, RBAC_PERM_COMMAND_TICKET_RESET_COMPLAINT,
    RBAC_PERM_COMMAND_TICKET_RESET_SUGGESTION, RBAC_PERM_COMMAND_TICKET_SUGGESTION,
    RBAC_PERM_COMMAND_TICKET_SUGGESTION_ASSIGN, RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSE,
    RBAC_PERM_COMMAND_TICKET_SUGGESTION_CLOSEDLIST, RBAC_PERM_COMMAND_TICKET_SUGGESTION_COMMENT,
    RBAC_PERM_COMMAND_TICKET_SUGGESTION_DELETE, RBAC_PERM_COMMAND_TICKET_SUGGESTION_LIST,
    RBAC_PERM_COMMAND_TICKET_SUGGESTION_UNASSIGN, RBAC_PERM_COMMAND_TICKET_SUGGESTION_VIEW,
    RBAC_PERM_COMMAND_TICKET_TOGGLESYSTEM, RBAC_PERM_COMMAND_UNAURA,
    RBAC_PERM_COMMAND_UNBAN_ACCOUNT, RBAC_PERM_COMMAND_UNBAN_CHARACTER,
    RBAC_PERM_COMMAND_UNBAN_PLAYERACCOUNT, RBAC_PERM_COMMAND_UNLEARN, RBAC_PERM_COMMAND_UNMUTE,
    RBAC_PERM_COMMAND_UNSTUCK, RBAC_PERM_COMMAND_WCHANGE, RBAC_PERM_COMMANDS_APPEAR_IN_GM_LIST,
    RBAC_PERM_COMMANDS_BE_ASSIGNED_TICKET, RBAC_PERM_COMMANDS_NOTIFY_COMMAND_NOT_FOUND_ERROR, RBAC_PERM_COMMANDS_PINFO_CHECK_PERSONAL_DATA,
    RBAC_PERM_ALLOW_GM_FRIEND, RBAC_PERM_ALLOW_TWO_SIDE_TRADE,
    RBAC_PERM_COMMANDS_SAVE_WITHOUT_DELAY, RBAC_PERM_IGNORE_IDLE_CONNECTION,
    RBAC_PERM_INSTANT_LOGOUT, RBAC_PERM_JOIN_ARENAS, RBAC_PERM_JOIN_DUNGEON_FINDER,
    RBAC_PERM_JOIN_NORMAL_BG, RBAC_PERM_JOIN_RANDOM_BG, RBAC_PERM_OPCODE_WHOIS,
    RBAC_PERM_OPCODE_WORLD_TELEPORT, RBAC_PERM_RESURRECT_WITH_FULL_HPS, RBAC_PERM_SKIP_QUEUE,
    RBAC_PERM_TWO_SIDE_ADD_FRIEND, RBAC_PERM_TWO_SIDE_INTERACTION_CHANNEL,
    RBAC_PERM_TWO_SIDE_INTERACTION_CHAT, RBAC_PERM_TWO_SIDE_INTERACTION_MAIL,
    RBAC_PERM_TWO_SIDE_WHO_LIST, RBAC_PERM_USE_CHARACTER_TEMPLATES,
    RBAC_PERM_WHO_SEE_ALL_SEC_LEVELS, RBAC_ROLE_ADMINISTRATOR, RBAC_ROLE_GAMEMASTER,
    RBAC_ROLE_MODERATOR, RBAC_ROLE_PLAYER, RbacAccountPermissionsLikeCpp, RbacCatalogLikeCpp,
};
pub use transport_animation::{
    TransportAnimationCatalogLikeCpp, TransportAnimationInfoLikeCpp,
};
pub use unit_condition::{
    MAX_UNIT_CONDITION_VALUES_LIKE_CPP, UNIT_CONDITION_FLAG_LOGIC_OR_LIKE_CPP,
    UNIT_CONDITION_TABLE_HASH_LIKE_CPP, UnitConditionEntryLikeCpp, UnitConditionOpLikeCpp,
    UnitConditionStoreLikeCpp,
};
pub use xp::{ExplorationBaseXpRowLikeCpp, ExplorationBaseXpStoreLikeCpp};
