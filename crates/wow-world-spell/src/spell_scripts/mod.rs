// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unified C++ 3.4.3 `SpellScript` + `AuraScript` 38-hook runtime engine
//! (Track B1 Wave 0B, `P2.245`).
//!
//! All pipeline hook entry points short-circuit in O(1) when
//! `SpellScriptNamesStoreLikeCpp` is absent or carries no registered handler for
//! `spell_id`, guaranteeing zero overhead and zero regressions for unscripted
//! spells.

pub(crate) mod classes;
pub mod context;
pub mod delayed_events;
pub mod dispatch;
pub(crate) mod events;
pub mod executor;
mod executor_map;
mod executor_sync;
mod executor_sync_auras;
pub(crate) mod generic;
pub mod hooks;
pub(crate) mod item;
pub(crate) mod pet;
pub(crate) mod quest;
pub mod registry;
pub(crate) mod zones;

use wow_data::SpellScriptNamesStoreLikeCpp;

pub use context::{
    AuraScriptCtxLikeCpp, AuraScriptRuntimeStateLikeCpp, AuraScriptStateTableLikeCpp,
    AuraStateKeyLikeCpp, SpellCastScriptStateLikeCpp, SpellScriptCtxLikeCpp,
    UnitScriptSnapshotLikeCpp, cleanup_all_aura_states_for_unit_like_cpp,
    cleanup_aura_state_like_cpp, get_aura_script_state_like_cpp,
    global_aura_script_state_table_like_cpp, is_horde_race_like_cpp,
    with_aura_script_state_mut_like_cpp,
};
pub use delayed_events::{
    DelayedScriptEventLikeCpp, DelayedScriptEventQueueLikeCpp, ScheduledScriptEventLikeCpp,
    clear_delayed_script_events_for_owner_like_cpp, drain_due_delayed_script_events_like_cpp,
    global_delayed_script_event_queue_like_cpp, queue_deferred_script_actions_like_cpp,
    schedule_delayed_script_event_like_cpp,
};
pub use dispatch::{
    AuraAbsorbHookOutcomeLikeCpp, AuraHookOutcomeLikeCpp, EffectHitHookOutcomeLikeCpp,
    run_map_aura_calc_amount_hook_like_cpp, run_map_aura_calc_periodic_hook_like_cpp,
    run_map_aura_lifecycle_hook_like_cpp, run_map_check_cast_hook_like_cpp,
    run_map_effect_hit_hook_like_cpp, run_map_target_select_hook_like_cpp,
    run_session_aura_calc_amount_hook_like_cpp,
    run_session_aura_calc_damage_and_healing_hook_like_cpp,
    run_session_aura_calc_periodic_hook_like_cpp, run_session_aura_lifecycle_hook_like_cpp,
    run_session_aura_proc_hook_like_cpp, run_session_calc_value_hook_like_cpp,
    run_session_check_cast_hook_like_cpp, run_session_crit_chance_hooks_like_cpp,
    run_session_dest_target_select_hook_like_cpp, run_session_effect_dispel_hook_like_cpp,
    run_session_effect_hit_hook_like_cpp, run_session_spell_lifecycle_hook_like_cpp,
    run_session_target_select_hook_like_cpp, run_snapshot_aura_absorb_hook_like_cpp,
    run_snapshot_aura_proc_check_hooks_like_cpp,
};
pub use executor::{
    drain_and_execute_delayed_script_events_for_host_like_cpp,
    flush_script_actions_for_creature_map_like_cpp, flush_script_actions_for_player_host_like_cpp,
    flush_script_actions_on_map_like_cpp, flush_sync_script_actions_for_player_host_like_cpp,
};
pub use hooks::{
    AuraHookKindLikeCpp, AuraScriptDispatchFnLikeCpp, AuraScriptHandlerLikeCpp,
    ScriptActionLikeCpp, ScriptArgsLikeCpp, ScriptBindingLikeCpp, SpellHookKindLikeCpp,
    SpellScriptDispatchFnLikeCpp, SpellScriptHandlerLikeCpp,
};
pub use registry::{SpellScriptRegistryLikeCpp, global_spell_script_registry_like_cpp};

/// True iff `spell_id` has a `spell_script_names` binding AND a registered
/// `SpellScript` handler in the global registry (keeps unscripted `DUMMY` /
/// `SCRIPT_EFFECT` spells fail-closed!).
#[must_use]
pub fn has_registered_spell_script_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: u32,
) -> bool {
    global_spell_script_registry_like_cpp().has_registered_spell_script(store, spell_id)
}

