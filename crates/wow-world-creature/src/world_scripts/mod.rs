// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Track B2/B3 World Script Foundation (`P2.251`) covering all 7 non-spell C++
//! script categories (`CreatureScript`, `GameObjectScript`, `AreaTriggerScript`,
//! `ConditionScript`, `ConversationScript`, `AchievementCriteriaScript`, and
//! `PlayerScript`) plus all 8 `TrinityCore` 3.4.3 `Spells/*.cpp`
//! `RegisterAreaTriggerAI` ports.
//!
//! All lookup, dispatch, and tick entry points short-circuit in O(1) when a
//! `script_name` is empty or unregistered, and NEVER hold `MapManager` across
//! state-table or delayed-event locks.

pub mod actions;
pub mod bridge;
pub(crate) mod events;
pub mod executor;
pub mod helpers;
pub mod registry;
pub mod snapshot;
pub mod spell_areatriggers;
pub mod tick;
pub mod types;
pub(crate) mod zones;

pub use actions::WorldScriptActionLikeCpp;
pub use executor::{
    WorldScriptActionFlushSummaryLikeCpp, apply_post_map_world_script_actions_like_cpp,
    flush_world_script_actions_on_manager_like_cpp, flush_world_script_actions_on_map_like_cpp,
};
pub use helpers::{
    WorldScriptEntityStateLikeCpp, WorldScriptStateTableLikeCpp,
    cleanup_world_script_state_like_cpp, distance_2d_like_cpp, distance_3d_like_cpp,
    get_world_script_state_like_cpp, global_world_script_state_table_like_cpp,
    seed_world_script_rng_like_cpp, splitmix64_mix_like_cpp, with_world_script_state_mut_like_cpp,
    world_script_rng_range_like_cpp, world_script_rng_u32_like_cpp,
    world_script_roll_chance_like_cpp,
};
pub use registry::{
    WorldScriptRegistryCountsLikeCpp, WorldScriptRegistryLikeCpp,
    dispatch_world_script_event_with_registry_like_cpp, global_world_script_registry_like_cpp,
    install_world_script_dispatch_hook_like_cpp, register_all_builtin_world_scripts_like_cpp,
};
pub use spell_areatriggers::earthquake_add_stunned_target_like_cpp;
pub use tick::{
    WorldScriptTickSummaryLikeCpp, tick_world_scripts_on_maps_like_cpp,
    tick_world_scripts_on_maps_with_registry_like_cpp,
};
pub use types::{
    AchievementCriteriaCtxLikeCpp, AchievementCriteriaDispatchFnLikeCpp,
    AchievementCriteriaHandlerLikeCpp, AreaTriggerHookKindLikeCpp, AreaTriggerScriptCtxLikeCpp,
    AreaTriggerScriptDispatchFnLikeCpp, AreaTriggerScriptHandlerLikeCpp,
    AreaTriggerSplineRequestLikeCpp, ConditionScriptCtxLikeCpp, ConditionScriptDispatchFnLikeCpp,
    ConditionScriptHandlerLikeCpp, ConversationWorldScriptCtxLikeCpp,
    ConversationWorldScriptDispatchFnLikeCpp, ConversationWorldScriptHandlerLikeCpp,
    CreatureHookKindLikeCpp, CreatureScriptCtxLikeCpp, CreatureScriptDispatchFnLikeCpp,
    CreatureScriptHandlerLikeCpp, GameObjectHookKindLikeCpp, GameObjectScriptCtxLikeCpp,
    GameObjectScriptDispatchFnLikeCpp, GameObjectScriptHandlerLikeCpp, PlayerHookKindLikeCpp,
    PlayerScriptCtxLikeCpp, PlayerScriptDispatchFnLikeCpp, PlayerScriptHandlerLikeCpp,
    WorldScriptArgsLikeCpp, WorldScriptUnitSnapLikeCpp,
};

#[cfg(test)]
#[path = "../../unit_tests/world_scripts_engine_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../unit_tests/l20_world_coverage_tests.rs"]
mod l20_world_coverage_tests;
