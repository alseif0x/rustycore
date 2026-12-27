//! Shared session owners for the world shell and Core.

pub use crate::player_directory as directory;

mod prelude;
pub use prelude::{
    AFLAG_NOCASTER_LIKE_CPP, AFLAG_SCALABLE_LIKE_CPP, PLAYER_FLAGS_AFK_LIKE_CPP,
    PLAYER_FLAGS_CONTESTED_PVP_LIKE_CPP, PLAYER_FLAGS_DND_LIKE_CPP, PLAYER_FLAGS_GHOST_LIKE_CPP,
    PLAYER_FLAGS_NO_XP_GAIN_LIKE_CPP, PLAYER_FLAGS_RESTING_LIKE_CPP,
    PLAYER_FLAGS_VOID_UNLOCKED_LIKE_CPP, SKILL_ENCHANTING_LIKE_CPP, SharedCanonicalMapManager,
};

pub mod character_availability;
pub mod player_controller;
pub use player_controller::SessionPlayerController;
pub mod gameplay_limits;
pub use gameplay_limits::MAX_QUEST_LOG_SIZE_LIKE_CPP;
pub mod battle_pet_adapter;
#[cfg(any(test, feature = "test-fixtures"))]
pub use battle_pet_adapter::RepresentedBattlePetCageItemLikeCpp;
pub use battle_pet_adapter::{
    BATTLE_PET_FLAG_FANFARE_NEEDED_LIKE_CPP, BATTLE_PET_SLOT_COUNT_LIKE_CPP,
    DEFAULT_MAX_BATTLE_PETS_PER_SPECIES_LIKE_CPP, RepresentedBattlePetCalculatedStatsLikeCpp,
    RepresentedBattlePetDataLikeCpp, RepresentedBattlePetLevelCriteriaLikeCpp,
    RepresentedBattlePetQueryCompanionLikeCpp, RepresentedBattlePetSaveInfoLikeCpp,
    RepresentedBattlePetSlotLikeCpp,
};

pub mod connection_identity;
pub use connection_identity::{
    PacketCounterLikeCpp, PacketSpoofPendingBanLikeCpp, PacketSpoofPendingBanTargetLikeCpp,
    SessionState, unix_now_ms_like_cpp, virtual_realm_address_like_cpp,
};

// #1263 C2 capture surface: the login/detach/fallback location observation record
// and its name helper. The production decision points are `instances/map_key.rs`
// plus the two `wow-world` session roots that report a login attach or a
// far-transfer detach.
pub use instances::map_key::{RuntimeLocationCaptureLikeCpp, session_state_name_like_cpp};

