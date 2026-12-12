// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! `WorldSession` — per-player session that receives packets from the [`WorldSocket`](wow_network::WorldSocket) and dispatches them to handlers.
mod admission;
mod appearance;
mod connection;
mod deferred_visibility;
pub use crate::player_directory as directory;
mod dispatch;
mod driver;
mod dungeon_finding_handler_contexts;
mod lifecycle;
pub use lifecycle::PlayerSaveOutcomeLikeCpp;
mod arena_team_handler_contexts;
mod battlenet_handler_contexts;
mod calendar_handler_contexts;
mod character_query_handler_contexts;
mod chat_handler_contexts;
mod client_state_handler_contexts;
mod collections_handler_contexts;
mod combat;
mod combat_handler_contexts;
mod data_service_handler_contexts;
mod gameobject_handler_contexts;
mod group_application_handler_contexts;
mod group_handler_contexts;
mod guild_handler_contexts;
mod player_handler_contexts;
mod spell_handler_contexts;
mod trade_handler_contexts;
mod travel_handler_contexts;
mod vehicle_handler_contexts;
mod account_data_handler_contexts;
mod effect_learning;
mod instance_handler_contexts;
mod instances;
mod inventory_handler_contexts;
mod reputation_handler_contexts;
mod social_contacts_handler_contexts;
mod social_handler_contexts;
mod support_handler_contexts;
// #1263 F6-8D3a-1: the aggro commit of the admitted canonical executor;
// world-server calls the same body.
pub use wow_world_creature::{
    apply_creature_attack_start_commands_on_manager_like_cpp,
    apply_creature_attack_stop_commands_on_manager_like_cpp,
    committed_creature_combat_commands_like_cpp, retain_committed_creature_combat_events_like_cpp,
};
// #1263 F6-8D2/D3b-1: the admitted creature executor; the world-server
// canonical map loop calls it.
pub use wow_world_creature::{
    AdmittedCreatureCombatPhaseInputsLikeCpp, AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    AdmittedCreatureExecutionLikeCpp, AdmittedCreatureExecutionMapLikeCpp,
    AdmittedCreatureExecutionObjectLikeCpp, CommittedMapCreatureMelee,
    CreatureExecutionAdmissionLikeCpp, CreatureExecutionLeaseLikeCpp, CreatureTextCatalogsLikeCpp,
    CreatureExecutionOwnerLikeCpp, CreatureExecutionTransitionLikeCpp, deliver_admitted_creature_lifecycle_talks_like_cpp,
    IsolatedCreatureExecutionOutcomeLikeCpp, MapPlayerCombatCall, NativePlayerDeathFailure,
    PendingMapPlayerDeath, SharedCreatureExecutionLeaseLikeCpp,
    capture_admitted_creature_execution_like_cpp,
    capture_admitted_creature_execution_on_manager_like_cpp,
    run_admitted_creature_combat_phases_isolated_like_cpp,
    run_admitted_creature_combat_phases_on_locked_manager_like_cpp,
    run_admitted_creature_combat_phases_with_native_death,
    run_admitted_creature_execution_isolated_like_cpp,
};
// #1363 slice 3: the runtime decisions the unit tests still call; the
// single-phase entries moved with their drivers to `wow-world-creature` (3b).
#[cfg(test)]
use wow_world_creature::{
    creature_ai_can_attack_decision_like_cpp, creature_melee_spell_miss_threshold_3_3_5_like_cpp,
};
mod canonical_access;
mod catalogs;
pub use catalogs::{install_cinematic_sequences_store, install_condition_presence_catalog, install_serverside_spell_catalog, install_taxi_network_catalog};
mod chat;
mod collections;
mod lifecycle_ops;
mod loot;
pub mod mailbox;
mod module_hooks;
pub(crate) use module_hooks::SessionModuleHooksLikeCpp;
mod money;
mod movement;
mod object_updates;
mod persistence;
mod pets;
mod player_cast;
mod player_items;
mod progression;
mod publication;
pub(crate) mod quest;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use quest::quest_reward_fixture_refs_like_cpp;
pub mod registry;
mod social;
mod spell_effects;
mod spell_state;
mod taxi;
mod test_support;
mod trait_configs;
mod visibility;
mod world_entities;
mod world_state;

