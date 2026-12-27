//! Canonical entity model.
//!
//! C++ refs:
//! - `game/Entities/Object/Object.h`
//! - `game/Entities/Object/Object.cpp`
//! - `game/Entities/Object/ObjectGuid.h`

mod area_trigger;
mod bag;
mod character_rules;
mod conversation;
mod corpse;
mod creature;
pub mod creature_create;
mod dynamic_object;
mod game_object;
mod item;
mod mail;
mod object;
mod object_accessor;
mod pet;
mod player;
mod player_bg_entry_point;
mod player_cinematic_location;
mod player_dk_runes;
mod player_duel;
mod player_gameplay_state;
#[cfg(test)]
#[path = "../unit_tests/player_interaction_data_tests.rs"]
mod player_interaction_data_tests;
pub mod player_rules;
mod player_scene;
mod quest_objectives;
mod scene_object;
mod spell_cast;
mod totem;
mod trait_config_state;
mod transport;
mod transport_spline;
pub use trait_config_state::PlayerTraitConfigSaveState;
mod unit;
mod unit_subsystems;
mod update_fields;
mod vehicle;
mod world_object;

pub use character_rules::represented_character_rename_name_result_like_cpp;
pub use mail::PlayerMailItemRecord;
pub use player::{
    QuestBoundItemObjectiveProgressLikeCpp, QuestItemObjectiveProgressLikeCpp,
    RepresentedPendingBind, is_buyback_slot,
};
pub use player_rules::{
    apply_pct_modifier_to_u32_like_cpp, chair_stand_state_like_cpp,
    item_transmogrification_slot_like_cpp, sanitize_rest_bonus_like_cpp,
    valid_player_rest_state_like_cpp, xp_in_group_rate_like_cpp,
};
pub use quest_objectives::{
    QuestObjective, QuestObjectiveAction, QuestObjectiveRulesLikeCpp,
    ThresholdQuestObjectiveChangeLikeCpp, apply_quest_item_added_bound_to_statuses_like_cpp,
    apply_quest_item_added_non_bound_to_statuses_like_cpp,
    apply_quest_item_removed_to_statuses_like_cpp, plan_threshold_quest_objective_changes_like_cpp,
    player_has_incomplete_quest_objective_for_object_id_like_cpp,
    represented_can_complete_quest_after_objective_like_cpp,
    represented_quest_objective_completable_like_cpp,
    represented_quest_objective_complete_like_cpp,
};

pub use spell_cast::{
    ActiveAreaSpellLikeCpp, ActiveAutoRepeatSpellLikeCpp, ActiveChannelStateLikeCpp,
    CastExecutionStateLikeCpp, PendingDelayedSpellImpactLikeCpp, PendingNextMeleeSpellLikeCpp,
    PendingSpellCastRequestLikeCpp, SpellCastBattlePetItemModifiersLikeCpp,
    SpellCastLocationLikeCpp, SpellCastMetadata, SpellCastState, SpellCastTargetsLikeCpp,
    SpellCastVisualLikeCpp, SpellConsumedPowerCostsLikeCpp, TRIGGERED_CAST_DIRECTLY_LIKE_CPP,
    TRIGGERED_FULL_MASK_LIKE_CPP, TRIGGERED_IGNORE_CAST_ITEM_LIKE_CPP,
    TRIGGERED_IGNORE_GCD_LIKE_CPP, TRIGGERED_IGNORE_POWER_AND_REAGENT_COST_LIKE_CPP,
    TRIGGERED_IGNORE_SHAPESHIFT_LIKE_CPP, TRIGGERED_IGNORE_SPELL_AND_CATEGORY_CD_LIKE_CPP,
    bind_area_id_like_cpp,
};