mod canonical_access;
pub use canonical_access::AllocatedSceneDeliveryLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use canonical_access::NpcInteractionFixtureRefsLikeCpp;
pub use canonical_access::QuestEligibilityAccessLikeCpp;
pub use canonical_access::{AuraConditionAccessBuilderLikeCpp, AuraNpcAccessBuilderLikeCpp};
#[cfg(any(test, feature = "test-fixtures"))]
pub use canonical_access::{
    AuraDismountPetFixtureRefsLikeCpp, AuraMountControlFixtureRefsLikeCpp,
    AuraRemovalFixtureRefsLikeCpp,
};
pub use canonical_access::{
    AuraMountControlAccessLikeCpp, AuraStatsAccessBuilderLikeCpp, PlayerAuraRemovalAccessLikeCpp,
    SelectedAuraEffectRefresh, SelectedAuraKind, SelectedAuraRefresh,
    selected_aura_refreshes_timers,
};
pub use canonical_access::{
    CoreXPGainAccessLikeCpp, EncounterStartPlayerOutcomeLikeCpp, EquipmentSetCombatAccessLikeCpp,
    EquipmentSetUseAccessLikeCpp, GroupDifficultyAccessLikeCpp, InstanceLockManagerAccessLikeCpp,
    InstancePlayerAccessLikeCpp, InventoryPlayerProjectionLikeCpp, InventoryValuationAccessLikeCpp,
    LootReleaseAccessLikeCpp, LootReleaseOwnerAccessLikeCpp, LootReleaseStatsInputsLikeCpp,
    NpcInteractionAccessLikeCpp, OwnedCollectionsAccessLikeCpp, OwnedEquipmentSetsAccessLikeCpp,
    OwnedInventoryAccessLikeCpp, OwnedItemModifiersAccessLikeCpp, OwnedItemSetAccessLikeCpp,
    OwnedLootAuthorityLookupOutcomeLikeCpp, OwnedPlayerCurrencyAccessLikeCpp,
    OwnedSpellAcquisitionAccessLikeCpp, PROC_FLAG_ENCOUNTER_START_LIKE_CPP,
    PlayerAcquisitionOwnerAccessLikeCpp, PlayerConditionAccessLikeCpp,
    PlayerGroupOwnerAccessLikeCpp, PlayerRegistryHydrationAccessLikeCpp,
    PlayerStatApplicationCause, PlayerStatAuraCatalogs, PlayerStatAuraView, PlayerStatCalculator,
    PlayerStatCatalogs, PlayerStatComputation, PlayerStatComputationRequest, PlayerStatFacts,
    PlayerStatWeaponFacts, PlayerStatsAccessLikeCpp, QuestObjectiveAccessLikeCpp,
    QuestRewardPlayerAccessLikeCpp,
    SPELL_AURA_INTERRUPT_FLAGS2_START_OF_DUNGEON_ENCOUNTER_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAGS2_START_OF_ENCOUNTER_LIKE_CPP, TrainerInteractionRoleAccessLikeCpp,
    VisibilityRefreshAccessLikeCpp, apply_at_end_of_encounter_to_player_like_cpp,
    apply_at_start_of_encounter_to_player_like_cpp,
    apply_battleground_leave_encounter_cleanup_like_cpp, apply_player_stat_computation,
    looted_corpse_decay_secs_like_cpp, trigger_delayed_scenes_for_core_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use canonical_access::{CoreXPGainFixtureRefsLikeCpp, PlayerConditionFixtureRefsLikeCpp};
pub use canonical_access::{
    ForceDeselectRuntimeOutcomeLikeCpp, execute_force_deselect_on_canonical_map_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use canonical_access::{
    KnownSpellsFixtureSourceLikeCpp, PlayerQuestGameplayFixtureSourceLikeCpp,
};
pub use canonical_access::{
    OwnedItemEnchantmentAccessLikeCpp, apply_enchantment_template_from_store_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use canonical_access::{StatsAuraFixtureRefs, StatsCombatFixtureRefs, StatsFixtureRefs};
pub use canonical_access::{TradeCommitTargetLikeCpp, TradePairAccessLikeCpp, TradeSideLikeCpp};
mod catalogs;
mod connection;
mod construction;
mod instances;
mod money;
pub use money::{PlayerCurrencyDelta, currency_max_quantity_cpp};
mod movement;
mod runtime_policy_access;
mod world_state;
pub use movement::MovementTransportMembershipLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use movement::RegistrySyncInputs;
pub use movement::{PlayerRegistryControlBindingLikeCpp, PlayerRegistrySyncAccessLikeCpp};
mod condition_objects;
mod player_presentation;
mod visibility;
pub use player_presentation::{LIQUID_MAP_IN_WATER_LIKE_CPP, LIQUID_MAP_UNDER_WATER_LIKE_CPP};
pub use visibility::{
    ConversationLineConditionExtrasLikeCpp, is_conversation_line_condition_met_for_player_like_cpp,
    is_conversation_line_condition_met_for_player_with_extras_like_cpp,
    is_conversation_line_condition_met_like_cpp,
};
mod pet_dismissal;
mod pet_loading;
mod player_vitals_adapter;
pub use pet_loading::CharacterPetStableRowLikeCpp;
mod spell_state;
pub use spell_state::{
    AppliedAuraEffectLikeCpp, PlayerAuraEffectLikeCpp, player_aura_effects_all_like_cpp,
    player_aura_effects_by_spell_aura_type_like_cpp,
    player_aura_effects_full_by_spell_aura_type_like_cpp,
};
mod quest_dialog;
mod spell_pet_catalogs;
pub use quest_dialog::{
    pet_type_from_db_like_cpp, power_type_from_u8_like_cpp,
    primary_power_type_for_player_class_like_cpp, react_state_from_db_like_cpp,
};
mod item_modifiers;
mod player_items;
mod quest_catalog_queries;
pub use item_modifiers::{
    RepresentedScalingStatContextLikeCpp, player_class_mask_for_talent_like_cpp,
    player_class_mask_for_transmog_like_cpp,
};
mod player_melee_application;
pub use player_melee_application::begin_combat_ref_on_map_like_cpp;
mod chat;
mod faction_reactions;
mod social;
pub use faction_reactions::{
    AttackReputationFactionSnapshotLikeCpp, FactionReactionCatalogs, FactionReactionError,
    FactionReactionOwner, RepresentedFactionReactionInputLikeCpp,
    RepresentedGetReactionInputLikeCpp, ReputationGainSourceLikeCpp, resolve_faction_reaction,
    resolve_faction_reaction_with_raid,
};
mod combat;
mod condition_snapshots;
mod unit_condition_snapshots;
pub use combat::{
    DAMAGE_DROWNING_LIKE_CPP, DAMAGE_EXHAUSTED_LIKE_CPP, DAMAGE_FALL_LIKE_CPP,
    DAMAGE_FALL_TO_VOID_LIKE_CPP, DAMAGE_FIRE_LIKE_CPP, DAMAGE_LAVA_LIKE_CPP,
    DAMAGE_SLIME_LIKE_CPP, PLAYER_FLAGS_IN_PVP_LIKE_CPP, PlayerDamageResultLikeCpp,
    SPELL_PVP_RULES_ENABLED_LIKE_CPP,
};
pub use condition_snapshots::{
    FullPlayerConditionContextLikeCpp, build_condition_unit_snapshot_for_creature_like_cpp,
    build_smart_event_condition_filter_on_map_like_cpp,
    evaluate_condition_list_for_player_like_cpp,
    evaluate_creature_template_vehicle_conditions_for_player_like_cpp,
    evaluate_spell_proc_conditions_on_map_like_cpp,
    evaluate_vehicle_spell_conditions_for_player_like_cpp, global_condition_mgr_store_like_cpp,
    is_area_trigger_client_conditions_met_for_player_like_cpp,
};
pub use unit_condition_snapshots::{
    build_unit_condition_snapshot_for_creature_like_cpp,
    build_unit_condition_snapshot_for_player_like_cpp,
    evaluate_unit_condition_id_for_creature_like_cpp,
    evaluate_unit_condition_id_for_player_like_cpp,
};
mod admission;
pub use admission::packet_spoof_max_packet_counter_allowed_like_cpp;
mod battleground_adapter;
mod lifecycle_ops;
mod npc_interaction;
mod player_registry_binding;
mod player_save_owner;
pub use player_save_owner::{
    AcknowledgedPlayerSaveLikeCpp, CapturedPlayerSaveLikeCpp, PlayerSaveOperationAccessLikeCpp,
    PlayerSaveOwnerAccessLikeCpp, PlayerSaveReceiptLikeCpp, PlayerSaveSessionInputsLikeCpp,
};
mod publication;
#[cfg(any(test, feature = "test-fixtures"))]
pub use battleground_adapter::RepresentedBattlegroundQueueSlotLikeCpp;
pub use battleground_adapter::{
    RepresentedBattlefieldListLikeCpp, RepresentedBattlefieldPortLikeCpp,
    RepresentedBattlegroundQueueTypeIdLikeCpp, RepresentedBattlemasterHelloLikeCpp,
    RepresentedBattlemasterJoinArenaLikeCpp, RepresentedBattlemasterJoinLikeCpp,
    RepresentedBattlemasterJoinSkirmishLikeCpp, battleground_queue_type_id_from_packed_like_cpp,
};
pub use publication::{
    PacketPublicationAccessLikeCpp, PreparedPlayerVisiblePacket, PreparedSelectedAuraUpdate,
    prepare_player_visible_packet, prepare_selected_aura_update,
};

mod social_requests;
pub use social_requests::RepresentedWargameInviteAcceptanceLikeCpp;
mod taxi;
mod taxi_contracts;
pub use taxi_contracts::{PLAYER_FLAGS_TAXI_BENCHMARK_LIKE_CPP, RepresentedActivateTaxiLikeCpp};

mod creature_aggro_contracts;
pub use creature_aggro_contracts::{
    CREATURE_SPELL_LIVE_EVALUABLE_TARGET_FLAGS_LIKE_CPP, CreatureAggroConfigLikeCpp,
    CreatureSpellAuraRestrictionDecisionLikeCpp, CreatureSpellLocationRequirementDecisionLikeCpp,
    CreatureSpellShapeshiftDecisionLikeCpp, CreatureSpellTargetRestrictionDecisionLikeCpp,
    DEFAULT_VISIBILITY_BGARENAS_LIKE_CPP,
    spell_has_no_unrepresented_runtime_hooks_from_authority_like_cpp,
};

mod creature_spell_metadata;
pub use creature_spell_metadata::creature_ai_spell_difficulty_chain_like_cpp;

mod logout_wait;
pub use logout_wait::{
    GM_FREEZE_SPELL_ID_LIKE_CPP, LogoutAdmissionSnapshotLikeCpp,
    effective_instant_logout_permission_like_cpp,
    effective_join_dungeon_finder_permission_like_cpp,
};

mod stand_state_adapter;
#[cfg(any(test, feature = "test-fixtures"))]
pub use stand_state_adapter::RepresentedLiveApplicationLikeCpp;
pub use stand_state_adapter::{
    RepresentedLiveIntentAppliedLikeCpp, RepresentedLiveIntentApplyOutcomeLikeCpp,
    RepresentedLiveIntentLikeCpp, RepresentedStandChannelCancellationBoundary,
    RepresentedStandStateChangedLikeCpp,
};

mod character_customization;
pub use character_customization::{
    RepresentedAlterAppearanceLikeCpp, RepresentedConfirmBarbersChoiceLikeCpp,
    RepresentedConfirmRespecWipeLikeCpp, RepresentedTalentRespecVisualSpellCastLikeCpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use character_customization::{
    RepresentedTalentResetScriptHookLikeCpp, RepresentedTalentRespecCriteriaEventLikeCpp,
};

mod player_spell_records;
#[cfg(any(test, feature = "test-fixtures"))]
pub use player_spell_records::is_non_durable_skill_tombstone_like_cpp;
pub use player_spell_records::{RepresentedPlayerSkillLikeCpp, RepresentedPlayerSkillStateLikeCpp};
pub use player_spell_records::{
    canonical_player_skill_record_like_cpp, represented_player_skill_record_like_cpp,
    represented_skill_records_from_values_like_cpp, represented_skill_values_from_records_like_cpp,
};
mod trait_configs;

mod spell_click_values;
pub use spell_click_values::RepresentedGameObjectAccessLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use spell_click_values::{
    RepresentedVehicleBaseMovementLikeCpp, RepresentedVehicleDismissMovementLikeCpp,
    RepresentedVehicleEnterRequestLikeCpp, RepresentedVehicleSeatChangeRequestLikeCpp,
    RepresentedVehicleSeatSpellClickRequestLikeCpp,
};

mod progression;
#[cfg(any(test, feature = "test-fixtures"))]
pub use progression::PlayerSkillTestFixtureLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use progression::{
    FIRST_LOGIN_START_REPUTATION_ALLIANCE_FACTIONS_LIKE_CPP,
    FIRST_LOGIN_START_REPUTATION_COMMON_FACTIONS_LIKE_CPP,
    FIRST_LOGIN_START_REPUTATION_HORDE_FACTIONS_LIKE_CPP,
};
pub use progression::{
    MAX_SPECIALIZATIONS_LIKE_CPP, ReputationCriteriaSnapshotLikeCpp,
    collect_reputation_criteria_snapshot_like_cpp,
    dispatch_reputation_criteria_snapshot_canonical_like_cpp, initialize_factions_packet_like_cpp,
    set_faction_standing_packet_like_cpp, set_forced_reactions_packet_like_cpp,
};

mod rest_progression;
#[cfg(any(test, feature = "test-fixtures"))]
pub use rest_progression::RestMgrTestFixtureLikeCpp;

mod progression_adapters;
pub use progression_adapters::WRATH_OF_THE_LICH_KING_MAX_LEVEL_LIKE_CPP;
mod xp_grants;

pub use spell_click_values::RepresentedCreatureAccessLikeCpp;

mod persistence;
pub use persistence::{
    PlayerMoneyTransactionSessionAccessLikeCpp, plan_player_currency_save_for_store_like_cpp,
};
pub mod persistence_capabilities;

mod action_bar_adapter;
pub use action_bar_adapter::{
    action_button_action_like_cpp, action_button_type_like_cpp, make_action_button_like_cpp,
    set_active_player_update_bit_like_cpp,
};
mod collection_adapter;
mod collections;
pub use collection_adapter::{TOY_FLAG_FAVORITE_LIKE_CPP, TOY_FLAG_HAS_FANFARE_LIKE_CPP};
pub use collections::{
    ACHIEVEMENT_FLAG_ACCOUNT_LIKE_CPP, ACHIEVEMENT_FLAG_COUNTER_LIKE_CPP,
    ACHIEVEMENT_FLAG_GUILD_LIKE_CPP, ACHIEVEMENT_FLAG_HIDDEN_LIKE_CPP,
    ACHIEVEMENT_FLAG_REALM_FIRST_KILL_LIKE_CPP, ACHIEVEMENT_FLAG_REALM_FIRST_REACH_LIKE_CPP,
    ACHIEVEMENT_FLAG_SHOW_GUILD_MEMBERS_LIKE_CPP, ACHIEVEMENT_FLAG_TRACKING_FLAG_LIKE_CPP,
    AccountCriteriaEvaluationOutcomeLikeCpp, AchievementCriteriaUpdateOutcomeLikeCpp,
    AchievementThresholdRuleLikeCpp, CRITERIA_FAIL_EVENT_LEAVE_BATTLEGROUND_LIKE_CPP,
    CRITERIA_FLAG_CU_ACCOUNT_LIKE_CPP, CRITERIA_FLAG_CU_GUILD_LIKE_CPP,
    CRITERIA_FLAG_CU_PLAYER_LIKE_CPP, CriteriaEntryLikeCpp, CriteriaEventEvalOptionsLikeCpp,
    CriteriaProgressModeLikeCpp, CriteriaTreeCatalogLikeCpp, CriteriaTreeNodeLikeCpp,
    CriteriaTreeOperatorLikeCpp, CriteriaTypeLikeCpp, GuildAchievementFlushSummaryLikeCpp,
    GuildAchievementRegistryLikeCpp, GuildAchievementStateLikeCpp,
    GuildCompletedAchievementLikeCpp, GuildCriteriaEvaluationOutcomeLikeCpp,
    GuildCriteriaProgressEntryLikeCpp, TimedCriteriaTrackerLikeCpp,
    WOTLK_EXALTED_FACTION_ACHIEVEMENTS_LIKE_CPP, WOTLK_EXALTED_FACTIONS_CRITERION_ID,
    WOTLK_HONORABLE_KILL_ACHIEVEMENTS_LIKE_CPP, WOTLK_HONORABLE_KILLS_CRITERION_ID,
    WOTLK_LEVEL_ACHIEVEMENTS_LIKE_CPP, WOTLK_QUEST_COUNT_ACHIEVEMENTS_LIKE_CPP,
    WOTLK_QUEST_COUNT_CRITERION_ID, WOTLK_REACH_LEVEL_CRITERION_ID,
    build_all_account_criteria_packet_like_cpp, builtin_wotlk_rules_for_criteria_type_like_cpp,
    calculate_honorable_kill_honor_like_cpp, collect_account_criteria_ids_from_db2_like_cpp,
    collect_criteria_ids_for_achievement_like_cpp, compute_next_criteria_counter_like_cpp,
    criteria_tree_flags, evaluate_account_criteria_event_like_cpp,
    evaluate_criteria_tree_event_canonical_like_cpp, evaluate_event_on_guild_like_cpp,
    format_guild_achievement_guids_csv_like_cpp, global_guild_achievement_registry_like_cpp,
    hk_honor_at_level_f_like_cpp, hydrate_guild_achievements_from_port_like_cpp,
    hydrate_session_pet_stable_from_directory_like_cpp,
    load_criteria_tree_catalog_from_data_dir_like_cpp, parse_guild_achievement_guids_csv_like_cpp,
    persist_guild_achievements_snapshot_like_cpp,
    persist_player_achievements_and_criteria_like_cpp, xp_gray_level_like_cpp,
};

mod appearance;
mod raid_profile_values;
pub use raid_profile_values::{
    player_cuf_profile_from_packet_like_cpp, player_cuf_profile_to_packet_like_cpp,
};
mod scene_scripts;
pub use scene_scripts::{
    SceneScriptCatalogViewLikeCpp, SceneScriptDispatchOutcomeLikeCpp, SceneScriptEventKindLikeCpp,
    SceneScriptEventLikeCpp, SceneScriptHandlerLikeCpp, SceneScriptRegistryLikeCpp,
    dispatch_scene_script_event_like_cpp, global_scene_script_registry_like_cpp,
};
mod conversation_scripts;
pub use conversation_scripts::{
    ConversationScriptEventKindLikeCpp, ConversationScriptEventLikeCpp,
    ConversationScriptHandlerLikeCpp, ConversationScriptRegistryLikeCpp,
    global_conversation_script_registry_like_cpp,
};
mod quest_smart_ai_hook;
pub use quest_smart_ai_hook::{
    QuestSmartAiDispatchHookLikeCpp, dispatch_quest_smart_ai_hook_like_cpp,
    register_quest_smart_ai_dispatch_hook_like_cpp,
};
mod smart_ai_interactive_hook;
pub use smart_ai_interactive_hook::{
    BgFlagDropHookLikeCpp, GossipHelloSmartAiDispatchHookLikeCpp,
    GossipSelectSmartAiDispatchHookLikeCpp, PassengerBoardedSmartAiDispatchHookLikeCpp,
    ReceiveEmoteSmartAiDispatchHookLikeCpp, SmartGossipHookOutcomeLikeCpp,
    dispatch_bg_flag_drop_hook_like_cpp, dispatch_gossip_hello_smart_ai_hook_like_cpp,
    dispatch_gossip_select_smart_ai_hook_like_cpp,
    dispatch_passenger_boarded_smart_ai_hook_like_cpp,
    dispatch_receive_emote_smart_ai_hook_like_cpp, register_bg_flag_drop_hook_like_cpp,
    register_gossip_hello_smart_ai_dispatch_hook_like_cpp,
    register_gossip_select_smart_ai_dispatch_hook_like_cpp,
    register_passenger_boarded_smart_ai_dispatch_hook_like_cpp,
    register_receive_emote_smart_ai_dispatch_hook_like_cpp,
};
mod smart_ai_combat_hook;
pub use smart_ai_combat_hook::{
    CombatSmartAiDispatchHookLikeCpp, SmartCombatHookEventLikeCpp,
    dispatch_combat_smart_ai_hook_like_cpp, has_combat_smart_ai_dispatch_hook_like_cpp,
    register_combat_smart_ai_dispatch_hook_like_cpp,
};
mod world_script_hooks;
pub use world_script_hooks::{
    WorldScriptDispatchHookLikeCpp, WorldScriptEventLikeCpp, WorldScriptHookOutcomeLikeCpp,
    dispatch_world_script_hook_like_cpp, dispatch_world_script_with_hook_like_cpp,
    has_world_script_dispatch_hook_like_cpp, register_world_script_dispatch_hook_like_cpp,
};
mod cinematic_adapter;

mod creature_spawn_contracts;
mod world_entities;
pub use creature_spawn_contracts::{
    CreatureCreateDisplaySelectionLikeCpp, CreatureCreateModelScalarsLikeCpp,
};
mod creature_canonical_adapter;
mod loot;
pub use creature_canonical_adapter::{
    add_canonical_creature_respawn_info_and_remove_map_object_on_locked_map_like_cpp,
    add_canonical_creature_respawn_info_and_remove_map_object_on_map_like_cpp,
    relocate_canonical_creature_map_object_on_map_like_cpp,
    remove_canonical_creature_map_object_on_locked_map_like_cpp,
    remove_canonical_creature_map_object_on_map_like_cpp,
    remove_canonical_respawn_time_on_locked_map_like_cpp,
    remove_canonical_respawn_time_on_map_like_cpp,
};

pub mod player_binding;
pub mod profession_skills;
pub use profession_skills::{
    BONUS_SKILL_LEVELS_LIKE_CPP, LOCK_KEY_ITEM_LIKE_CPP, LOCK_KEY_SKILL_LIKE_CPP,
    LOCK_KEY_SPELL_LIKE_CPP, LOCKTYPE_LOCKPICKING_LIKE_CPP, OpenLockCheckLikeCpp,
    SKILL_ARCHAEOLOGY_LIKE_CPP, SKILL_CLASSIC_HERBALISM_LIKE_CPP, SKILL_CLASSIC_MINING_LIKE_CPP,
    SKILL_ENGINEERING_LIKE_CPP, SKILL_FISHING_SKILL_LIKE_CPP, SKILL_HERBALISM_LIKE_CPP,
    SKILL_INSCRIPTION_LIKE_CPP, SKILL_JEWELCRAFTING_LIKE_CPP, SKILL_LOCKPICKING_LIKE_CPP,
    SKILL_LOGGING_LIKE_CPP, SKILL_MINING_LIKE_CPP, SKILL_NORTHREND_HERBALISM_LIKE_CPP,
    SKILL_NORTHREND_MINING_LIKE_CPP, SKILL_OUTLAND_HERBALISM_LIKE_CPP,
    SKILL_OUTLAND_MINING_LIKE_CPP, SKILL_SKINNING_LIKE_CPP, SPELL_ATTR1_NO_SKILL_INCREASE_LIKE_CPP,
    SkillUpConfigLikeCpp, can_open_lock_like_cpp, clear_fishing_steps_for_player_like_cpp,
    clear_gameobject_skillups_like_cpp, compute_gather_skill_chance_like_cpp,
    fishing_steps_needed_to_level_up_like_cpp, gameobject_skillup_recorded_like_cpp,
    record_gameobject_skillup_like_cpp, skill_by_lock_type_like_cpp, skill_gain_chance_like_cpp,
    skinning_required_skill_343_like_cpp,
};
pub mod player_choice;
pub use player_binding::PlayerIdentityBootstrapLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use player_binding::PlayerTransportLoginStateLikeCpp;
pub use player_binding::{
    PLAYER_LOCAL_FLAG_OVERRIDE_TRANSPORT_SERVER_TIME_LIKE_CPP, PLAYER_LOCAL_FLAG_WAR_MODE_LIKE_CPP,
};
pub use player_choice::{
    PlayerChoiceRegistryLikeCpp, PlayerChoiceResponseCallbackLikeCpp,
    PlayerChoiceResponseEventLikeCpp, build_display_player_choice_packet_like_cpp,
    global_player_choice_registry_like_cpp, parse_session_locale_like_cpp,
    resolve_player_choice_store_like_cpp, send_player_choice_for_hub_like_cpp,
};

pub mod movement_protocol;
pub use movement_protocol::{
    UnitMoveTypeLikeCpp, creature_movement_spline_speed_opcode_like_cpp,
    player_movement_speed_opcodes_like_cpp,
};
pub mod pets;

pub mod time_synchronization;
pub use time_synchronization::{TimeSynchronizationStateLikeCpp, game_time_ms_like_cpp};

mod host;
pub mod mailbox;
pub mod state;
pub use catalogs::InventoryValuationCatalogViewLikeCpp;
pub use host::SessionHubHostLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use state::BattlegroundState;
pub use state::hub_support::{
    default_display_id, player_effective_team_for_race_and_flags_cpp, player_team_for_race_cpp,
    player_team_id_for_race_cpp,
};
pub use state::{DeathPolicyLikeCpp, SessionPassKind, SessionWorldConfig};
pub use state::{HubMut, HubRef};
pub use state::{SessionCatalogs, SessionCore, SessionDriverPhaseLikeCpp};

pub mod map_admission;
pub use map_admission::{MMapRuntimeConfigLikeCpp, WaypointPathResolverLikeCpp};

pub mod catalog_capabilities;
pub use catalog_capabilities::CharacterCreationCatalogsLikeCpp;
pub use catalog_capabilities::GroupInvitePolicyLikeCpp;
pub use catalog_capabilities::ObjectMgrCatalogsLikeCpp;
pub use catalog_capabilities::PlayerBootstrapCatalogsLikeCpp;
pub use catalog_capabilities::PlayerRestRatePolicyLikeCpp;
pub use catalog_capabilities::SessionIdGeneratorsLikeCpp;
pub use catalog_capabilities::{ChatPolicyCatalogsLikeCpp, SupportFeaturePolicyLikeCpp};
pub use catalog_capabilities::{ItemValuationCatalogsLikeCpp, ProgressionCatalogsLikeCpp};

#[cfg(any(test, feature = "test-fixtures"))]
pub mod test_support;
#[cfg(any(test, feature = "test-fixtures"))]
pub use test_support::test_fixtures::PlayerBootstrapCatalogTestFixtureLikeCpp;
