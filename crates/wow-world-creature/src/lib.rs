// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Creature and player runtime phases, separated from the Session root.
//!
//! Separated from the Session root under #619. Each submodule owns one
//! complete phase responsibility; since #1263 F6-8E the admitted canonical
//! executor (`admitted_creature_execution`) is their only runner. The module
//! keeps its historical name until the follow-up rename.
//!
//! #1363 slice 3: moved out of `wow-world` (`session/creature_runtime`) into this
//! crate. The bodies are unchanged; `wow-world` re-exports the entries its
//! Session code and `world-server` call.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use wow_ai::{
    CreatureAiCanAttackInputLikeCpp, CreatureAiKindLikeCpp, CreatureAiSelectionInputLikeCpp,
    CreatureAttackDistanceInputLikeCpp, creature_ai_can_attack_like_cpp,
    creature_ai_uses_base_move_in_line_of_sight_like_cpp, creature_attack_distance_like_cpp,
    max_level_for_expansion_like_cpp, select_creature_ai_like_cpp,
};
use wow_constants::UnitState;
use wow_constants::creature::{CreatureFlagsExtra, CreatureType};
use wow_constants::movement::MovementFlag;
use wow_constants::unit::{NPCFlags1, UnitFlags, UnitFlags2, WeaponAttackType};
use wow_core::{ObjectGuid, Position, guid::HighGuid};
use wow_data::CreatureSpellDisableDecisionLikeCpp;
use wow_entities::Unit;
use wow_map::coords::SIZE_OF_GRID_CELL;
use wow_world_core::entity_update_bridge::unit_values_update_to_update_object;
use wow_world_core::runtime_plan::{RecipientRule, RuntimeEvent, RuntimePlan};
use wow_world_core::session::connection_identity::unix_now;
use wow_world_core::session::{
    LIQUID_MAP_IN_WATER_LIKE_CPP, LIQUID_MAP_UNDER_WATER_LIKE_CPP, MMapRuntimeConfigLikeCpp,
    SharedCanonicalMapManager,
};
use wow_world_entities::creature_aggro_contracts::{
    CreatureAggroCandidateLikeCpp, CreatureAggroConfigLikeCpp, CreatureAggroOwnerSnapshotLikeCpp,
    CreatureAggroTickOutcomeLikeCpp, CreatureAggroVisibilityDecisionLikeCpp,
    CreatureAiCanAttackDecisionLikeCpp, CreatureAiSelectionDecisionLikeCpp,
    CreatureCanAttackLeashDecisionLikeCpp, CreatureLifecycleTickOutcomeLikeCpp,
    CreatureMeleeTickOutcomeLikeCpp, CreatureMovementTickOutcomeLikeCpp,
    CreatureSpellTargetHitResultLikeCpp, CreatureSpellTickOutcomeLikeCpp,
    CreatureThreatUpdateLikeCpp, check_no_gray_aggro_config_like_cpp,
    creature_ai_spell_disable_decision_like_cpp,
};
use wow_world_entities::creature_movement_adapter::{
    creature_path_request_like_cpp, resolve_creature_detour_path_like_cpp,
    trace_monster_move_packet_like_cpp,
};
use wow_world_entities::creature_spell_admission::{
    CreatureSpellCastValidationResultLikeCpp, TurretRejectedCastAttemptLikeCpp,
    creature_ai_effective_spell_range_like_cpp,
    creature_spell_target_is_valid_attack_target_like_cpp,
};
use wow_world_entities::creature_spell_metadata::{
    CreatureAiSpellConditionLikeCpp, creature_ai_effective_spell_info_like_cpp,
    creature_ai_has_temporally_unrepresented_noninstant_spell_like_cpp,
    creature_ai_spell_condition_like_cpp, creature_ai_spell_cooldown_profile_like_cpp,
    creature_ai_spell_has_represented_cooldown_semantics_like_cpp,
    creature_ai_spell_has_unrepresented_target_restrictions_for_live_eval_like_cpp,
    creature_ai_spell_initial_cooldown_like_cpp, creature_ai_spell_is_combat_forbidden_like_cpp,
    creature_ai_spell_repeat_cooldown_like_cpp, creature_ai_spell_target_like_cpp,
    creature_ai_spells_difficulty_metadata_unrepresented_like_cpp,
};
use wow_world_entities::creature_spell_planning::{
    CreatureAiSpellRepresentationRejectionLikeCpp, CreatureSpellCastPlanLikeCpp,
    creature_ai_spell_plan_like_cpp, creature_ai_spell_requires_projectile_payload_like_cpp,
    creature_ai_spell_single_unit_topology_like_cpp,
    creature_ai_successful_untriggered_spell_resets_combat_timers_like_cpp,
    creature_ai_zero_power_rows_have_unrepresented_implicit_cost_like_cpp,
    creature_calc_spell_power_costs_like_cpp, creature_spell_check_power_like_cpp,
    creature_spell_take_power_like_cpp,
};
use wow_world_entities::creature_spell_publication::{
    CreatureSpellHitInputLikeCpp, CreatureSpellHitProfileLikeCpp,
    append_committed_creature_spell_packets_like_cpp, append_creature_spell_go_packet_like_cpp,
    append_creature_spell_interrupted_packets_like_cpp, append_creature_spell_start_packet_like_cpp,
    creature_spell_cast_log_data_with_costs_like_cpp, evaluate_creature_spell_hit_profile_like_cpp,
    resolve_creature_spell_hit_profile_like_cpp,
};
use wow_world_spell::spell_cast_adapter::represented_spell_cast_guid_for_map_like_cpp;

