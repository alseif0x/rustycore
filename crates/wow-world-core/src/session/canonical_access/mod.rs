mod loot_release;
mod operations;
pub use loot_release::{
    LootReleaseAccessLikeCpp, LootReleaseOwnerAccessLikeCpp, LootReleaseStatsInputsLikeCpp,
    OwnedLootAuthorityLookupOutcomeLikeCpp, looted_corpse_decay_secs_like_cpp,
};
mod aura_removal;
pub use aura_removal::{AuraConditionAccessBuilderLikeCpp, AuraNpcAccessBuilderLikeCpp};
#[cfg(any(test, feature = "test-fixtures"))]
pub use aura_removal::{
    AuraDismountPetFixtureRefsLikeCpp, AuraMountControlFixtureRefsLikeCpp,
    AuraRemovalFixtureRefsLikeCpp,
};
pub use aura_removal::{
    AllocatedSceneDeliveryLikeCpp, AuraMountControlAccessLikeCpp, AuraStatsAccessBuilderLikeCpp,
    PlayerAuraRemovalAccessLikeCpp, SelectedAuraEffectRefresh, SelectedAuraKind,
    SelectedAuraRefresh, selected_aura_refreshes_timers, trigger_delayed_scenes_for_core_like_cpp,
};
mod encounter_end;
pub use encounter_end::{
    EncounterStartPlayerOutcomeLikeCpp, PROC_FLAG_ENCOUNTER_START_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAGS2_START_OF_DUNGEON_ENCOUNTER_LIKE_CPP,
    SPELL_AURA_INTERRUPT_FLAGS2_START_OF_ENCOUNTER_LIKE_CPP,
    apply_at_end_of_encounter_to_player_like_cpp, apply_at_start_of_encounter_to_player_like_cpp,
    apply_battleground_leave_encounter_cleanup_like_cpp,
};
mod equipment_sets;
mod force_deselect;
mod group_difficulty;
mod group_owner;
mod instance_locks;
mod instance_player;
mod inventory_valuation;
mod item_enchantment;
mod item_modifiers;
mod owned_inventory;
pub use item_enchantment::{
    OwnedItemEnchantmentAccessLikeCpp, apply_enchantment_template_from_store_like_cpp,
};
mod acquisition_owner;
mod collections;
mod equipment_set_use;
mod inventory_projection;
mod item_sets;
mod player_condition;
mod player_stats;
mod quest_eligibility;
mod quest_objectives;
mod quest_reward_owner;
mod registry_hydration;
mod spell_acquisition;
mod trade_pair;
mod trainer_interaction;
mod trainer_npc;
mod visibility_refresh;
mod xp_gain;

pub use acquisition_owner::PlayerAcquisitionOwnerAccessLikeCpp;
pub use collections::OwnedCollectionsAccessLikeCpp;
pub use equipment_set_use::EquipmentSetCombatAccessLikeCpp;
pub use equipment_set_use::EquipmentSetUseAccessLikeCpp;
pub use equipment_sets::OwnedEquipmentSetsAccessLikeCpp;
pub use force_deselect::{
    ForceDeselectRuntimeOutcomeLikeCpp, execute_force_deselect_on_canonical_map_like_cpp,
};
pub use group_difficulty::GroupDifficultyAccessLikeCpp;
pub use group_owner::PlayerGroupOwnerAccessLikeCpp;
pub use instance_locks::InstanceLockManagerAccessLikeCpp;
pub use instance_player::InstancePlayerAccessLikeCpp;
pub use inventory_projection::InventoryPlayerProjectionLikeCpp;
pub use inventory_valuation::InventoryValuationAccessLikeCpp;
pub use item_modifiers::OwnedItemModifiersAccessLikeCpp;
pub use item_sets::OwnedItemSetAccessLikeCpp;
pub use owned_inventory::OwnedInventoryAccessLikeCpp;
pub use player_condition::PlayerConditionAccessLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use player_condition::PlayerConditionFixtureRefsLikeCpp;
pub use player_stats::{
    PlayerStatApplicationCause, PlayerStatAuraCatalogs, PlayerStatAuraView, PlayerStatCalculator,
    PlayerStatCatalogs, PlayerStatComputation, PlayerStatComputationRequest, PlayerStatFacts,
    PlayerStatWeaponFacts, PlayerStatsAccessLikeCpp, apply_player_stat_computation,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use player_stats::{StatsAuraFixtureRefs, StatsCombatFixtureRefs, StatsFixtureRefs};
pub use quest_eligibility::QuestEligibilityAccessLikeCpp;
pub use quest_objectives::QuestObjectiveAccessLikeCpp;
pub use quest_reward_owner::{OwnedPlayerCurrencyAccessLikeCpp, QuestRewardPlayerAccessLikeCpp};
pub use registry_hydration::PlayerRegistryHydrationAccessLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use registry_hydration::{
    KnownSpellsFixtureSourceLikeCpp, PlayerQuestGameplayFixtureSourceLikeCpp,
};
pub use spell_acquisition::OwnedSpellAcquisitionAccessLikeCpp;
pub use trade_pair::{TradeCommitTargetLikeCpp, TradePairAccessLikeCpp, TradeSideLikeCpp};
pub use trainer_interaction::TrainerInteractionRoleAccessLikeCpp;
pub use trainer_npc::NpcInteractionAccessLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use trainer_npc::NpcInteractionFixtureRefsLikeCpp;
pub use visibility_refresh::VisibilityRefreshAccessLikeCpp;
pub use xp_gain::CoreXPGainAccessLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use xp_gain::CoreXPGainFixtureRefsLikeCpp;