mod action_bar_adapter;
#[cfg(test)]
mod auction_contracts;
#[cfg(test)]
pub(crate) use auction_contracts::{
    RepresentedAuctionPlaceBidLikeCpp, RepresentedAuctionRemoveItemLikeCpp,
    RepresentedAuctionReplicateRequestLikeCpp, RepresentedAuctionSellItemLikeCpp,
};
mod battle_pet_adapter;
#[cfg(test)]
pub(crate) use battle_pet_adapter::{
    RepresentedBattlePetCageOutcomeLikeCpp,
    next_represented_battle_pet_guid_like_cpp,
};
pub(crate) use wow_world_core::session::battle_pet_adapter::RepresentedBattlePetDataLikeCpp;
#[cfg(test)]
pub(crate) use wow_world_inventory::{
    RepresentedAutoUnequipOffhandLikeCpp, RepresentedBattlePetGrantExperienceOutcomeLikeCpp,
    RepresentedBattlePetGrantLevelOutcomeLikeCpp, RepresentedBattlePetQualityOutcomeLikeCpp,
    RepresentedBattlePetXpSourceLikeCpp, RepresentedItemBonusActionLikeCpp,
    apply_battle_pet_calculated_stats_like_cpp,
};
mod battleground_adapter;
#[cfg(test)]
pub(crate) use battleground_adapter::{
    RepresentedBattlegroundQueueTypeIdLikeCpp,
    RepresentedBattlemasterHelloLikeCpp, RepresentedBattlemasterJoinSkirmishLikeCpp,
};
mod catalog_capabilities;
pub use catalog_capabilities::AreaTriggerCatalogsLikeCpp;
pub use catalog_capabilities::GroupInvitePolicyLikeCpp;
pub use catalog_capabilities::{CreatureSpawnCatalogsLikeCpp, ProgressionCatalogsLikeCpp};
pub use catalog_capabilities::{ItemValuationCatalogsLikeCpp, ObjectMgrCatalogsLikeCpp};
pub use catalog_capabilities::{PlayerBootstrapCatalogsLikeCpp, PlayerRestRatePolicyLikeCpp};
pub use catalog_capabilities::{SessionHandlerCatalogsLikeCpp, SessionIdGeneratorsLikeCpp};
pub use wow_world_core::session::CharacterCreationCatalogsLikeCpp;
pub use wow_world_core::session::ChatPolicyCatalogsLikeCpp;
pub use wow_world_core::session::SupportFeaturePolicyLikeCpp;
pub use wow_world_social::TradePolicyLikeCpp;
mod character_customization;
#[cfg(test)]
pub(crate) use character_customization::{
    RepresentedAlterAppearanceLikeCpp, RepresentedAtLoginFlagRemovalLikeCpp,
    RepresentedConfirmBarbersChoiceLikeCpp, RepresentedConfirmRespecWipeLikeCpp,
    RepresentedTalentResetScriptHookLikeCpp, RepresentedTalentRespecCriteriaEventLikeCpp,
    RepresentedTalentRespecVisualSpellCastLikeCpp,
};
mod cinematic_adapter;
mod collection_adapter;
#[cfg(test)]
pub(crate) use collection_adapter::{
    AccountHeirloomSaveRowLikeCpp, AccountItemAppearanceSavePlanLikeCpp,
    AccountMountSaveRowLikeCpp, AccountToySaveRowLikeCpp, AccountTransmogIllusionSavePlanLikeCpp,
    DEFAULT_TRANSMOG_ILLUSIONS_LIKE_CPP,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use collection_adapter::RepresentedTransmogCriteriaEvent;
mod connection_identity;
pub use connection_identity::SessionState;
pub(crate) use connection_identity::GLOBAL_CACHE_MASK_LIKE_CPP;
mod construction;
mod creature_aggro_contracts;
pub use creature_aggro_contracts::CreatureAggroCandidateLikeCpp;
pub use creature_aggro_contracts::CreatureAggroConfigLikeCpp;
pub use creature_aggro_contracts::CreatureAggroTickOutcomeLikeCpp;
pub use creature_aggro_contracts::CreatureLifecycleTickOutcomeLikeCpp;
pub use creature_aggro_contracts::CreatureMeleeTickOutcomeLikeCpp;
pub use creature_aggro_contracts::CreatureMovementTickOutcomeLikeCpp;
pub use creature_aggro_contracts::CreatureSpellTickOutcomeLikeCpp;
pub use creature_aggro_contracts::{CreatureModuleEventKindLikeCpp, CreatureModuleEventLikeCpp};
mod creature_canonical_adapter;
#[cfg(test)]
pub(crate) use creature_canonical_adapter::remove_canonical_creature_map_object_on_map_like_cpp;
mod creature_kill_contracts;
#[cfg(test)]
pub(crate) use creature_kill_contracts::RepresentedCreatureKillEventLikeCpp;
// #1363 slice 3: only the unit tests read these names since the creature
// runtime moved to `wow-world-creature`.
#[cfg(test)]
mod creature_movement_adapter;
mod creature_spawn_contracts;
pub use creature_spawn_contracts::PendingCreatureSpawn;
mod creature_spell_metadata;
use creature_spell_metadata::creature_ai_spell_difficulty_chain_like_cpp;
#[cfg(test)]
mod creature_spell_planning;
mod creature_spell_publication;
mod currency_adapter;
pub(crate) use currency_adapter::RepresentedQuestObjectiveProgressEventLikeCpp;
mod duel_contracts;
#[cfg(test)]
pub(crate) use duel_contracts::{
    RepresentedCanDuelSpellCastLikeCpp, RepresentedDuelAcceptedLikeCpp,
    RepresentedDuelCancelOutcomeLikeCpp, RepresentedDuelCancelledLikeCpp,
    RepresentedDuelRequestedLikeCpp,
};
mod faction_reactions;
#[cfg(test)]
pub(crate) use faction_reactions::RepresentedFactionReactionInputLikeCpp;
mod gameobject_interaction;
pub(crate) use gameobject_interaction::RepresentedGameObjectUseState;
#[cfg(test)]
pub(crate) use gameobject_interaction::{
    BattlegroundFlagDropClickTarget, RepresentedBattlegroundObjectUseRejection,
    RepresentedGameObjectCriteriaEvent, RepresentedGameObjectUseEffect,
    RepresentedNewFlagStateRequest,
};
mod guild_inventory_contracts;
pub(crate) use guild_inventory_contracts::RepresentedBankItemMoveLikeCpp;
#[cfg(test)]
pub(crate) use guild_inventory_contracts::{
    RepresentedGuildRepairBankStateLikeCpp,
    RepresentedGuildRepairBankWithdrawLikeCpp,
};
mod instance_bind_contracts;
pub(crate) use instance_bind_contracts::RepresentedHomebindLikeCpp;
mod inventory_request_contracts;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use inventory_request_contracts::VendorBuyItemTestOverrideLikeCpp;
mod item_modifiers;
#[cfg(test)]
pub(crate) use item_modifiers::{
    RepresentedItemBonusStateLikeCpp, RepresentedItemSetEffectLikeCpp,
    player_class_mask_for_transmog_like_cpp,
    void_withdrawal_post_store_item_values_update_like_cpp,
};
mod loot_delivery_contracts;
pub(crate) use loot_delivery_contracts::DurableItemLootCompletionLikeCpp;
pub(crate) use loot_delivery_contracts::DurableItemLootPersistenceGuardLikeCpp;
pub(crate) use loot_delivery_contracts::LootMoneyDeliveryAddressLikeCpp;
pub(crate) use loot_delivery_contracts::LootMoneyViewerFanoutLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use wow_world_loot::RepresentedLootRollCriteriaEvent;
mod map_admission;
pub use map_admission::{MMapRuntimeConfigLikeCpp, WaypointPathResolverLikeCpp};
pub use map_admission::{PlayerGridLoadOutcomeLikeCpp, PlayerGridLoadResolverLikeCpp};
mod money_persistence_contracts;
pub(crate) use money_persistence_contracts::ExclusivePlayerMoneyPersistenceLikeCpp;
pub(crate) use money_persistence_contracts::LootMoneyPersistenceErrorLikeCpp;
mod movement_protocol;
#[cfg(test)]
pub(crate) use movement_protocol::{
    MoveSplineDoneTaxiActionLikeCpp, MoveSplineDoneTaxiEventLikeCpp, MoveTeleportAckEventLikeCpp,
    MovementAckEventLikeCpp, MovementFallDamageEvent, MovementSpeedAckActionLikeCpp,
    MovementSpeedAckEventLikeCpp, MovementUnderMapDamageEvent, RepresentedAreaZoneCriteriaLikeCpp,
    RepresentedTaxiFlightNodeLikeCpp, TELE_TO_NOT_UNSUMMON_PET_LIKE_CPP, UnitMoveTypeLikeCpp,
};
mod npc_interaction;
mod persistence_capabilities;
pub use persistence_capabilities::{
    CatalogPersistenceCapabilitiesLikeCpp, PlayerPersistenceCapabilitiesLikeCpp,
    SessionAdmissionPersistenceLikeCpp, SessionPersistencePortsLikeCpp,
    WorldPersistenceCapabilitiesLikeCpp,
};
mod pet_dismissal;
#[cfg(test)]
pub(crate) use wow_world_core::session::{CharacterPetStableRowLikeCpp, PlayerCurrencyDelta};
#[cfg(test)]
pub(crate) use wow_world_lifecycle::{
    CharacterPetAuraEffectRowLikeCpp, CharacterPetAuraRowLikeCpp,
    CharacterPetDeclinedNamesRowLikeCpp, CharacterPetSpellChargeRowLikeCpp,
    CharacterPetSpellCooldownRowLikeCpp, CharacterPetSpellRowLikeCpp,
};
#[cfg(test)]
pub(crate) use wow_world_spell::{CharacterAuraEffectRowLikeCpp, CharacterAuraRowLikeCpp};
mod player_binding;
pub(crate) use player_binding::SessionPlayerController;
mod player_bootstrap;
mod player_condition_values;
#[cfg(test)]
pub(crate) use player_condition_values::RepresentedItemLevelCapsLikeCpp;
pub(crate) use player_condition_values::RepresentedPlayerConditionContextLikeCpp;
// #1363 slice 3: the player melee phase moved to `wow-world-creature`;
// world-server and the unit tests keep these Session paths.
pub use wow_world_creature::PlayerMeleeAttackerSnapshotLikeCpp;
pub use wow_world_creature::PlayerMeleePhaseStateLikeCpp;
pub use wow_world_creature::PlayerMeleeTickOutcomeLikeCpp;
#[cfg(test)]
pub(in crate::session) use wow_world_creature::RepresentedMeleeDamageBonusLikeCpp;
#[cfg(test)]
use wow_world_creature::is_unit_facing_target_for_melee_like_cpp;
#[cfg(test)]
pub(in crate::session) use wow_world_creature::legacy_attack_power_multiplier_like_cpp;
#[cfg(test)]
pub(in crate::session) use wow_world_creature::take_canonical_player_attack_swings_like_cpp;
mod player_presentation;
mod player_registry_binding;
mod player_spell_records;
pub(crate) use player_spell_records::RepresentedPlayerSkillStateLikeCpp;
#[cfg(test)]
use wow_world_spell::canonical_player_spell_runtime_like_cpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use wow_world_spell::RepresentedPlayerSpellRuntimeLikeCpp;
pub(crate) use wow_world_spell::RepresentedPlayerSpellStateLikeCpp;
mod progression_adapters;
mod quest_dialog;
pub(crate) use quest_dialog::RepresentedAdventureMapStartQuestLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use quest_dialog::RepresentedQuestRewardMailLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use quest_dialog::RepresentedQuestRewardReputationLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use quest_dialog::RepresentedQuestRewardSpellCastLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use quest_dialog::RepresentedQuestRewardSpellKindLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use quest_dialog::RepresentedQuestRewardTalentPointsLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use quest_dialog::{
    RepresentedForceDeselectLikeCpp, RepresentedQuestRewardTitleLikeCpp,
};
mod quest_interaction;
mod raid_profile_values;
#[cfg(any(test, feature = "test-fixtures"))]
use raid_profile_values::player_cuf_profile_from_packet_like_cpp;
mod rest_progression;
mod runtime_policy_access;
mod social_requests;
#[cfg(test)]
pub(crate) use social_requests::{
    RepresentedDeclinePetitionLikeCpp, RepresentedQueryPetitionLikeCpp,
    RepresentedSignPetitionLikeCpp, RepresentedSilencePartyTalkerLikeCpp,
    RepresentedWargameInviteAcceptanceLikeCpp,
};
mod spell_click_values;
pub(crate) use spell_click_values::RepresentedCanSeeSpellClickOutcomeLikeCpp;
#[cfg(test)]
pub(crate) use spell_click_values::RepresentedCreatureAccessLikeCpp;
pub(crate) use spell_click_values::RepresentedGameObjectAccessLikeCpp;
use spell_click_values::RepresentedSpellClickCreatureSnapshotLikeCpp;
#[cfg(test)]
pub(crate) use spell_click_values::RepresentedVehicleBaseMovementLikeCpp;
#[cfg(test)]
pub(crate) use spell_click_values::RepresentedVehicleDismissMovementLikeCpp;
#[cfg(test)]
pub(crate) use spell_click_values::RepresentedVehicleEnterRequestLikeCpp;
#[cfg(test)]
pub(crate) use spell_click_values::RepresentedVehicleSeatChangeRequestLikeCpp;
#[cfg(test)]
pub(crate) use spell_click_values::RepresentedVehicleSeatSpellClickRequestLikeCpp;
mod spell_pet_catalogs;
mod stand_state_adapter;
#[cfg(test)]
pub(crate) use stand_state_adapter::{
    RepresentedLiveApplicationLikeCpp, RepresentedLiveIntentAppliedLikeCpp,
    RepresentedLiveIntentApplyOutcomeLikeCpp, RepresentedLiveIntentLikeCpp,
    RepresentedStandChannelCancellationBoundary, RepresentedStandStateChangedLikeCpp,
};
mod state;
pub use state::WorldSession;
pub(crate) use state::{
    HubMut, InventoryCxRef, LifecycleCx, QuestStateCx, QuestStateCxRef, cx_inventory_ref,
    cx_lifecycle, cx_quest_state, cx_quest_state_ref, hub_mut, hub_ref,
    split_battle_pet_handler_mut, split_battleground_mut, split_character_handler_mut,
    split_group_handler_states_mut, split_guild_bank_mut, split_instances_mut, split_instances_ref,
    split_interaction, split_interaction_ref, split_interaction_world_entities_mut,
    split_inventory_lifecycle_shared_hub_mut, split_inventory_mut, split_inventory_ref,
    split_lifecycle_mut, split_lifecycle_ref, split_loot_mut, split_loot_ref,
    split_player_handler_states_mut, split_quest_state_lifecycle_mut, split_quest_state_mut,
    split_quest_state_ref, split_social_mut, split_social_ref, split_social_with_module_hooks_mut,
    split_spell_state_mut, split_spell_state_ref, split_trade_mut, split_visibility_mut,
    split_visibility_ref, split_world_entities_mut, split_world_entities_ref,
};
#[cfg(test)]
pub(crate) use state::{InventoryCx, cx_inventory, hub_support};
#[cfg(test)]
mod support_features;
mod time_synchronization;
mod trade_adapter;
mod void_storage_adapter;
mod xp_grants;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(test)]
use std::{
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

#[cfg(test)]
use rand::{Rng, SeedableRng, rngs::StdRng};
use tracing::{debug, info, warn};

use crate::battle_pet_account::BattlePetAccountAttachmentLikeCpp;
#[cfg(test)]
use crate::loot_persistence::DurableLootMoneyCompletionLikeCpp;
use crate::pathfinder::WorldMMapPathfinderWorkerLikeCpp;
use crate::session::directory::{PlayerRegistry, PlayerSessionRegistrationLikeCpp};
#[cfg(test)]
use crate::session::mailbox::GameEventQuestCompleteClientOutcomeLikeCpp;
use crate::session::mailbox::GameEventQuestCompleteCommandLikeCpp;
#[cfg(test)]
use crate::session_policy::ChatLevelRequirementsLikeCpp;
use crate::session_policy::{
    LootDropRatesLikeCpp, PacketSpoofConfigLikeCpp, PlayerRegenerationRatesLikeCpp,
    ReputationRatesLikeCpp,
};
#[cfg(test)]
use {
    crate::runtime_plan::RuntimeEvent, creature_aggro_contracts::CreatureAiCanAttackDecisionLikeCpp,
    std::sync::Mutex, wow_ai::CreatureAiKindLikeCpp,
};
use wow_constants::item::EnchantmentSlot;
#[cfg(any(test, feature = "test-fixtures"))]
use wow_constants::unit::UnitPvpFlags;
use wow_constants::unit::{UnitFlags, WeaponAttackType};
#[cfg(test)]
use wow_constants::{
    BuyResult, ItemEnchantmentType, ItemFlags3, ItemModifier, ItemQuality, ItemSubClassArmor,
    ItemSubClassWeapon, SellResult, TypeId, UnitState, creature::CreatureTypeFlags,
    item::{ItemBonusType, ItemFieldFlags2},
    movement::MovementFlag,
    shared::DifficultyFlags,
    unit::{PowerType, Team, UnitFlags2, UnitStandStateType},
};
use wow_constants::{ClientOpcodes, InventoryResult, ItemContext};
use wow_core::{EquipmentSetGuidGeneratorLikeCpp, ObjectGuid, Position};
use wow_data::character_progression::{ChrClassesStore, ChrRacesStore, PowerTypeStore};
use wow_data::trait_tree::TraitDefinitionStore;
use wow_data::{
    AccessRequirementStoreLikeCpp, AdventureMapPoiStore, AreaTableStore, AreaTriggerDb2Store,
    AreaTriggerScriptStoreLikeCpp, AreaTriggerStore, BankBagSlotPricesStore, BattlemasterListStore,
    ChrSpecializationStore, CombatRatingsGameTableLikeCpp, ConditionEntriesByTypeStore,
    CreatureDisplayInfoExtraStore, CreatureDisplayInfoStore, CreatureModelDataStore,
    CreatureTemplateLifecycleStoreLikeCpp, CreatureTemplateMountStoreLikeCpp, CurrencyTypesStore,
    DifficultyStore, DisableMgrLikeCpp, DungeonEncounterStore, DurabilityCostsStore,
    DurabilityQualityStore, EmotesStore, EmotesTextStore, FishingBaseSkillStoreLikeCpp,
    GameObjectDisplayInfoStore, GameObjectTemplateLifecycleStoreLikeCpp, GemPropertiesStore,
    GraveyardStore, HeirloomStore, HotfixBlobCache, ItemAppearanceStore,
    ItemBonusDb2Store, ItemChildEquipmentStore, ItemEffectStore, ItemExtendedCostStore,
    ItemLimitCategoryConditionStore, ItemLimitCategoryStore, ItemModifiedAppearanceStore,
    ItemRandomEnchantmentTemplateStore, ItemRandomPropertiesStore, ItemRandomSuffixStore,
    ItemSearchNameStore, ItemSetSpellStore, ItemSetStore, ItemSpecOverrideStore, ItemStatsStore,
    ItemStore, LfgDungeonStoreLikeCpp, LfgDungeonsStore, LockStore, MapDifficultyStore,
    MapDifficultyXConditionStore, MapStore, MountCapabilityStore, MountDefinitionStoreLikeCpp,
    MountStore, MountTypeXCapabilityStore, MountXDisplayStore, MovieStore,
    NpcSpellClickStoreLikeCpp, PhaseGroupStore, PhaseStore,
    PlayerConditionStore, PlayerStatsStore, PvpItemStore,
    RandPropPointsStore, RegenGameTablesLikeCpp, ScriptIdLikeCpp, ScriptNameInternerLikeCpp,
    ShieldBlockRegularGameTableLikeCpp, SkillLineStore, SkillStore, SkillTiersStoreLikeCpp,
    SpellAcquisitionCatalogLikeCpp, SpellAreaStoreLikeCpp, SpellAuraOptionsStore,
    SpellAuraRestrictionsStore, SpellCategoryStore, SpellChainStoreLikeCpp,
    SpellCustomAttributeStoreLikeCpp, SpellDurationStore, SpellEquippedItemsStore,
    SpellGroupStackRuleStoreLikeCpp, SpellGroupStoreLikeCpp, SpellItemEnchantmentConditionStore,
    SpellItemEnchantmentStore, SpellLearnSkillStoreLikeCpp, SpellLearnSpellStoreLikeCpp,
    SpellLevelsStore, SpellLinkedStoreLikeCpp, SpellMiscStore, SpellPetAuraStoreLikeCpp,
    SpellProcStoreLikeCpp, SpellRadiusStore, SpellRangeStore, SpellRequiredStoreLikeCpp,
    SpellShapeshiftFormStore, SpellStore, SpellTargetPositionStoreLikeCpp,
    SpellTargetRestrictionsStore, SpellThreatStoreLikeCpp, TactKeyStore,
    TalentStore, TavernAreaTriggerStoreLikeCpp, ToyStore, TrainerStoreLikeCpp,
    TransmogSetItemStore, TrinityStringStoreLikeCpp, VehicleAccessoryStoreLikeCpp,
    VehicleSeatStore, VehicleStore, WorldSafeLocStore, is_player_meeting_condition_like_cpp,
    progression_rewards::{
        ContentTuningStore, CurvePointStore, CurveStore, FactionStore, FactionTemplateStore,
        FriendshipRepReactionStore, NumTalentsAtLevelStore, ParagonReputationStore,
        QuestFactionRewardStore, QuestInfoStore, QuestMoneyRewardStore, QuestPackageItemStore,
        QuestV2Store, ScalingStatDistributionStore, ScalingStatValuesStore,
    },
    reputation::{
        CreatureOnKillReputationStoreLikeCpp, RepSpilloverTemplateStoreLikeCpp,
        ReputationRewardRateStoreLikeCpp,
    },
};
#[cfg(test)]
use wow_data::{
    BattlePetBreedQualityStore, BattlePetBreedStateStore, BattlePetSpeciesStateStore,
    BattlePetSpeciesStore, BattlePetXpGameTableLikeCpp, CinematicSequencesStore,
    ExplorationBaseXpStoreLikeCpp, GlyphPropertiesStore, ImportPriceStores, ItemClassStore,
    ItemCurrencyCostStore, ItemDisenchantLootStore, ItemPriceBaseStore,
    PetDefaultSpellStoreLikeCpp, PetDefaultSpellsEntryLikeCpp, PetFamilySpellStoreLikeCpp,
    PetLevelupSpellSetLikeCpp, PetLevelupSpellStoreLikeCpp, PlayerConditionCountLikeCpp,
    PlayerConditionSkillLikeCpp, PlayerCreateInfoCastSpellStoreLikeCpp,
    PlayerCreateInfoCustomSpellStoreLikeCpp, ServersideSpellInfoLikeCpp,
    ServersideSpellStoreLikeCpp, SpellEnchantProcEntryLikeCpp, SpellEnchantProcStoreLikeCpp,
    SpellEquippedItemsEntry, SpellGroupStackRuleLikeCpp, SpellLinkedTypeLikeCpp,
    SpellProcEntryLikeCpp, SpellThreatEntryLikeCpp, SpellTotemModelStoreLikeCpp,
    SummonPropertiesEntry, VehicleTemplateStoreLikeCpp,
    spell_click::UNIT_NPC_FLAG_SPELLCLICK_LIKE_CPP,
};
use wow_entities::{
    ApplyEnchantmentArgs, ApplyEnchantmentPlan, INVENTORY_DEFAULT_SIZE, Item, PhaseShift, Player,
    PlayerQuestGameplayState,
};
#[cfg(any(test, feature = "test-fixtures"))]
use wow_entities::{
    PlayerPetLifecycleStateLikeCpp, PlayerResurrectionStateLikeCpp, PlayerTeleportStateLikeCpp,
};
#[cfg(test)]
use wow_entities::{
    AccessorObjectKind, ActiveState, ApplyEnchantmentEffectAction, ApplyEnchantmentEffectRef,
    ApplyEnchantmentTemplateRef, BUYBACK_SLOT_START, CreatureAddonLifecycleRecordLikeCpp,
    EQUIPMENT_SLOT_FEET, EQUIPMENT_SLOT_HEAD, EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_OFFHAND,
    EQUIPMENT_SLOT_RANGED, GameObject, INVENTORY_SLOT_BAG_0, INVENTORY_SLOT_BAG_END,
    ItemLimitCategoryTemplate, ItemPosCount, ItemStorageTemplate, MAX_MONEY_AMOUNT,
    MovementGeneratorKind, NULL_SLOT, PetAuraLikeCpp, PetSaveMode, PetStable, PetStableInfo,
    PetType, PlayerEnchantTimeUpdate, PlayerInventoryRuntime, PlayerItemTimeUpdate,
    PlayerResurrectionRequestLikeCpp, ReactState, SendNewItemDelivery, SendNewItemDisplayText,
    SendNewItemPlan, TitanGripPenaltyAction, Unit, Vehicle, VisibleItemValues,
    explored_zones_db_string_from_blocks_like_cpp,
};
// Test-only: the session admission fixtures compare against the player slot end.
#[cfg(test)]
pub(crate) use wow_entities::{PlayerCurrency, PlayerCurrencyState};
#[cfg(test)]
use wow_handler::PacketProcessing;
use wow_handler::SessionStatus;
#[cfg(test)]
use wow_progression::{ReputationMgrMutLikeCpp, ReputationMgrRefLikeCpp};

// Only the test modules mounted into this file name these directly; the
// production surface reaches them through `wow-session` since #297.
#[cfg(test)]
use wow_network::SocketWriteFenceLikeCpp;

use wow_loot::LootStores;
// Test-only: the session fixtures still read these through this prelude.
#[cfg(test)]
pub(crate) use wow_loot::{LootStoreKind, OwnedLootAuthority};
use wow_network::SocketTimeoutsLikeCpp;
use wow_network::session_mgr::SessionManager;
#[cfg(test)]
use wow_packet::packets::chat::{ChatMsg, ChatPkt, PrintNotification};
#[cfg(test)]
use wow_packet::packets::item::{InventoryChangeFailure, ItemEnchantTimeUpdate, ItemTimeUpdate};
#[cfg(test)]
use wow_packet::packets::misc::{
    AccountHeirloom, AccountToy, BuyFailed, SellResponse, TRADE_SLOT_COUNT_LIKE_CPP,
};
use wow_social::group::{GroupRegistry, PendingInvites};
#[cfg(test)]
use wow_social::group::{GroupInstanceResetMethodLikeCpp, GroupInstanceResetResultLikeCpp};

#[cfg(test)]
pub(crate) use wow_constants::rest::{
    REST_STATE_NORMAL_LIKE_CPP, REST_STATE_RAF_LINKED_LIKE_CPP, REST_STATE_RESTED_LIKE_CPP,
};
pub(crate) use wow_world_core::session::PLAYER_FLAGS_VOID_UNLOCKED_LIKE_CPP;
#[cfg(any(test, feature = "test-fixtures"))]
pub(crate) use wow_world_core::session::PLAYER_FLAGS_IN_PVP_LIKE_CPP;
#[cfg(test)]
pub(crate) use wow_world_core::session::{
    AFLAG_NOCASTER_LIKE_CPP, AFLAG_SCALABLE_LIKE_CPP, BATTLE_PET_FLAG_FANFARE_NEEDED_LIKE_CPP,
    PLAYER_FLAGS_AFK_LIKE_CPP, PLAYER_FLAGS_CONTESTED_PVP_LIKE_CPP, PLAYER_FLAGS_DND_LIKE_CPP,
    PLAYER_FLAGS_GHOST_LIKE_CPP, PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP, SKILL_ENCHANTING_LIKE_CPP,
    SPELL_PVP_RULES_ENABLED_LIKE_CPP,
};
#[cfg(test)]
pub(crate) use wow_world_entities::spell_click_values::MAX_GAMEOBJECT_SLOT_LIKE_CPP;
#[cfg(test)]
pub(crate) use wow_world_spell::spell_cast_adapter::SPELL_CAST_SOURCE_NORMAL_LIKE_CPP;

/// Live seam for C++ `ScriptMgr::OnAreaTrigger`: a ported content script receives the mutable session and returns the same consumed/not-consumed boolean that controls C++ handler continuation.
pub type AreaTriggerScriptDispatcherLikeCpp =
    Arc<dyn Fn(&mut WorldSession, ScriptIdLikeCpp, u32, bool) -> bool + Send + Sync>;

#[cfg(test)]
use wow_world_core::session::state::config::GivePlayerXpScriptDispatcherLikeCpp;

#[cfg(test)]
use wow_world_instances::{
    REST_FLAG_IN_TAVERN_LIKE_CPP, TRANSFER_ABORT_DIFFICULTY_LIKE_CPP, TRANSFER_ABORT_ERROR_LIKE_CPP,
};
const REST_OFFLINE_WILDERNESS_BUBBLE_LIKE_CPP: f32 = 0.031;
const REST_OFFLINE_TAVERN_OR_CITY_BUBBLE_LIKE_CPP: f32 = 0.125;
const REST_ONLINE_INGAME_BUBBLE_LIKE_CPP: f32 = 0.125;
#[cfg(test)]
const MAP_INSTANCE_LIKE_CPP: u8 = 1;
#[cfg(test)]
const MAP_RAID_LIKE_CPP: u8 = 2;
#[cfg(test)]
const PLAYER_FLAGS_PVP_TIMER_LIKE_CPP: u32 = 0x0004_0000;
#[cfg(test)]
pub(crate) const TRADE_STATUS_PLAYER_BUSY_LIKE_CPP: u8 = 0;
#[cfg(test)]
use wow_world_core::session::PLAYER_LOCAL_FLAG_WAR_MODE_LIKE_CPP;
pub(crate) use wow_world_entities::TELE_TO_NONE_LIKE_CPP;
#[cfg(test)]
const SUMMON_PROPERTIES_ONLY_VISIBLE_TO_SUMMONER_LIKE_CPP: u32 = 0x0000_0010;
#[cfg(test)]
const SUMMON_PROPERTIES_ONLY_VISIBLE_TO_SUMMONER_GROUP_LIKE_CPP: u32 = 0x0001_0000;

#[cfg(test)]
const PACKET_SPOOF_BAN_REASON_LIKE_CPP: &str = "DOS (Packet Flooding/Spoofing";
#[cfg(test)]
const PACKET_SPOOF_BAN_AUTHOR_LIKE_CPP: &str = "Server: AutoDOS";

use wow_packet::WorldPacket;

// C++ `SpellCastSource::Normal` is encoded in the six-bit Cast GUID subtype.
// The capture contract validates this field rather than treating it as a runtime counter, so keep the canonical numeric value here.

#[cfg(test)]
pub(crate) use wow_entities::PlayerFavoriteAppearanceStateLikeCpp as FavoriteAppearanceStateLikeCpp;

#[cfg(test)]
pub(crate) use wow_world_core::session::battle_pet_adapter::BATTLE_PET_FLAGS_CONTROL_TYPE_APPLY_LIKE_CPP;
#[cfg(test)]
pub(crate) const BATTLE_PET_CAGE_ITEM_ID_LIKE_CPP: u32 = 82_800;
#[allow(dead_code)]
pub(crate) const BATTLE_PET_BREED_QUALITY_RARE_LIKE_CPP: u8 = 3;
#[cfg(test)]
pub(crate) use wow_world_inventory::BATTLE_PET_SPELL_VISUAL_UNCAGE_PET_LIKE_CPP;

pub use wow_world_core::session::SharedCanonicalMapManager;
pub use wow_world_core::session::{
    LIQUID_MAP_IN_WATER_LIKE_CPP, LIQUID_MAP_UNDER_WATER_LIKE_CPP, virtual_realm_address_like_cpp,
};
#[cfg(test)]
pub(crate) use wow_world_social::{
    DUEL_COUNTDOWN_MS_LIKE_CPP, SPELL_DUEL_BEG_LIKE_CPP, SPELL_DUEL_LIKE_CPP,
    SPELL_MOUNTED_DUEL_LIKE_CPP,
};

// Compatibility paths while #578 moves cast consumers out of the Session adapter.
pub(crate) use wow_entities::PendingSpellCastRequestLikeCpp as RepresentedPendingSpellCastRequestLikeCpp;
pub use wow_entities::{SpellCastBattlePetItemModifiersLikeCpp, SpellCastMetadata, SpellCastState};

/// Compatibility name while handler modules move to the Player-owned type.
pub use wow_entities::PlayerGossipOptionLikeCpp as GossipOptionInfo;

/// Compatibility name retained while handlers move onto Player-owned inventory commands and queries; the concrete record is owned by `wow_entities::Player`.
pub use wow_entities::PlayerInventoryItem as InventoryItem;

#[cfg(test)]
pub(crate) use wow_entities::{
    PlayerEquipmentSetLikeCpp as RepresentedEquipmentSetLikeCpp,
    PlayerEquipmentSetTypeLikeCpp as RepresentedEquipmentSetTypeLikeCpp,
    PlayerEquipmentSetUpdateStateLikeCpp as RepresentedEquipmentSetUpdateStateLikeCpp,
};

use wow_world_core::session::WRATH_OF_THE_LICH_KING_MAX_LEVEL_LIKE_CPP;
#[cfg(test)]
use wow_world_core::session::{
    FIRST_LOGIN_START_REPUTATION_ALLIANCE_FACTIONS_LIKE_CPP,
    FIRST_LOGIN_START_REPUTATION_COMMON_FACTIONS_LIKE_CPP,
    FIRST_LOGIN_START_REPUTATION_HORDE_FACTIONS_LIKE_CPP, connection_identity::unix_now,
};

pub use wow_entities::AuraApplicationLikeCpp as AuraApplication;
pub use wow_entities::{RepresentedAuraEffectAmountLikeCpp, RepresentedAuraEffectLikeCpp};

pub(crate) const SPELL_AURA_INTERRUPT_FLAG_LOOTING_LIKE_CPP: u32 = 0x0000_0800;
#[cfg(test)]
mod test_reexports;
#[cfg(test)]
pub(crate) use test_reexports::*;

#[cfg(test)]
#[path = "../../unit_tests/session_tests.rs"]
mod tests;