const ATTACK_DISPLAY_DELAY_LIKE_CPP_MS: u32 = 200;
const MIN_MELEE_REACH_LIKE_CPP: f32 = 2.0;
const NOMINAL_MELEE_RANGE_LIKE_CPP: f32 = 5.0;

mod player_melee_application;
use player_melee_application::PLAYER_MELEE_COMBAT_REF_REVALIDATE_INTERVAL_MS;
use player_melee_application::PendingPlayerSwingLikeCpp;
pub use player_melee_application::PlayerMeleeAttackerSnapshotLikeCpp;
use player_melee_application::PlayerMeleeCreatureHitLikeCpp;
pub use player_melee_application::PlayerMeleePhaseStateLikeCpp;
pub use player_melee_application::PlayerMeleeTickOutcomeLikeCpp;
pub use player_melee_application::is_unit_facing_target_for_melee_like_cpp;
use player_melee_application::is_within_melee_range_like_cpp;
use player_melee_application::is_within_target_boundary_radius_like_cpp;
pub use player_melee_application::take_canonical_player_attack_swings_like_cpp;
pub use player_melee_application::{
    RepresentedArmorMitigationLikeCpp, RepresentedMeleeDamageBonusLikeCpp,
    RepresentedMeleeSwingLikeCpp, legacy_attack_power_multiplier_like_cpp,
};
mod admitted_creature_execution;
pub mod area_trigger_world_tick;
pub mod combat_reactives_and_range;
mod creature_aggro_tick;
mod creature_area_aura_tick;
mod creature_cc_movement;
mod creature_combat_commit;
pub mod creature_flee_and_evade;
mod creature_formation_tick;
mod creature_lifecycle_tick;
mod creature_melee_share;
mod creature_melee_split;
mod creature_melee_threat;
mod creature_melee_tick;
mod creature_movement_tick;
mod creature_periodic_aura_tick;
mod creature_phase_store;
mod creature_spell_actions;
mod creature_spell_area_targets;
mod creature_spell_dispel;
mod creature_spell_effects;
mod creature_spell_mitigation;
mod creature_spell_noninstant;
mod creature_spell_tick;
mod creature_spell_validation;
mod creature_text_catalogs;
mod creature_text_lifecycle;
mod creature_text_runtime;
mod creature_threat;
mod creature_threat_sync;
mod creature_tick;
pub mod dynamic_go_collision_sync;
pub mod escort_follower_tick;
mod guardian_ai_tick;
pub mod melee_damage_shield;
pub mod melee_parry_haste;
mod native_player_death;
mod pet_ai_tick;
mod pet_ai_world_tick;
mod pet_progression_tick;
mod player_melee_victims;
mod player_tick;
mod smart_script_actions;
mod smart_script_cast_dispatch;
mod smart_script_combat;
mod smart_script_conversations_and_clones;
mod smart_script_follow_and_scenes;
mod smart_script_game_event;
mod smart_script_go_and_world_actions;
mod smart_script_interactive;
mod smart_script_pending_casts;
mod smart_script_polling;
mod smart_script_quest;
mod smart_script_runtime;
mod smart_script_spellclick;
mod smart_script_summon;
mod smart_script_triggers;
mod smart_script_waypoints_and_gossip;
mod smart_script_world_actions;
mod smart_script_world_effects;
mod fishing_bobber_world_tick;
mod gameobject_world_tick;
mod static_transport_tick;
mod totem_ai_tick;
mod trap_spell_effects;
mod trap_world_tick;
mod vehicle_condition_tick;
pub mod transport_runtime;
pub mod weather_broadcast;
pub mod world_scripts;
pub use fishing_bobber_world_tick::{
    FISHING_BOBBER_READY_TIME_SECS_LIKE_CPP, tick_live_fishing_bobbers_on_maps_at_unix_like_cpp,
    tick_live_fishing_bobbers_on_maps_like_cpp,
};
pub use gameobject_world_tick::{
    tick_live_gameobjects_on_maps_at_clock_like_cpp, tick_live_gameobjects_on_maps_like_cpp,
};
pub use static_transport_tick::tick_static_transports_on_maps_like_cpp;
pub use creature_spell_effects::execute_creature_spell_effects_on_map_like_cpp;
pub use melee_damage_shield::{
    DamageShieldOutcomeLikeCpp, RedirectTargetOutcomeLikeCpp, SPELL_ATTR1_NO_REDIRECTION_LIKE_CPP,
    apply_damage_shield_for_melee_hit_on_map_like_cpp, redirect_spell_target_like_cpp,
    resolve_magic_hit_redirect_on_map_like_cpp, resolve_melee_hit_redirect_on_map_like_cpp,
};
pub use creature_area_aura_tick::{
    tick_creature_owned_unit_area_auras_on_maps_like_cpp,
    tick_creature_owned_unit_area_auras_with_factions_like_cpp,
};
pub use creature_formation_tick::tick_creature_formations_on_maps_like_cpp;
pub use creature_periodic_aura_tick::tick_creature_periodic_auras_on_maps_like_cpp;
pub use creature_threat_sync::tick_creature_threat_network_sync_on_maps_like_cpp;
pub use transport_runtime::tick_live_transports_on_maps_like_cpp;
pub use weather_broadcast::drain_and_broadcast_zone_weather_updates_like_cpp;
pub use escort_follower_tick::{
    EscortFollowerRegistryLikeCpp, notify_escort_or_follower_just_died_like_cpp,
    notify_follower_owner_attacked_by_like_cpp, register_escort_ai_like_cpp,
    register_follower_ai_like_cpp, set_escort_paused_like_cpp, set_follower_paused_like_cpp,
    tick_escort_and_follower_creatures_on_map_like_cpp,
    tick_escort_and_follower_creatures_on_maps_like_cpp, unregister_escort_or_follower_like_cpp,
};
pub use guardian_ai_tick::{
    tick_live_guardians_on_maps_like_cpp, tick_live_guardians_on_maps_with_stores_like_cpp,
};
pub use totem_ai_tick::{
    tick_live_totems_on_maps_like_cpp, tick_live_totems_on_maps_with_stores_like_cpp,
};
pub use trap_world_tick::{
    tick_live_traps_on_maps_like_cpp, tick_live_traps_on_maps_with_stores_like_cpp,
};
pub use vehicle_condition_tick::{
    VEHICLE_CONDITION_CHECK_TIME_MS_LIKE_CPP, VEHICLE_DISMISS_TIME_MS_LIKE_CPP,
    VehicleIdleDismissStateLikeCpp, reset_vehicle_condition_timers_for_tests_like_cpp,
    tick_vehicle_template_conditions_on_maps_like_cpp,
};
pub use creature_text_catalogs::{
    CompatGameObjectPoolUpdateHookLikeCpp, CreatureSummonTemplateCatalogsLikeCpp,
    CreatureTextCatalogsLikeCpp, EventTriggerScriptHookLikeCpp, PostLifecycleTalksHookLikeCpp,
    SmartGameEventControlHookLikeCpp, SmartSpawnGroupHookLikeCpp,
};
pub use smart_script_game_event::{
    GameEventSmartAiDispatchSummaryLikeCpp, dispatch_game_event_smart_ai_scripts_like_cpp,
    live_creature_text_catalogs_like_cpp, register_live_creature_text_catalogs_like_cpp,
};
pub use smart_script_combat::{
    CombatSmartAiDispatchSummaryLikeCpp, dispatch_combat_smart_ai_like_cpp,
    executed_smart_cast_combat_events_like_cpp,
};
pub use smart_script_triggers::{
    dispatch_smart_area_trigger_like_cpp, dispatch_smart_game_event_trigger_and_go_inform_like_cpp,
};
pub use smart_script_interactive::{
    InteractiveSmartAiDispatchSummaryLikeCpp, dispatch_gossip_hello_smart_ai_like_cpp,
    dispatch_gossip_select_smart_ai_like_cpp, dispatch_receive_emote_smart_ai_like_cpp,
};
pub use smart_script_quest::{
    QuestSmartAiDispatchSummaryLikeCpp, dispatch_quest_smart_ai_from_session_core_like_cpp,
    dispatch_quest_smart_ai_like_cpp,
};
pub use smart_script_spellclick::{
    SpellClickSmartAiDispatchSummaryLikeCpp,
    dispatch_creature_spell_click_smart_ai_from_session_core_like_cpp,
    dispatch_creature_spell_click_smart_ai_like_cpp,
};
pub use creature_text_lifecycle::{
    CreatureLifecycleTalkEventLikeCpp, deliver_admitted_creature_lifecycle_talks_like_cpp,
    deliver_creature_text_packets_like_cpp, dispatch_canonical_creature_lifecycle_talks_like_cpp,
    trigger_creature_smart_talk_like_cpp,
};
pub use creature_text_runtime::{
    CreatureTextDeliveryLikeCpp, CreatureTextSendOptionsLikeCpp, CreatureTextSendOutcomeLikeCpp,
    CreatureTextSpeakerLikeCpp, creature_ai_talk_like_cpp, send_creature_chat_like_cpp,
};
pub use dynamic_go_collision_sync::{
    DynamicTreeSyncSummaryLikeCpp, gameobject_collision_enabled_like_cpp,
    snapshot_gameobject_for_dynamic_tree_like_cpp,
    sync_canonical_gameobjects_to_dynamic_tree_like_cpp,
};
pub use smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptPendingCastLikeCpp,
    SmartScriptSpawnGroupActionLikeCpp, SmartScriptTickSummaryLikeCpp,
    SmartScriptTriggeredGameEventLikeCpp, run_admitted_creature_smart_scripts_like_cpp,
};
pub use smart_script_go_and_world_actions::{
    SmartScriptInstanceDataEventLikeCpp, SmartScriptPendingPlayerActionLikeCpp,
    SmartScriptPendingTeleportLikeCpp,
};
pub use smart_script_world_effects::load_creature_waypoint_path_like_cpp;
pub use smart_script_pending_casts::{
    SmartScriptAppliedAuraLikeCpp, SmartScriptExecutedCastLikeCpp,
    append_executed_smart_cast_deliveries_like_cpp, execute_smart_pending_casts_at_ms_like_cpp,
    execute_smart_pending_casts_like_cpp, execute_smart_pending_casts_with_targeting_like_cpp,
};
pub use smart_script_summon::{
    summon_temporary_creature_like_cpp, summon_temporary_creature_with_type_like_cpp,
    tick_temporary_summons_on_maps_like_cpp,
};
pub use smart_script_waypoints_and_gossip::{
    SMART_WAYPOINT_FLAG_FOLLOW_BACKWARDS_LIKE_CPP, SmartGossipDispatchOutcomeLikeCpp,
    SmartWaypointNodeLikeCpp, SmartWaypointPathCatalogLikeCpp, SmartWaypointPathLoadReportLikeCpp,
    SmartWaypointPathMetaLikeCpp, SmartWaypointRunnerLikeCpp, SmartWaypointTickOutcomeLikeCpp,
    dispatch_smart_gossip_hello_like_cpp, dispatch_smart_gossip_select_like_cpp,
    load_smart_waypoint_catalog_from_port_like_cpp,
};
pub use wow_ai::{SmartScriptHolder, SmartScriptStore};
pub use native_player_death::{
    CommittedMapCreatureMelee, MapPlayerCombatCall, MapPlayerCombatCallback,
    NativePlayerDeathFailure, PendingMapPlayerDeath,
};
pub use pet_ai_tick::{
    PET_AUTOCAST_SLOT_END_LIKE_CPP, PET_AUTOCAST_SLOT_START_LIKE_CPP,
    PET_DEFAULT_RUN_SPEED_LIKE_CPP, PET_DEFAULT_SWING_MS_LIKE_CPP, PET_FOLLOW_ANGLE_LIKE_CPP,
    PET_FOLLOW_DIST_LIKE_CPP, PET_FOLLOW_HYSTERESIS_DIST_LIKE_CPP,
    PET_MAX_FOLLOW_TELEPORT_DIST_LIKE_CPP, PET_MELEE_REACH_LIKE_CPP, PetAiTickActionLikeCpp,
    PetAutoCastOutcomeLikeCpp, compute_pet_follow_position_like_cpp,
    select_pet_autocast_spell_like_cpp, step_pet_ai_tick_like_cpp, step_position_toward_like_cpp,
    try_pet_autocast_spell_like_cpp,
};
pub use pet_ai_world_tick::{
    tick_live_pets_on_maps_at_ms_like_cpp, tick_live_pets_on_maps_like_cpp,
};