/// True iff `spell_id` has a `spell_script_names` binding AND a registered
/// `AuraScript` handler in the global registry.
#[must_use]
pub fn has_registered_aura_script_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: u32,
) -> bool {
    global_spell_script_registry_like_cpp().has_registered_aura_script(store, spell_id)
}

/// Resolve every registered binding for `spell_id` in exact multimap order.
#[must_use]
pub fn resolve_bound_scripts_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: u32,
) -> Vec<(&'static str, &'static ScriptBindingLikeCpp)> {
    global_spell_script_registry_like_cpp().resolve_bound_scripts(store, spell_id)
}

#[must_use]
pub fn has_spell_hook_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: u32,
    hook: SpellHookKindLikeCpp,
) -> bool {
    global_spell_script_registry_like_cpp().has_spell_hook_for_spell(store, spell_id, hook)
}

#[must_use]
pub fn has_aura_hook_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    spell_id: u32,
    hook: AuraHookKindLikeCpp,
) -> bool {
    global_spell_script_registry_like_cpp().has_aura_hook_for_spell(store, spell_id, hook)
}

/// Dispatch a `SpellScript` hook against a caller-supplied registry (tests & global wrapper).
pub fn dispatch_spell_hook_with_registry_like_cpp(
    registry: &SpellScriptRegistryLikeCpp,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: SpellHookKindLikeCpp,
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
) -> usize {
    registry.dispatch_spell_hook(store, hook, ctx)
}

/// Dispatch a `SpellScript` hook against the process-wide global registry.
pub fn dispatch_spell_hook_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: SpellHookKindLikeCpp,
    ctx: &mut SpellScriptCtxLikeCpp<'_>,
) -> usize {
    global_spell_script_registry_like_cpp().dispatch_spell_hook(store, hook, ctx)
}

/// Dispatch an `AuraScript` hook against a caller-supplied registry (tests & global wrapper).
pub fn dispatch_aura_hook_with_registry_like_cpp(
    registry: &SpellScriptRegistryLikeCpp,
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: AuraHookKindLikeCpp,
    ctx: &mut AuraScriptCtxLikeCpp,
) -> usize {
    registry.dispatch_aura_hook(store, hook, ctx)
}

/// Dispatch an `AuraScript` hook against the process-wide global registry.
pub fn dispatch_aura_hook_like_cpp(
    store: Option<&SpellScriptNamesStoreLikeCpp>,
    hook: AuraHookKindLikeCpp,
    ctx: &mut AuraScriptCtxLikeCpp,
) -> usize {
    global_spell_script_registry_like_cpp().dispatch_aura_hook(store, hook, ctx)
}

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/engine_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/dk_tests.rs"]
mod dk_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/druid_tests.rs"]
mod druid_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/hunter_tests.rs"]
mod hunter_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/mage_tests.rs"]
mod mage_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/paladin_tests.rs"]
mod paladin_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/priest_a_tests.rs"]
mod priest_a_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/priest_b_tests.rs"]
mod priest_b_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/rogue_tests.rs"]
mod rogue_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/shaman_tests.rs"]
mod shaman_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/warlock_tests.rs"]
mod warlock_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/warrior_tests.rs"]
mod warrior_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/quest_tests.rs"]
mod quest_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/pet_tests.rs"]
mod pet_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/generic_a_tests.rs"]
mod generic_a_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/generic_b_tests.rs"]
mod generic_b_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/generic_c_tests.rs"]
mod generic_c_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/item_a_tests.rs"]
mod item_a_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/item_b_tests.rs"]
mod item_b_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/item_c_tests.rs"]
mod item_c_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/item_d_tests.rs"]
mod item_d_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/b1_coverage_tests.rs"]
mod b1_coverage_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/events_a_tests.rs"]
mod events_a_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/events_b_tests.rs"]
mod events_b_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/zones_a_tests.rs"]
mod zones_a_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/zones_b_tests.rs"]
mod zones_b_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/zones_c_tests.rs"]
mod zones_c_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/zones_d_tests.rs"]
mod zones_d_tests;

#[cfg(test)]
#[path = "../../unit_tests/spell_scripts/l20_spell_coverage_tests.rs"]
mod l20_spell_coverage_tests;