pub use area_trigger::{
    AREA_TRIGGER_DATA_BOUNDS_RADIUS_2D_BIT, AREA_TRIGGER_DATA_CASTER_BIT,
    AREA_TRIGGER_DATA_CREATING_EFFECT_GUID_BIT, AREA_TRIGGER_DATA_DECAL_PROPERTIES_ID_BIT,
    AREA_TRIGGER_DATA_DURATION_BIT, AREA_TRIGGER_DATA_EXTRA_SCALE_CURVE_BIT,
    AREA_TRIGGER_DATA_ORBIT_PATH_TARGET_BIT, AREA_TRIGGER_DATA_OVERRIDE_MOVE_CURVE_X_BIT,
    AREA_TRIGGER_DATA_OVERRIDE_MOVE_CURVE_Y_BIT, AREA_TRIGGER_DATA_OVERRIDE_MOVE_CURVE_Z_BIT,
    AREA_TRIGGER_DATA_OVERRIDE_SCALE_CURVE_BIT, AREA_TRIGGER_DATA_PARENT_BIT,
    AREA_TRIGGER_DATA_SPELL_FOR_VISUALS_BIT, AREA_TRIGGER_DATA_SPELL_ID_BIT,
    AREA_TRIGGER_DATA_SPELL_VISUAL_ID_BIT, AREA_TRIGGER_DATA_TIME_TO_TARGET_BIT,
    AREA_TRIGGER_DATA_TIME_TO_TARGET_EXTRA_SCALE_BIT, AREA_TRIGGER_DATA_TIME_TO_TARGET_POS_BIT,
    AREA_TRIGGER_DATA_TIME_TO_TARGET_SCALE_BIT, AREA_TRIGGER_DATA_VISUAL_ANIM_BIT,
    AREA_TRIGGER_FLAG_IS_SERVER_SIDE, AreaTrigger, AreaTriggerCreatePropertiesFlags,
    AreaTriggerDataUpdate, AreaTriggerDataValues, AreaTriggerId, AreaTriggerOrbitInfo,
    AreaTriggerPosition2, AreaTriggerPosition3, AreaTriggerShapeInfo, AreaTriggerShapeType,
    AreaTriggerValuesUpdate, ScaleCurveValues, VisualAnimValues,
    position_is_within_area_trigger_box_like_cpp,
};
pub use bag::{
    Bag, BagCreateError, BagCreateInfo, BagValuesUpdate, CONTAINER_DATA_NUM_SLOTS_BIT,
    CONTAINER_DATA_PARENT_BIT, CONTAINER_DATA_SLOTS_FIRST_BIT, CONTAINER_DATA_SLOTS_PARENT_BIT,
    ContainerDataUpdate, ContainerDataValues, MAX_BAG_SIZE, NULL_SLOT,
};
pub use conversation::{
    CONVERSATION_DATA_ACTORS_BIT, CONVERSATION_DATA_LAST_LINE_END_TIME_BIT,
    CONVERSATION_DATA_LINES_BIT, CONVERSATION_DATA_PARENT_BIT, CONVERSATION_DESPAWN_DELAY_MS,
    Conversation, ConversationActor, ConversationActorType, ConversationDataUpdate,
    ConversationDataValues, ConversationLine, ConversationValuesUpdate,
};
pub use corpse::{
    CORPSE_BONES_EXPIRE_SECS, CORPSE_DATA_CLASS_BIT, CORPSE_DATA_CUSTOMIZATIONS_BIT,
    CORPSE_DATA_DISPLAY_ID_BIT, CORPSE_DATA_DYNAMIC_FLAGS_BIT, CORPSE_DATA_FACTION_TEMPLATE_BIT,
    CORPSE_DATA_FLAGS_BIT, CORPSE_DATA_GUILD_GUID_BIT, CORPSE_DATA_ITEMS_FIRST_BIT,
    CORPSE_DATA_ITEMS_PARENT_BIT, CORPSE_DATA_OWNER_BIT, CORPSE_DATA_PARENT_BIT,
    CORPSE_DATA_PARTY_GUID_BIT, CORPSE_DATA_RACE_ID_BIT, CORPSE_DATA_SEX_BIT,
    CORPSE_DYNFLAG_LOOTABLE, CORPSE_ITEMS, CORPSE_RESURRECTABLE_EXPIRE_SECS, Corpse,
    CorpseCustomizationChoice, CorpseDataUpdate, CorpseDataValues, CorpseType, CorpseValuesUpdate,
};
pub use creature::{
    ActiveTauntLikeCpp, BASE_ATTACK_TIME_LIKE_CPP, CREATURE_NOPATH_EVADE_TIME_MS,
    CREATURE_REGEN_INTERVAL_MS, CREATURE_TAPPERS_SOFT_CAP, Creature,
    CreatureAddToWorldVehicleResetContextLikeCpp, CreatureAddonAuraApplicationLikeCpp,
    CreatureAddonAuraEffectLikeCpp, CreatureAddonLifecycleRecordLikeCpp, CreatureAiOwnershipState,
    CreatureAiState, CreatureAimInitializeOutcomeLikeCpp, CreatureAvoidanceLikeCpp,
    CreatureCombatLogStatsLikeCpp, CreatureCreateLifecycleRecord, CreatureFormationInfoLikeCpp,
    CreatureGuardianRuntimeLikeCpp, CreatureLifecycleMetadata, CreatureLifecyclePlan,
    CreatureLifecycleStats, CreatureLifecycleStep, CreatureLoadFromDbLifecycleRecord,
    CreatureModelDimensions, CreatureMovementInform, CreatureOwnedLoot, CreatureRuntimeAction,
    CreatureRuntimeEvadeReason, CreatureRuntimeLikeCpp, CreatureRuntimePlan, CreatureRuntimeState,
    CreatureRuntimeUpdateContext, CreatureSearchFormationOutcomeLikeCpp,
    CreatureSpawnLifecycleRecord, CreatureSpellClickInform, CreatureTempSummonStateLikeCpp,
    CreatureTemplateLifecycleRecord, CreatureTotemRuntimeLikeCpp, DEFAULT_BOUNDARY_CHECK_TIME_MS,
    DEFAULT_CORPSE_DELAY_SECS, DEFAULT_CREATURE_INTERACTION_PAUSE_TIMER_MS_LIKE_CPP,
    DEFAULT_MONSTER_SIGHT_DISTANCE, DEFAULT_RESPAWN_DELAY_SECS, LOOT_MODE_DEFAULT,
    MAX_AGGRO_RESET_TIME_SECS_LIKE_CPP, MAX_CREATURE_SPELLS, MovementGeneratorType,
    PendingCreatureAddonAuraProvenanceLikeCpp, PendingCreatureNonInstantCastLikeCpp, ReactState,
    RuntimeRepresentedActiveGeneratorLikeCpp, RuntimeRepresentedActiveKeyLikeCpp,
    VISIBILITY_RADIUS_LIKE_CPP, VehicleKitCreateInputLikeCpp, game_time_secs_like_cpp,
    new_runtime_motion_master_like_cpp, normalize_creature_chase_movement_type_like_cpp,
    normalize_creature_random_movement_type_like_cpp, runtime_default_generator_like_cpp,
    temp_summon_type_from_u32_like_cpp,
};
pub use dynamic_object::{
    DYNAMIC_OBJECT_DATA_CAST_TIME_BIT, DYNAMIC_OBJECT_DATA_CASTER_BIT,
    DYNAMIC_OBJECT_DATA_PARENT_BIT, DYNAMIC_OBJECT_DATA_RADIUS_BIT,
    DYNAMIC_OBJECT_DATA_SPELL_ID_BIT, DYNAMIC_OBJECT_DATA_SPELL_VISUAL_ID_BIT,
    DYNAMIC_OBJECT_DATA_TYPE_BIT, DynamicObject, DynamicObjectDataUpdate, DynamicObjectDataValues,
    DynamicObjectType, DynamicObjectValuesUpdate,
};
pub use game_object::{
    BarberChairUseSource, CameraUseSource, CapturePointUseSource, ChairUseSource,
    DEFAULT_DESTRUCTIBLE_BUILDING_DAMAGED_THRESHOLD_LIKE_CPP,
    DEFAULT_DESTRUCTIBLE_BUILDING_MAX_HEALTH_LIKE_CPP, DEFAULT_GAMEOBJECT_RESPAWN_DELAY_SECS,
    DestructibleBuildingModifyOutcomeLikeCpp, DestructibleBuildingTemplateDataLikeCpp,
    DestructibleBuildingWmoDisplaysLikeCpp, FishingHoleUseSource, FlagDropUseSource,
    FlagStandUseSource, GAME_OBJECT_DATA_ART_KIT_BIT, GAME_OBJECT_DATA_CREATED_BY_BIT,
    GAME_OBJECT_DATA_CUSTOM_PARAM_BIT, GAME_OBJECT_DATA_DISPLAY_ID_BIT,
    GAME_OBJECT_DATA_FACTION_TEMPLATE_BIT, GAME_OBJECT_DATA_FLAGS_BIT, GAME_OBJECT_DATA_LEVEL_BIT,
    GAME_OBJECT_DATA_PARENT_BIT, GAME_OBJECT_DATA_PARENT_ROTATION_BIT,
    GAME_OBJECT_DATA_PERCENT_HEALTH_BIT, GAME_OBJECT_DATA_STATE_BIT, GAME_OBJECT_DATA_TYPE_ID_BIT,
    GAMEOBJECT_DATA_CHEST_DUNGEON_ENCOUNTER, GAMEOBJECT_DATA_CHEST_LINKED_TRAP,
    GAMEOBJECT_DATA_CHEST_LOOT, GAMEOBJECT_DATA_CHEST_PERSONAL_LOOT,
    GAMEOBJECT_DATA_CHEST_PUSH_LOOT, GAMEOBJECT_DATA_CHEST_TRIGGERED_EVENT,
    GAMEOBJECT_DATA_CHEST_USE_GROUP_LOOT_RULES, GAMEOBJECT_DATA_DESTRUCTIBLE_CREDIT_PROXY_CREATURE,
    GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGE_EVENT, GAMEOBJECT_DATA_DESTRUCTIBLE_DAMAGED_EVENT,
    GAMEOBJECT_DATA_DESTRUCTIBLE_DESTROYED_EVENT, GAMEOBJECT_DATA_DESTRUCTIBLE_HEALTH_REC,
    GAMEOBJECT_DATA_DESTRUCTIBLE_INTACT_EVENT, GAMEOBJECT_DATA_DESTRUCTIBLE_MODEL_REC,
    GAMEOBJECT_DATA_DESTRUCTIBLE_REBUILDING_EVENT, GAMEOBJECT_DATA_DESTRUCTIBLE_REBUILDING_TIME,
    GAMEOBJECT_DATA_FISHING_HOLE_MAX_RESTOCK, GAMEOBJECT_DATA_FISHING_HOLE_MIN_RESTOCK,
    GAMEOBJECT_DATA_FISHING_HOLE_RADIUS, GAMEOBJECT_DATA_GATHERING_NODE_DESPAWN_DELAY,
    GAMEOBJECT_DATA_GATHERING_NODE_LINKED_TRAP, GAMEOBJECT_DATA_GATHERING_NODE_MAX_LOOTS,
    GAMEOBJECT_DATA_GATHERING_NODE_SPELL, GAMEOBJECT_DATA_GATHERING_NODE_TRIGGERED_EVENT,
    GAMEOBJECT_DATA_GATHERING_NODE_XP_DIFFICULTY, GAMEOBJECT_DATA_SPELL_FOCUS_LINKED_TRAP,
    GAMEOBJECT_DATA_SPELL_FOCUS_RADIUS, GAMEOBJECT_DATA_SPELL_FOCUS_TYPE,
    GAMEOBJECT_DATA_UI_LINK_SPELL_FOCUS_RADIUS, GAMEOBJECT_DATA_UI_LINK_SPELL_FOCUS_TYPE,
    GAMEOBJECT_LOOT_MODE_DEFAULT, GAMEOBJECT_TYPE_AREADAMAGE, GAMEOBJECT_TYPE_BARBER_CHAIR,
    GAMEOBJECT_TYPE_BINDER, GAMEOBJECT_TYPE_BUTTON, GAMEOBJECT_TYPE_CAMERA,
    GAMEOBJECT_TYPE_CAPTURE_POINT, GAMEOBJECT_TYPE_CHAIR, GAMEOBJECT_TYPE_CHEST,
    GAMEOBJECT_TYPE_DESTRUCTIBLE_BUILDING, GAMEOBJECT_TYPE_DOOR,
    GAMEOBJECT_TYPE_DUNGEON_DIFFICULTY, GAMEOBJECT_TYPE_FISHING_HOLE, GAMEOBJECT_TYPE_FISHING_NODE,
    GAMEOBJECT_TYPE_FLAGDROP, GAMEOBJECT_TYPE_FLAGSTAND, GAMEOBJECT_TYPE_GATHERING_NODE,
    GAMEOBJECT_TYPE_GENERIC, GAMEOBJECT_TYPE_GOOBER, GAMEOBJECT_TYPE_GUARDPOST,
    GAMEOBJECT_TYPE_GUILD_BANK, GAMEOBJECT_TYPE_ITEM_FORGE, GAMEOBJECT_TYPE_MAILBOX,
    GAMEOBJECT_TYPE_MAP_OBJECT, GAMEOBJECT_TYPE_MEETINGSTONE, GAMEOBJECT_TYPE_MINI_GAME,
    GAMEOBJECT_TYPE_NEW_FLAG, GAMEOBJECT_TYPE_NEW_FLAG_DROP, GAMEOBJECT_TYPE_QUESTGIVER,
    GAMEOBJECT_TYPE_RITUAL, GAMEOBJECT_TYPE_SPELL_FOCUS, GAMEOBJECT_TYPE_SPELLCASTER,
    GAMEOBJECT_TYPE_TEXT, GAMEOBJECT_TYPE_TRANSPORT, GAMEOBJECT_TYPE_TRAP, GAMEOBJECT_TYPE_UI_LINK,
    GO_DYNFLAG_LO_ACTIVATE, GO_DYNFLAG_LO_DEPLETED, GO_DYNFLAG_LO_HIGHLIGHT,
    GO_DYNFLAG_LO_INVERTED_MOVEMENT_LIKE_CPP, GO_DYNFLAG_LO_NO_INTERACT, GO_DYNFLAG_LO_SPARKLE,
    GO_FLAG_DAMAGED_LIKE_CPP, GO_FLAG_DESTROYED_LIKE_CPP, GO_FLAG_IN_MULTI_USE, GO_FLAG_IN_USE,
    GO_FLAG_INTERACT_COND, GO_FLAG_NODESPAWN, GO_STATE_TRANSPORT_ACTIVE_RAW_LIKE_CPP,
    GO_STATE_TRANSPORT_STOPPED_RAW_LIKE_CPP, GameObject, GameObjectCreateLifecycleRecord,
    GameObjectDataUpdate, GameObjectDataValues, GameObjectDestructibleBuildingStateLikeCpp,
    GameObjectDestructibleStateLikeCpp, GameObjectExtraLifecycleLikeCpp, GameObjectLifecycleError,
    GameObjectLoadFromDbLifecycleRecord, GameObjectLootSource, GameObjectOwnedLoot,
    GameObjectTemplateData, GameObjectTemplateLifecycleRecord, GameObjectUpdateOutcomeLikeCpp,
    GameObjectUpdateStatusLikeCpp, GameObjectValuesUpdate, GatheringNodeUseSource, GoState,
    GooberUseSource, GuardPostUseSource, INVISIBILITY_TRAP_LIKE_CPP,
    INVISIBILITY_TRAP_VALUE_LIKE_CPP, ItemForgeUseSource, LootState, MAX_GAMEOBJECT_DATA,
    MAX_GO_STATE_TRANSPORT_STOP_FRAMES_LIKE_CPP, MeetingStoneUseSource, NewFlagDropUseSource,
    NewFlagUseSource, QuestgiverUseSource, RitualUseSource,
    STATIC_TRANSPORT_POSITION_UPDATE_INTERVAL_MS_LIKE_CPP, STEALTH_TRAP_LIKE_CPP,
    STEALTH_TRAP_VALUE_LIKE_CPP, SpellFocusUseSource, SpellcasterUseSource,
    StaticTransportAnimSamplerLikeCpp, StaticTransportStateLikeCpp,
    StaticTransportTickOutputLikeCpp, TrapUseSource, UiLinkUseSource,
    rotate_vec3_by_parent_quat_like_cpp, slerp_quat_like_cpp,
    ui_link_player_interaction_type_like_cpp,
};
pub use item::{
    APPEARANCE_MODIFIER_SLOT_BY_SPEC, ArtifactPower, BOP_TRADEABLE_DURATION_SECS,
    EQUIPMENT_SLOT_BACK, EQUIPMENT_SLOT_BODY, EQUIPMENT_SLOT_CHEST, EQUIPMENT_SLOT_END,
    EQUIPMENT_SLOT_FEET, EQUIPMENT_SLOT_FINGER1, EQUIPMENT_SLOT_FINGER2, EQUIPMENT_SLOT_HANDS,
    EQUIPMENT_SLOT_HEAD, EQUIPMENT_SLOT_LEGS, EQUIPMENT_SLOT_MAINHAND, EQUIPMENT_SLOT_NECK,
    EQUIPMENT_SLOT_OFFHAND, EQUIPMENT_SLOT_RANGED, EQUIPMENT_SLOT_SHOULDERS, EQUIPMENT_SLOT_TABARD,
    EQUIPMENT_SLOT_TRINKET1, EQUIPMENT_SLOT_TRINKET2, EQUIPMENT_SLOT_WAIST, EQUIPMENT_SLOT_WRISTS,
    ILLUSION_MODIFIER_SLOT_BY_SPEC, INVENTORY_SLOT_BAG_0, ITEM_DATA_ARTIFACT_POWERS_BIT,
    ITEM_DATA_ARTIFACT_XP_BIT, ITEM_DATA_BASE_ALLOWED_MASK, ITEM_DATA_CONTAINED_IN_BIT,
    ITEM_DATA_CONTEXT_BIT, ITEM_DATA_CREATE_PLAYED_TIME_BIT, ITEM_DATA_CREATE_TIME_BIT,
    ITEM_DATA_CREATOR_BIT, ITEM_DATA_DEBUG_ITEM_LEVEL_BIT, ITEM_DATA_DURABILITY_BIT,
    ITEM_DATA_DYNAMIC_FLAGS_BIT, ITEM_DATA_DYNAMIC_FLAGS2_BIT, ITEM_DATA_ENCHANTMENT_FIRST_BIT,
    ITEM_DATA_ENCHANTMENT_PARENT_BIT, ITEM_DATA_EXPIRATION_BIT, ITEM_DATA_GEMS_BIT,
    ITEM_DATA_GIFT_CREATOR_BIT, ITEM_DATA_ITEM_APPEARANCE_MOD_ID_BIT, ITEM_DATA_ITEM_BONUS_KEY_BIT,
    ITEM_DATA_MAX_DURABILITY_BIT, ITEM_DATA_MODIFIERS_BIT, ITEM_DATA_OWNER_ALLOWED_MASK,
    ITEM_DATA_OWNER_BIT, ITEM_DATA_PARENT_BIT, ITEM_DATA_PROPERTY_SEED_BIT,
    ITEM_DATA_RANDOM_PROPERTIES_ID_BIT, ITEM_DATA_SPELL_CHARGES_FIRST_BIT,
    ITEM_DATA_SPELL_CHARGES_PARENT_BIT, ITEM_DATA_STACK_COUNT_BIT, ITEM_MODIFIER_COUNT, Item,
    ItemBonusKey, ItemCreateInfo, ItemDataUpdate, ItemDataValues, ItemEnchantment,
    ItemStateTransition, ItemStorageTemplate, ItemValuesUpdate, MAX_ENCHANTMENT_SLOT,
    MAX_INSPECTED_ENCHANTMENT_SLOT, MAX_ITEM_SPELLS, MAX_SPECIALIZATIONS,
    PROFESSION_SLOT_COOKING_GEAR1, PROFESSION_SLOT_COOKING_TOOL, PROFESSION_SLOT_END,
    PROFESSION_SLOT_FISHING_GEAR1, PROFESSION_SLOT_FISHING_GEAR2, PROFESSION_SLOT_FISHING_TOOL,
    PROFESSION_SLOT_MAX_COUNT, PROFESSION_SLOT_PROFESSION1_GEAR1,
    PROFESSION_SLOT_PROFESSION1_GEAR2, PROFESSION_SLOT_PROFESSION1_TOOL,
    PROFESSION_SLOT_PROFESSION2_GEAR1, PROFESSION_SLOT_PROFESSION2_GEAR2,
    PROFESSION_SLOT_PROFESSION2_TOOL, PROFESSION_SLOT_START,
    SECONDARY_APPEARANCE_MODIFIER_SLOT_BY_SPEC, SocketedGem, item_can_go_into_bag,
};
pub use object::{
    CreateObjectFlags, EntityObject, EntityObjectState, ObjectChangedFields, ObjectNotifyFlags,
};
pub use object_accessor::{
    AccessorObjectKind, AccessorObjectRef, AccessorPlayer, MapObjectRecord, ObjectAccessor,
    ObjectAccessorError, ObjectAccessorMapSource, PlayerSaveError, PlayerSaveSink,
    normalize_player_name, represented_seer_kinds_like_cpp,
};
pub use pet::{
    ActiveState, GROUP_UPDATE_FLAG_PET_LIKE_CPP, GROUP_UPDATE_FLAG_PET_MODEL_ID_LIKE_CPP,
    GROUP_UPDATE_FLAG_PET_NONE_LIKE_CPP, HAPPINESS_LEVEL_SIZE, MAX_ACTIVE_PETS, MAX_PET_STABLES,
    PET_FOCUS_REGEN_AMOUNT_LIKE_CPP, PET_FOCUS_REGEN_INTERVAL_MS, PET_XP_FACTOR, Pet,
    PetAddToWorldOutcomeLikeCpp, PetAliveOwnerUpdateOutcome, PetAuraLikeCpp,
    PetAuraSaveEffectLikeCpp, PetAuraSaveOperationLikeCpp, PetAuraSaveRefLikeCpp,
    PetCorpseUpdateOutcome, PetDeathStateUpdateOutcome, PetDeclinedNamesLikeCpp,
    PetDeleteFromDbOperationLikeCpp, PetDurationUpdateOutcome, PetGroupUpdateOutcomeLikeCpp,
    PetLevelUpdateOutcome, PetLoadInfoResult, PetLoadSelection, PetRemoveFromWorldOutcomeLikeCpp,
    PetRemovePlanLikeCpp, PetSaveMode, PetSaveToDbOperationLikeCpp, PetSaveToDbPlan,
    PetSaveToDbSkipReason, PetSetDisplayIdOutcomeLikeCpp, PetSpell, PetSpellSaveOperationLikeCpp,
    PetSpellState, PetSpellType, PetStable, PetStableInfo, PetType, PetXpUpdateOutcome,
};
pub use player::{
    ACTIVE_PLAYER_DATA_BUYBACK_PARENT_BIT, ACTIVE_PLAYER_DATA_BUYBACK_PRICE_FIRST_BIT,
    ACTIVE_PLAYER_DATA_BUYBACK_TIMESTAMP_FIRST_BIT, ACTIVE_PLAYER_DATA_CHARACTER_POINTS_BIT,
    ACTIVE_PLAYER_DATA_COINAGE_BIT, ACTIVE_PLAYER_DATA_CONDITIONAL_TRANSMOG_BIT,
    ACTIVE_PLAYER_DATA_EXPLORED_ZONES_FIRST_BIT, ACTIVE_PLAYER_DATA_EXPLORED_ZONES_PARENT_BIT,
    ACTIVE_PLAYER_DATA_HEIRLOOM_FLAGS_BIT, ACTIVE_PLAYER_DATA_HEIRLOOMS_BIT,
    ACTIVE_PLAYER_DATA_HONOR_BIT, ACTIVE_PLAYER_DATA_HONOR_NEXT_LEVEL_BIT,
    ACTIVE_PLAYER_DATA_HONOR_PARENT_BIT, ACTIVE_PLAYER_DATA_INV_SLOTS_FIRST_BIT,
    ACTIVE_PLAYER_DATA_INV_SLOTS_PARENT_BIT, ACTIVE_PLAYER_DATA_NEXT_LEVEL_XP_BIT,
    ACTIVE_PLAYER_DATA_NUM_BACKPACK_SLOTS_BIT, ACTIVE_PLAYER_DATA_PARENT_BIT,
    ACTIVE_PLAYER_DATA_QUEST_COMPLETED_FIRST_BIT, ACTIVE_PLAYER_DATA_QUEST_COMPLETED_PARENT_BIT,
    ACTIVE_PLAYER_DATA_REST_INFO_FIRST_BIT, ACTIVE_PLAYER_DATA_REST_INFO_PARENT_BIT,
    ACTIVE_PLAYER_DATA_SCALING_PLAYER_LEVEL_DELTA_BIT,
    ACTIVE_PLAYER_DATA_SCALING_PLAYER_LEVEL_DELTA_PARENT_BIT,
    ACTIVE_PLAYER_DATA_SELF_RES_SPELLS_BIT, ACTIVE_PLAYER_DATA_SUMMONED_BATTLE_PET_GUID_BIT,
    ACTIVE_PLAYER_DATA_TOYS_BIT, ACTIVE_PLAYER_DATA_TRANSMOG_BIT,
    ACTIVE_PLAYER_DATA_WATCHED_FACTION_INDEX_BIT, ACTIVE_PLAYER_DATA_XP_BIT,
    ActivePlayerDataUpdate, ActivePlayerDataValues, ApplyEnchantmentArgs, ApplyEnchantmentBaseMod,
    ApplyEnchantmentCombatRating, ApplyEnchantmentDurationAction, ApplyEnchantmentEffectAction,
    ApplyEnchantmentEffectKind, ApplyEnchantmentEffectRef, ApplyEnchantmentGemRequirementRef,
    ApplyEnchantmentPlan, ApplyEnchantmentRandomSuffixRef, ApplyEnchantmentResult,
    ApplyEnchantmentSkipReason, ApplyEnchantmentSocketContext, ApplyEnchantmentTemplateRef,
    ApplyEnchantmentUnitMod, ApplyEnchantmentUnitModifier, ArenaEnchantmentItemRef,
    AuraDurationUpdatePolicy, BANK_SLOT_BAG_END, BANK_SLOT_BAG_START, BANK_SLOT_ITEM_END,
    BANK_SLOT_ITEM_START, BUYBACK_SLOT_COUNT, BUYBACK_SLOT_END, BUYBACK_SLOT_START, BagTemplateRef,
    CHILD_EQUIPMENT_SLOT_END, CHILD_EQUIPMENT_SLOT_START, CLASS_HUNTER, CLASS_PALADIN,
    CLASS_SHAMAN, CLASS_WARRIOR, CanBankItemArgs, CanEquipItemArgs, CanEquipItemOutcome,
    CanEquipUniqueItemArgs, CanEquipUniqueItemTemplateArgs, CanStoreItemArgs, CanStoreItemOutcome,
    CanTakeMoreSimilarItemsArgs, CanTakeMoreSimilarItemsOutcome, CanUnequipItemArgs,
    CanUseItemArgs, CanUseItemTemplateArgs, DestroyFilteredItemAction, DestroyFilteredItemRef,
    DestroyItemCountAction, DestroyItemCountItemRef, DestroyItemCountPlan, EquipItemObjectOutcome,
    EquippedGemRef, ExistingStorageStackUpdateLikeCpp, FindEquipSlotArgs,
    ForgottenKnownSpellLikeCpp, INVENTORY_DEFAULT_SIZE, INVENTORY_SLOT_BAG_END,
    INVENTORY_SLOT_BAG_START, INVENTORY_SLOT_ITEM_END, INVENTORY_SLOT_ITEM_START,
    ITEM_LIMIT_CATEGORY_MODE_EQUIP, ITEM_LIMIT_CATEGORY_MODE_HAVE, InventoryStorageMovePlanLikeCpp,
    ItemDurationRef, ItemLimitCategoryTemplate, ItemObjectUpdateLikeCpp, ItemPosCount,
    ItemSearchCallbackResult, ItemSearchLocation, ItemSlotRef, ItemStorageRef, KEYRING_SLOT_END,
    KEYRING_SLOT_START, MAX_MONEY_AMOUNT, NULL_BAG,
    PLAYER_DATA_CURRENT_BATTLE_PET_BREED_QUALITY_BIT, PLAYER_DATA_CURRENT_SPEC_ID_BIT,
    PLAYER_DATA_FLAGS_BIT, PLAYER_DATA_FLAGS_EX_BIT, PLAYER_DATA_HONOR_LEVEL_BIT,
    PLAYER_DATA_INEBRIATION_BIT, PLAYER_DATA_LOOT_TARGET_GUID_BIT, PLAYER_DATA_NATIVE_SEX_BIT,
    PLAYER_DATA_NUM_BANK_SLOTS_BIT, PLAYER_DATA_PARENT_BIT, PLAYER_DATA_PARTY_TYPE_FIRST_BIT,
    PLAYER_DATA_PARTY_TYPE_PARENT_BIT, PLAYER_DATA_PLAYER_TITLE_BIT,
    PLAYER_DATA_VISIBLE_ITEMS_FIRST_BIT, PLAYER_DATA_VISIBLE_ITEMS_PARENT_BIT,
    PLAYER_EQUIPMENT_SET_SLOTS_LIKE_CPP, PLAYER_EXPLORED_ZONES_SIZE_LIKE_CPP,
    PLAYER_HONOR_NEXT_LEVEL_XP_LIKE_CPP, PLAYER_LEVEL_MIN_HONOR_LIKE_CPP,
    PLAYER_MAX_GLYPH_SLOTS_LIKE_CPP, PLAYER_MAX_HONOR_LEVEL_LIKE_CPP,
    PLAYER_MAX_SPECIALIZATIONS_LIKE_CPP, PLAYER_SLOT_END, PLAYER_TRADE_SLOT_COUNT_LIKE_CPP,
    PLAYER_VOID_STORAGE_MAX_SLOTS_LIKE_CPP, Player, PlayerAchievementCriteriaRecord,
    PlayerAchievementRecord, PlayerActionButtonRecord, PlayerBagStorage,
    PlayerBattlegroundQueueRecord, PlayerBattlegroundQueueSlotLikeCpp,
    PlayerBattlegroundQueueTypeIdLikeCpp, PlayerBattlegroundState, PlayerCinematicStateLikeCpp,
    PlayerCreateLifecycleRecord, PlayerCufProfile, PlayerCurrencyRecord, PlayerCustomizationChoice,
    PlayerDataUpdate, PlayerDataValues, PlayerDbLoadLifecycleRecord, PlayerDeathOperationContext,
    PlayerDeathOperationId, PlayerDeathOperationPhase, PlayerDeathOperationSnapshot,
    PlayerDerivedStatValuesUpdate, PlayerEffectiveCombatStatsLikeCpp, PlayerEnchantDuration,
    PlayerEnchantDurationItemRef, PlayerEnchantTimeUpdate, PlayerEquipmentSetLikeCpp,
    PlayerEquipmentSetTypeLikeCpp, PlayerEquipmentSetUpdateStateLikeCpp,
    PlayerEquipmentSetsLikeCpp, PlayerFactionStateLikeCpp, PlayerGameplayLoadPlan,
    PlayerGameplayLoadRecord, PlayerGameplayLoadStep, PlayerGroupState,
    PlayerGroupUpdateSequenceLikeCpp, PlayerGuildState, PlayerInventoryItem,
    PlayerInventoryRuntime, PlayerInventoryStorage, PlayerItemBonusStateLikeCpp,
    PlayerItemLevelCapsLikeCpp, PlayerItemModifierRuntimeStateLikeCpp, PlayerItemSetEffectLikeCpp,
    PlayerItemTimeUpdate, PlayerKnownSpellRecord, PlayerLifecycleMetadata, PlayerLifecyclePower,
    PlayerLoginLifecyclePlan, PlayerLoginLifecycleStep, PlayerMailRecord,
    PlayerPersistentCapabilityStateLikeCpp, PlayerPowerIndexResolver, PlayerQuestGameplayState,
    PlayerQuestNativeSaveProjectionLikeCpp, PlayerQuestObjectiveSaveValueLikeCpp,
    PlayerQuestStatusRecord, PlayerQuestStatusSaveIntentLikeCpp,
    PlayerQuestStatusSaveProjectionLikeCpp, PlayerQuestStatusSaveTypeLikeCpp,
    PlayerRandomBattlegroundState, PlayerReputationStateLikeCpp, PlayerRestState,
    PlayerSaveAcknowledgementLikeCpp, PlayerSavedGroupsLikeCpp, PlayerSkillLoadState,
    PlayerSkillRecord, PlayerSocialState, PlayerSpellAcquisitionSnapshotLikeCpp,
    PlayerSpellCastCurrencyDebitActionLikeCpp, PlayerSpellCastItemDebitActionLikeCpp,
    PlayerSpellCastItemUseOutcomeLikeCpp, PlayerSpellCastItemUsePlanLikeCpp,
    PlayerSpellCastResourceDebitOutcomeLikeCpp, PlayerSpellCastResourceDebitPlanLikeCpp,
    PlayerSpellChargeRecord, PlayerSpellCooldownRecord, PlayerSpellLoadState,
    PlayerSpellRuntimeState, PlayerStorageError, PlayerTalentRuntimeState,
    PlayerTaxiFlightNodeLikeCpp, PlayerTaxiFlightStateLikeCpp, PlayerTaxiState,
    PlayerTradeStateLikeCpp, PlayerTraitConfigDetails, PlayerTraitConfigState, PlayerTraitEntry,
    PlayerTransportState, PlayerValuesUpdate, PlayerVoidStorageItemLikeCpp,
    PlayerWorldInsertionState, PlayerWorldLocalState, PreparedPlayerSpellAcquisitionLikeCpp,
    QUESTS_COMPLETED_BITS_PER_BLOCK, QUESTS_COMPLETED_BITS_SIZE, QuestLogRowUpdateLikeCpp,
    QuestLogValuesLikeCpp, REAGENT_BAG_SLOT_END, REAGENT_BAG_SLOT_START,
    REPUTATION_FLAG_AT_WAR_LIKE_CPP, RemoveArenaEnchantmentAction, ReputationRankCounterLikeCpp,
    ReputationRankCountersLikeCpp, SKILL_ENGINEERING_LIKE_CPP, SKILL_MAIL, SKILL_PLATE_MAIL,
    SendNewItemArgs, SendNewItemDelivery, SendNewItemDisplayText, SendNewItemInstancePlan,
    SendNewItemModifier, SendNewItemPlan, SendNewItemTemplateRef, SkillEnchantmentItemRef,
    SkillEnchantmentTemplateRef, SocketedGemUniqueRef, SoulboundTradeableItemRef, SwapBagItemMove,
    SwapBagItemRef, SwapBagRef, SwapItemBagExchangePlan, SwapItemBagExchangeResult,
    SwapItemEmptyDestinationPlan, SwapItemEmptyDestinationResult, SwapItemErrorItemOrder,
    SwapItemMergeFillPlan, SwapItemMergeFillResult, SwapItemMissingPhase,
    SwapItemOrchestrationPlan, SwapItemOrchestrationResult, SwapItemPreflightItem,
    SwapItemPreflightPlan, SwapItemPreflightResult, SwapItemRealSwapExecutionPlan,
    SwapItemRealSwapTarget, SwapItemRealSwapValidationPlan, SwapItemRealSwapValidationResult,
    SwapItemRealSwapValidationSubject, TEAM_ALLIANCE_ID, TEAM_HORDE_ID, TEAM_OTHER,
    TitanGripPenaltyAction, TradeTakenItemLikeCpp, UpdateEnchantTimeAction,
    UpdateItemDurationAction, UpdateSkillEnchantmentAction, UpdateSkillEnchantmentReason,
    VisibleItemValues, WeaponDamageBoundLikeCpp, explored_zones_db_string_from_blocks_like_cpp,
    is_bag_pos, is_bank_packed_pos, is_bank_pos, is_child_equipment_packed_pos,
    is_child_equipment_pos, is_equipment_packed_pos, is_equipment_pos, is_inventory_packed_pos,
    is_inventory_pos, item_resistance_bonus_actions_like_cpp,
    item_scaling_stat_bonus_actions_like_cpp, item_shield_block_bonus_action_like_cpp,
    item_stat_bonus_actions_like_cpp, item_weapon_damage_actions_like_cpp,
    loaded_enchantment_effect_action_is_unrepresented_like_cpp, make_item_pos,
    parse_explored_zones_db_string_like_cpp, plan_inventory_storage_move_like_cpp,
    represented_avg_total_item_level_maybe_replace_slot_like_cpp,
    represented_item_bonus_action_updates_stats_like_cpp,
    represented_total_avg_equipment_slot_candidates_like_cpp,
};
pub use player_bg_entry_point::{
    DELAYED_BG_GROUP_RESTORE_LIKE_CPP, DELAYED_BG_MOUNT_RESTORE_LIKE_CPP,
    DELAYED_BG_TAXI_RESTORE_LIKE_CPP, PlayerBattlegroundEntryPointLikeCpp,
    capture_battleground_entry_point_like_cpp,
    resolve_battleground_entry_point_for_return_like_cpp,
};
pub use player_cinematic_location::{
    CINEMATIC_END_GRACE_MS_LIKE_CPP, CINEMATIC_LOOKAHEAD_MS_LIKE_CPP,
    CINEMATIC_UPDATE_DIFF_MS_LIKE_CPP, CinematicFlyByFrameLikeCpp,
    CinematicLocationStepOutcomeLikeCpp, PlayerCinematicLocationStateLikeCpp,
};
pub use player_dk_runes::{
    ConvertRuneResultLikeCpp, MAX_RUNES_LIKE_CPP, PlayerDkRuneStateLikeCpp,
    RUNE_ALL_READY_MASK_LIKE_CPP, RUNE_BASE_COOLDOWN_MS_LIKE_CPP, RUNE_BASE_SLOTS_LIKE_CPP,
    RUNE_MISS_COOLDOWN_MS_LIKE_CPP, RuneActivateResultLikeCpp, RuneDataSnapshotLikeCpp,
    RuneSlotStateLikeCpp, RuneSpendResultLikeCpp, RuneTypeLikeCpp,
};
pub use player_duel::{
    PLAYER_DATA_DUEL_ARBITER_BIT, PLAYER_DATA_DUEL_TEAM_BIT, PlayerDuelCompleteTypeLikeCpp,
    PlayerDuelInfoLikeCpp, PlayerDuelRuntimeLikeCpp, PlayerDuelStateLikeCpp,
};
pub use player_gameplay_state::{
    DISABLED_MIRROR_TIMER_LIKE_CPP, LIQUID_HEADER_TYPE_ALL_LIQUIDS_LIKE_CPP,
    LIQUID_HEADER_TYPE_DARK_WATER_LIKE_CPP, LIQUID_HEADER_TYPE_MAGMA_LIKE_CPP,
    LIQUID_HEADER_TYPE_NO_WATER_LIKE_CPP, LIQUID_HEADER_TYPE_OCEAN_LIKE_CPP,
    LIQUID_HEADER_TYPE_SLIME_LIKE_CPP, LIQUID_HEADER_TYPE_WATER_LIKE_CPP, LiquidDataLikeCpp,
    MAX_MIRROR_TIMERS_LIKE_CPP, MIRROR_TIMER_BREATH_LIKE_CPP, MIRROR_TIMER_FATIGUE_LIKE_CPP,
    MIRROR_TIMER_FIRE_LIKE_CPP, PlayerAccountHeirloomDataLikeCpp, PlayerCollectionStateLikeCpp,
    PlayerCurrency, PlayerCurrencyState, PlayerDamageControlStateLikeCpp,
    PlayerFavoriteAppearanceStateLikeCpp, PlayerGameplayState, PlayerGmCheatsLikeCpp,
    PlayerGossipOptionLikeCpp, PlayerHomebindLikeCpp, PlayerInteractionDataLikeCpp,
    PlayerMenuStateLikeCpp, PlayerMirrorTimerStateLikeCpp, PlayerMovementControlStateLikeCpp,
    PlayerPendingSummonLikeCpp, PlayerPetLifecycleStateLikeCpp, PlayerResurrectionContinuation,
    PlayerResurrectionOperation, PlayerResurrectionPhase, PlayerResurrectionRequestLikeCpp,
    PlayerResurrectionStateLikeCpp, PlayerTeleportStateLikeCpp, PlayerTransferRecovery,
    PlayerWorldportPostAddLikeCpp, PlayerWorldportPostAddPhaseLikeCpp,
    UNDERWATER_EXIST_TIMERS_LIKE_CPP, UNDERWATER_INDARKWATER_LIKE_CPP, UNDERWATER_INLAVA_LIKE_CPP,
    UNDERWATER_INSLIME_LIKE_CPP, UNDERWATER_INWATER_LIKE_CPP, UNDERWATER_NONE_LIKE_CPP,
    Z_LIQUID_STATUS_ABOVE_WATER_LIKE_CPP, Z_LIQUID_STATUS_IN_CONTACT_LIKE_CPP,
    Z_LIQUID_STATUS_IN_WATER_LIKE_CPP, Z_LIQUID_STATUS_NO_WATER_LIKE_CPP,
    Z_LIQUID_STATUS_OCEAN_FLOOR_LIKE_CPP, Z_LIQUID_STATUS_UNDER_WATER_LIKE_CPP,
    Z_LIQUID_STATUS_WATER_WALK_LIKE_CPP, plan_remove_currency_like_cpp,
};
pub use player_scene::{
    ActivePlayerSceneLikeCpp, DelayedPlaySceneLikeCpp, PlayerSceneEndOutcomeLikeCpp,
    PlayerSceneStateLikeCpp, SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_CANCEL_LIKE_CPP,
    SCENE_FLAG_FADE_TO_BLACKSCREEN_ON_COMPLETE_LIKE_CPP, SCENE_FLAG_IGNORE_TRANSPORT_LIKE_CPP,
    SCENE_FLAG_NOT_CANCELABLE_LIKE_CPP, SCENE_FLAG_PLAYER_NON_INTERACTABLE_PHASED_LIKE_CPP,
};
pub use scene_object::{
    SCENE_OBJECT_DATA_CREATED_BY_BIT, SCENE_OBJECT_DATA_PARENT_BIT,
    SCENE_OBJECT_DATA_RND_SEED_VAL_BIT, SCENE_OBJECT_DATA_SCENE_TYPE_BIT,
    SCENE_OBJECT_DATA_SCRIPT_PACKAGE_ID_BIT, SceneObject, SceneObjectDataUpdate,
    SceneObjectDataValues, SceneObjectValuesUpdate, SceneType,
};
pub use totem::{
    MAX_TOTEM_SLOT, SUMMON_SLOT_ANY_TOTEM, SUMMON_SLOT_TOTEM, SUMMON_SLOT_TOTEM_2,
    SUMMON_SLOT_TOTEM_3, SUMMON_SLOT_TOTEM_4, SpellAuraKind, SpellEffectKind, Totem,
    TotemCreatedPacket, TotemType, TotemUpdateOutcome, UNIT_MASK_ACCESSORY,
    UNIT_MASK_CONTROLABLE_GUARDIAN, UNIT_MASK_GUARDIAN, UNIT_MASK_HUNTER_PET, UNIT_MASK_MINION,
    UNIT_MASK_PET, UNIT_MASK_PUPPET, UNIT_MASK_SUMMON, UNIT_MASK_TOTEM, UNIT_MASK_VEHICLE,
};
pub use transport::{
    GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT, GO_DYNFLAG_LO_STOPPED, Transport, TransportCreateInfo,
    TransportMovementState, TransportPassengerSet, TransportPathEvent, TransportPathLeg,
    TransportPathSegment, TransportTemplate, TransportUpdateLikeCpp,
};
pub use transport_spline::{
    ComputedTransportPositionLikeCpp, TAXI_PATH_NODE_FLAG_STOP_LIKE_CPP,
    TAXI_PATH_NODE_FLAG_TELEPORT_LIKE_CPP, TRANSPORT_SPLINE_STEPS_PER_SEGMENT_LIKE_CPP,
    TransportCatmullRomSplineLikeCpp, TransportLegTransitionLikeCpp, TransportMetadataLikeCpp,
    TransportPathWaypointLikeCpp,
};
pub use unit::{
    AUTO_SHOT_SPELL_ID, BASE_MAXDAMAGE, BASE_MINDAMAGE, BASE_MOVE_SPEED,
    DEFAULT_PLAYER_DISPLAY_SCALE, HealthStateRevisionAuthorityLikeCpp, MAX_ATTACK, MAX_MOVE_TYPE,
    MAX_POWERS, MAX_POWERS_PER_CLASS, SPELL_AURA_DISABLE_ATTACKING_EXCEPT_ABILITIES_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAG_ATTACKING_LIKE_CPP, SPELL_AURA_INTERRUPT_FLAG_ENTER_WORLD_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAG_STANDING_LIKE_CPP, SPELL_AURA_INTERRUPT_FLAG2_DUEL_END_LIKE_CPP,
    SPELL_AURA_MOD_DETECT_RANGE_LIKE_CPP, SPELL_AURA_MOD_DETECTED_RANGE_LIKE_CPP,
    SPELL_AURA_MOD_STALKED_LIKE_CPP, SPELL_AURA_MOD_UNATTACKABLE_LIKE_CPP, UNIT_DATA_ANIM_TIER_BIT,
    UNIT_DATA_AURA_STATE_BIT, UNIT_DATA_BATTLE_PET_COMPANION_GUID_BIT,
    UNIT_DATA_BATTLE_PET_COMPANION_NAME_TIMESTAMP_BIT, UNIT_DATA_BOUNDING_RADIUS_BIT,
    UNIT_DATA_CLASS_ID_BIT, UNIT_DATA_COMBAT_REACH_BIT, UNIT_DATA_CRITTER_BIT,
    UNIT_DATA_DISPLAY_ID_BIT, UNIT_DATA_DISPLAY_POWER_BIT, UNIT_DATA_DISPLAY_SCALE_BIT,
    UNIT_DATA_EMOTE_STATE_BIT, UNIT_DATA_FACTION_TEMPLATE_BIT, UNIT_DATA_FLAGS_BIT,
    UNIT_DATA_FLAGS2_BIT, UNIT_DATA_FLAGS3_BIT, UNIT_DATA_GUILD_GUID_BIT,
    UNIT_DATA_GUILD_GUID_PARENT_BIT, UNIT_DATA_HEALTH_BIT, UNIT_DATA_HOVER_HEIGHT_BIT,
    UNIT_DATA_LEVEL_BIT, UNIT_DATA_MAX_HEALTH_BIT, UNIT_DATA_MAX_POWER_FIRST_BIT,
    UNIT_DATA_MODS_PARENT_BIT, UNIT_DATA_NATIVE_DISPLAY_ID_BIT, UNIT_DATA_NATIVE_DISPLAY_SCALE_BIT,
    UNIT_DATA_NPC_FLAGS_FIRST_BIT, UNIT_DATA_NPC_FLAGS_PARENT_BIT, UNIT_DATA_PARENT_BIT,
    UNIT_DATA_PET_FLAGS_BIT, UNIT_DATA_PLAYER_CLASS_ID_BIT, UNIT_DATA_POWER_FIRST_BIT,
    UNIT_DATA_POWER_PARENT_BIT, UNIT_DATA_PVP_FLAGS_BIT, UNIT_DATA_RACE_BIT, UNIT_DATA_SEX_BIT,
    UNIT_DATA_SHAPESHIFT_FORM_BIT, UNIT_DATA_SHEATHE_STATE_BIT, UNIT_DATA_STAND_STATE_BIT,
    UNIT_DATA_STAND_STATE_PARENT_BIT, UNIT_DATA_SUMMON_BIT, UNIT_DATA_TARGET_BIT,
    UNIT_DATA_VIRTUAL_ITEMS_FIRST_BIT, UNIT_DATA_VIRTUAL_ITEMS_PARENT_BIT, UNIT_DATA_VIS_FLAGS_BIT,
    UNIT_DATA_WILD_BATTLE_PET_LEVEL_BIT, Unit, UnitAddToWorldOutcomeLikeCpp,
    UnitAttackContextLikeCpp, UnitAttackStartOutcome, UnitAttackStopOutcome, UnitDataUpdate,
    UnitDataValues, UnitHealthRegenInputLikeCpp, UnitPowerRegenInputLikeCpp,
    UnitPowerRegenOutcomeLikeCpp, UnitPowerRegenStateLikeCpp, UnitRemoveFromWorldOutcomeLikeCpp,
    UnitSharedVisionSetWorldObjectRequestLikeCpp, UnitValuesUpdate,
    UnitVisibilityAuraSyncInputLikeCpp, UnitVisibilityContext, UnitVisibilityDetectionStateLikeCpp,
    represented_power_type_from_u8_like_cpp,
};
pub use unit_subsystems::{
    ACT_COMMAND_LIKE_CPP, ACT_DISABLED_LIKE_CPP, ACT_ENABLED_LIKE_CPP, ACT_PASSIVE_LIKE_CPP,
    ACT_REACTION_LIKE_CPP, AURA_REMOVE_BY_INTERRUPT_LIKE_CPP, AURA_STATE_DEFENSIVE,
    AURA_STATE_DEFENSIVE_2, AURA_STATE_ENRAGED, AURA_STATE_FROZEN, AURA_STATE_HEALTHY_75_PERCENT,
    AURA_STATE_NONE, AURA_STATE_RAID_ENCOUNTER_2, AURA_STATE_ROGUE_POISONED,
    AURA_STATE_WOUND_HEALTH_20_80, AURA_STATE_WOUND_HEALTH_35_80, AURA_STATE_WOUNDED_20_PERCENT,
    AURA_STATE_WOUNDED_25_PERCENT, AURA_STATE_WOUNDED_35_PERCENT, AiSubsystem, AppliedAuraRef,
    AssistanceDistractFinalize, AssistanceMovementFinalize, AuraApplicationLikeCpp,
    AuraCastProvenanceLikeCpp, AuraPersistenceMetadata, AuraRef, AuraSubsystem,
    AuraThreatSnapshotLikeCpp, COMMAND_ATTACK_LIKE_CPP, COMMAND_FOLLOW_LIKE_CPP,
    COMMAND_STAY_LIKE_CPP, CREATURE_FAMILY_ASSISTANCE_DELAY_MS_LIKE_CPP,
    CURRENT_FIRST_NON_MELEE_SPELL, CURRENT_MAX_SPELL, CharmInfoState, CharmType,
    CombatBeginContextLikeCpp, CombatReferenceState, CombatSubsystem, ControlSubsystem,
    ControlledOwnerAttackedNotification, CurrentSpellRef, CurrentSpellSlot,
    DIMINISHING_AOE_KNOCKBACK, DIMINISHING_DISORIENT, DIMINISHING_INCAPACITATE,
    DIMINISHING_LIMITONLY, DIMINISHING_MAX, DIMINISHING_NONE, DIMINISHING_RESET_INTERVAL_MS,
    DIMINISHING_ROOT, DIMINISHING_SILENCE, DIMINISHING_STUN, DIMINISHING_TAUNT, DiminishingLevel,
    DiminishingReturnState, DistractMovementAction, DistractMovementFinalize, EVENT_ASSIST_MOVE,
    EVENT_CHARGE, EVENT_CHARGE_PREPATH, EVENT_JUMP, GenericMovementInform,
    HEALTH_THRESHOLD_AURA_STATE_MASK_ALL_LIKE_CPP, INFINITY_COOLDOWN_DELAY_MS, IdleMovementAction,
    LoadedAuraStateLikeCpp, MAX_SPELL_CHARM, MAX_SPELL_SCHOOL, MAX_SUMMON_SLOT,
    MAX_TOTEM_SLOT as MAX_UNIT_TOTEM_SLOT, MAX_UNIT_ACTION_BAR_INDEX, MOTIONMASTER_FLAG_DELAYED,
    MOTIONMASTER_FLAG_INITIALIZATION_PENDING, MOTIONMASTER_FLAG_INITIALIZING,
    MOTIONMASTER_FLAG_NONE, MOTIONMASTER_FLAG_STATIC_INITIALIZATION_PENDING,
    MOTIONMASTER_FLAG_UPDATE, MOVEMENTGENERATOR_FLAG_DEACTIVATED, MOVEMENTGENERATOR_FLAG_FINALIZED,
    MOVEMENTGENERATOR_FLAG_INFORM_ENABLED, MOVEMENTGENERATOR_FLAG_INITIALIZATION_PENDING,
    MOVEMENTGENERATOR_FLAG_INITIALIZED, MOVEMENTGENERATOR_FLAG_INTERRUPTED,
    MOVEMENTGENERATOR_FLAG_NONE, MOVEMENTGENERATOR_FLAG_PAUSED,
    MOVEMENTGENERATOR_FLAG_PERSIST_ON_DEATH, MOVEMENTGENERATOR_FLAG_SPEED_UPDATE_PENDING,
    MOVEMENTGENERATOR_FLAG_TIMED_PAUSED, MOVEMENTGENERATOR_FLAG_TRANSITORY,
    MotionMasterAddToWorldOutcomeLikeCpp, MotionMasterDelayedAction,
    MotionMasterDelayedActionPayload, MotionMasterDelayedActionType,
    MotionMasterResolvedDelayedAction, MotionMasterUpdateContext, MotionMasterUpdateOutcome,
    MotionSubsystem, MoveFallPlan, MoveSplineState, MovementGeneratorKind, MovementGeneratorMode,
    MovementGeneratorPriority, MovementGeneratorRef, MovementSlot, OwnedAuraRef,
    OwnedUnitAreaAuraEffectLikeCpp, OwnedUnitAreaAuraLikeCpp, PER_CASTER_AURA_STATE_MASK,
    PVP_COMBAT_TIMEOUT_MS, PendingAuraTriggerSpellLikeCpp, PendingCombatThreatSyncLikeCpp,
    PointMovementAction, PointMovementFinalize, PointMovementInform,
    REACTIVE_TIMER_START_MS_LIKE_CPP, ReactiveTypeLikeCpp, RepresentedAuraEffectAmountLikeCpp,
    RepresentedAuraEffectLikeCpp, RotateDirection, RotateMovementFinalize, RotateMovementUpdate,
    SUMMON_SLOT_MINIPET, SUMMON_SLOT_PET, SUMMON_SLOT_QUEST,
    SUMMON_SLOT_TOTEM as UNIT_SUMMON_SLOT_TOTEM, SUMMON_SLOT_TOTEM_2 as UNIT_SUMMON_SLOT_TOTEM_2,
    SUMMON_SLOT_TOTEM_3 as UNIT_SUMMON_SLOT_TOTEM_3,
    SUMMON_SLOT_TOTEM_4 as UNIT_SUMMON_SLOT_TOTEM_4, SeekAssistancePlan, SpellChargeState,
    SpellCooldown, SpellHistory, SpellHistoryPetSaveOperationLikeCpp, SpellSubsystem,
    THREAT_UPDATE_INTERVAL_MS, ThreatOnlineState, ThreatReferenceState, ThreatTauntState,
    UPDATE_TARGET_MAP_INTERVAL_MS_LIKE_CPP, UnitSubsystems,
    VehicleKitAddToWorldResetOutcomeLikeCpp, VehicleKitCreateOutcomeLikeCpp,
    VehicleKitInstallOutcomeLikeCpp, VehicleKitRemoveOutcomeLikeCpp, VehicleKitState,
    VehicleSubsystem, VisibleAuraApplicationLikeCpp, VisibleAuraEffectAmountLikeCpp,
    health_threshold_aura_state_mask_like_cpp, legacy_aura_duration_pair,
    make_unit_action_button_like_cpp, unit_action_button_action_like_cpp,
    unit_action_button_type_like_cpp,
};
pub use update_fields::{
    ACTIVE_PLAYER_DATA_BITS, AREA_TRIGGER_DATA_BITS, CONTAINER_DATA_BITS, CONVERSATION_DATA_BITS,
    CORPSE_DATA_BITS, DYNAMIC_OBJECT_DATA_BITS, GAME_OBJECT_DATA_BITS, ITEM_DATA_BITS,
    NUM_CLIENT_OBJECT_TYPES, OBJECT_DATA_BITS, OBJECT_DATA_DYNAMIC_FLAGS_BIT,
    OBJECT_DATA_ENTRY_ID_BIT, OBJECT_DATA_PARENT_BIT, OBJECT_DATA_SCALE_BIT, ObjectDataUpdate,
    ObjectDataValues, PLAYER_DATA_BITS, SCENE_OBJECT_DATA_BITS, SPELL_AURA_EMPATHY_LIKE_CPP,
    TYPEID_ACTIVE_PLAYER, TYPEID_AREA_TRIGGER, TYPEID_CONTAINER, TYPEID_CONVERSATION,
    TYPEID_CORPSE, TYPEID_DYNAMIC_OBJECT, TYPEID_GAME_OBJECT, TYPEID_ITEM, TYPEID_OBJECT,
    TYPEID_PLAYER, TYPEID_SCENE_OBJECT, TYPEID_UNIT, UNIT_DATA_BITS,
    UNIT_DYNFLAG_SPECIALINFO_LIKE_CPP, UpdateFieldDescriptor, UpdateFieldDescriptorKind,
    UpdateFieldSectionKind, UpdateFieldSectionMetadata, UpdateFieldSectionUpdate,
    UpdateFieldVisibilityFlags, UpdateMask, ValuesUpdate, ValuesUpdateSections,
    allowed_mask_for_visibility, base_allowed_mask_for_section, extra_allowed_mask_for_visibility,
    filter_disallowed_fields,
};
pub use vehicle::{
    MAX_VEHICLE_SEATS, PassengerInfo, Vehicle, VehicleAccessory, VehicleAccessoryInstallPlan,
    VehicleAccessorySummonPlan, VehicleExitParameter, VehicleFlag, VehicleImmunityPlan,
    VehicleJoinAbortPlan, VehicleJoinExecutePlan, VehiclePassengerAddPlan,
    VehiclePassengerRelocation, VehiclePassengerRemovePlan, VehiclePassengerTransportReset,
    VehiclePendingEventRemovalPlan, VehiclePendingJoinAbort, VehicleRemoveAllPassengersPlan,
    VehicleResetPlan, VehicleSeat, VehicleSeatAddon, VehicleSeatInfo, VehicleSpellImmunity,
    VehicleSpellImmunityKind, VehicleStatus, VehicleTemplate, calculate_passenger_offset,
    calculate_passenger_position, vehicle_accessory_install_plan_like_cpp,
    vehicle_base_movement_flags_like_cpp, vehicle_immunity_plan_like_cpp,
};
pub use world_object::{
    AllowedPositionZCaps, DEFAULT_HEIGHT_SEARCH, DEFAULT_VISIBILITY_DISTANCE,
    DEFAULT_VISIBILITY_INSTANCE, INVALID_HEIGHT, LineOfSightEndpoint, LineOfSightOptions,
    LineOfSightQuery, MAPID_INVALID, MAX_HEIGHT, MAX_VISIBILITY_DISTANCE, MapBindingError,
    PhaseRef, PhaseShift, SIGHT_RANGE_UNIT, SmoothPhasingInfoLikeCpp, SmoothPhasingLikeCpp,
    VisibilityDistanceTypeLikeCpp, WorldLocation, WorldObject, WorldObjectEnvironment,
    WorldObjectHeightQuery, Z_OFFSET_FIND_HEIGHT, allowed_position_z_from_ground_like_cpp,
};