// #1263 F6-8D2: the admitted creature execution seam. #1263 F6-8D3b-1: the
// world-server canonical map loop calls its locked-manager entries. The other
// re-exports look unused inside this module: they are consumed through the
// Session root glob, so removing them breaks the callers.
pub use admitted_creature_execution::{
    AdmittedCreatureCombatPhaseInputsLikeCpp, AdmittedCreatureCombatPhasesOutcomeLikeCpp,
    AdmittedCreatureExecutionLikeCpp, AdmittedCreatureExecutionMapLikeCpp,
    AdmittedCreatureExecutionObjectLikeCpp, CreatureExecutionAdmissionLikeCpp,
    CreatureExecutionLeaseLikeCpp, CreatureExecutionOwnerLikeCpp,
    CreatureExecutionTransitionLikeCpp, IsolatedCreatureExecutionOutcomeLikeCpp,
    SharedCreatureExecutionLeaseLikeCpp, capture_admitted_creature_execution_like_cpp,
    capture_admitted_creature_execution_on_manager_like_cpp,
    run_admitted_creature_combat_phases_isolated_like_cpp,
    run_admitted_creature_combat_phases_on_locked_manager_like_cpp,
    run_admitted_creature_combat_phases_with_native_death,
    run_admitted_creature_execution_isolated_like_cpp,
};
// The single-phase entries the executor composes; the unit tests drive one
// phase at a time through them.
#[allow(unused_imports)]
pub(crate) use admitted_creature_execution::run_creature_aggro_phase_on_manager_like_cpp;
#[allow(unused_imports)]
pub(crate) use creature_aggro_tick::*;
pub use area_trigger_world_tick::{
    AREATRIGGER_ACTION_ADDAURA_LIKE_CPP, AREATRIGGER_ACTION_CAST_LIKE_CPP,
    AREATRIGGER_ACTION_REMOVEAURA_LIKE_CPP, AreaTriggerActionSpecLikeCpp,
    AreaTriggerRuntimeMetadataLikeCpp, AreaTriggerTickSummaryLikeCpp,
    CONDITION_SOURCE_TYPE_AREATRIGGER_LIKE_CPP, register_area_trigger_runtime_metadata_like_cpp,
    reset_area_trigger_runtime_for_tests_like_cpp, spawn_area_trigger_on_map_like_cpp,
    tick_area_triggers_on_maps_like_cpp,
};
pub use combat_reactives_and_range::{
    CLASS_ROGUE_LIKE_CPP, DEFAULT_OPEN_WORLD_COMBAT_DROP_RANGE_LIKE_CPP,
    HOSTILE_REFERENCE_CHECK_INTERVAL_MS_LIKE_CPP, PlayerReactivesAndCombatRangeTickSummaryLikeCpp,
    record_victim_melee_reactive_like_cpp,
    tick_player_reactives_health_states_and_combat_range_from_core_like_cpp,
};
pub use creature_flee_and_evade::{
    CREATURE_NOPATH_EVADE_TIME_MS_LIKE_CPP, CreatureFleeAndEvadeTickSummaryLikeCpp,
    CreatureFleeAssistOutcomeLikeCpp, CreatureFleeModeLikeCpp,
    DEFAULT_CREATURE_FLEE_ASSISTANCE_RADIUS_LIKE_CPP, DEFAULT_CREATURE_FLEE_DELAY_MS_LIKE_CPP,
    DEFAULT_OPEN_WORLD_LEASH_DISTANCE_LIKE_CPP, execute_do_flee_to_get_assistance_on_map_like_cpp,
    request_creature_flee_for_assist_like_cpp, reset_flee_assist_runtime_for_tests_like_cpp,
    tick_creature_flee_and_evade_on_maps_like_cpp,
};
pub use creature_combat_commit::*;
#[allow(unused_imports)]
pub(crate) use creature_lifecycle_tick::*;
#[allow(unused_imports)]
pub(crate) use creature_melee_tick::*;
#[allow(unused_imports)]
pub(crate) use creature_movement_tick::*;
#[allow(unused_imports)]
pub(crate) use creature_phase_store::*;
use creature_spell_actions::*;
#[allow(unused_imports)]
pub(crate) use creature_spell_tick::*;
#[allow(unused_imports)]
pub(crate) use creature_spell_validation::*;
#[allow(unused_imports)]
pub(crate) use creature_threat::*;
#[allow(unused_imports)]
pub(crate) use creature_tick::*;
#[allow(unused_imports)]
pub(crate) use player_melee_victims::*;
#[allow(unused_imports)]
pub(crate) use player_tick::*;
// #1363 slice 3: entries only the `wow-world` scenario tests drive directly.
#[cfg(any(test, feature = "test-fixtures"))]
pub use admitted_creature_execution::{
    run_creature_lifecycle_phase_on_manager_like_cpp, run_creature_melee_phase_on_manager_like_cpp,
    run_creature_movement_phase_on_manager_like_cpp, run_creature_spell_phase_on_manager_like_cpp,
    run_player_melee_phase_on_manager_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use creature_aggro_tick::run_creature_aggro_phase_on_store_like_cpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use creature_movement_tick::{
    creature_melee_spell_miss_threshold_3_3_5_like_cpp, is_creature_melee_los_clear_like_cpp,
    step_creature_movement_on_view_like_cpp,
};
#[cfg(any(test, feature = "test-fixtures"))]
pub use creature_phase_store::AdmittedCanonicalCreatureStoreLikeCpp;
#[cfg(any(test, feature = "test-fixtures"))]
pub use creature_tick::creature_ai_can_attack_decision_like_cpp;
// #1363 slice 3b: the `wow-world-core` modules the moved drivers and scenarios
// name at the crate root, as they did in `wow-world`.
#[cfg(any(test, feature = "test-fixtures"))]
use wow_world_core::{creature_movement, pathfinder, terrain};
#[cfg(test)]
use wow_world_core::{creature_projection, creature_respawn};
// #1363 slice 3b: the canonical single-phase drivers that the runtime's own
// scenario tests and the `wow-world` session tests share.
#[cfg(any(test, feature = "test-fixtures"))]
#[path = "../unit_tests/canonical_creatures.rs"]
pub mod canonical_creatures;
#[cfg(test)]
#[path = "../unit_tests/creature_lifecycle_and_relocation_tests.rs"]
mod creature_lifecycle_and_relocation_tests;
#[cfg(test)]
#[path = "../unit_tests/creature_spell_rules_tests.rs"]
mod creature_spell_rules_tests;
#[cfg(test)]
#[path = "../unit_tests/scenarios.rs"]
mod scenarios;
