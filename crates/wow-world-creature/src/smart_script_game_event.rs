// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ `GameEventMgr::RunSmartAIScripts` (`GameEventMgr.cpp:1618-1655`)
//! dispatcher for canonical in-world `Creature` and `GameObject` SmartScripts.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use wow_ai::SmartEventContext;
use wow_core::ObjectGuid;
use wow_entities::PhaseShift;
use wow_map::MapManager;
use wow_world_core::session::directory::PlayerRegistry;

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_lifecycle::deliver_creature_text_packets_like_cpp;
use crate::smart_script_actions::execute_map_smart_actions_like_cpp;
use crate::smart_script_pending_casts::{
    append_executed_smart_cast_deliveries_like_cpp, execute_smart_pending_casts_like_cpp,
};
use crate::smart_script_runtime::{
    SmartScriptTickSummaryLikeCpp, apply_smart_action_to_creature, build_event_context,
};

static LIVE_CREATURE_TEXT_CATALOGS: OnceLock<Arc<CreatureTextCatalogsLikeCpp>> = OnceLock::new();

/// Register the production-loaded `CreatureTextCatalogsLikeCpp` once at startup
/// so `GameEventMgr::RunSmartAIScripts` can dispatch live `SmartAI`/`SmartGameObjectAI`
/// `OnGameEvent` hooks across canonical maps.
pub fn register_live_creature_text_catalogs_like_cpp(catalogs: Arc<CreatureTextCatalogsLikeCpp>) {
    let _ = LIVE_CREATURE_TEXT_CATALOGS.set(catalogs);
    wow_world_core::session::register_quest_smart_ai_dispatch_hook_like_cpp(
        crate::smart_script_quest::dispatch_quest_smart_ai_from_session_core_hook_like_cpp,
    );
    wow_world_core::session::register_gossip_hello_smart_ai_dispatch_hook_like_cpp(
        crate::smart_script_interactive::dispatch_gossip_hello_smart_ai_from_session_core_hook_like_cpp,
    );
    wow_world_core::session::register_gossip_select_smart_ai_dispatch_hook_like_cpp(
        crate::smart_script_interactive::dispatch_gossip_select_smart_ai_from_session_core_hook_like_cpp,
    );
    wow_world_core::session::register_receive_emote_smart_ai_dispatch_hook_like_cpp(
        crate::smart_script_interactive::dispatch_receive_emote_smart_ai_from_session_core_hook_like_cpp,
    );
    wow_world_core::session::register_passenger_boarded_smart_ai_dispatch_hook_like_cpp(
        crate::smart_script_interactive::dispatch_passenger_boarded_smart_ai_from_session_core_hook_like_cpp,
    );
    wow_world_core::session::register_combat_smart_ai_dispatch_hook_like_cpp(
        crate::smart_script_combat::dispatch_combat_smart_ai_from_session_core_hook_like_cpp,
    );
    crate::world_scripts::install_world_script_dispatch_hook_like_cpp();
    let _ = crate::world_scripts::global_world_script_registry_like_cpp();
    let _ = wow_world_spell::spell_scripts::global_spell_script_registry_like_cpp();
}

/// Read the startup-registered `CreatureTextCatalogsLikeCpp`, if installed.
#[must_use]
pub fn live_creature_text_catalogs_like_cpp() -> Option<&'static CreatureTextCatalogsLikeCpp> {
    LIVE_CREATURE_TEXT_CATALOGS.get().map(Arc::as_ref)
}

/// Result summary of one `GameEventMgr::RunSmartAIScripts(event_id, activate)` pass.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GameEventSmartAiDispatchSummaryLikeCpp {
    pub maps_visited: usize,
    pub creature_candidates: usize,
    pub gameobject_candidates: usize,
    pub creatures_dispatched: usize,
    pub gameobjects_dispatched: usize,
    pub actions_executed: usize,
    pub packets_delivered: usize,
    pub state_mutations: usize,
}

/// Dispatch C++ `GameEventMgr::RunSmartAIScripts(event_id, activate)` across all
/// canonical maps in `manager` (`GameEventMgr.cpp:1618-1655`).
///
/// Lock contract: caller holds `&mut MapManager` (and may also hold
/// `CanonicalSpawnMetadataLikeCpp`). This function acquires only
/// `catalogs.smart_runtime_state` briefly, never re-acquires `MapManager` or
/// `CanonicalSpawnMetadataLikeCpp`, and delivers chat/sound/visual packets via
/// non-blocking `flume::try_send` through `player_registry`.
pub fn dispatch_game_event_smart_ai_scripts_like_cpp(
    manager: &mut MapManager,
    event_id: u16,
    activate: bool,
    catalogs: &CreatureTextCatalogsLikeCpp,
    player_registry: Option<&PlayerRegistry>,
) -> GameEventSmartAiDispatchSummaryLikeCpp {
    if player_registry.is_none()
        && let Some(global_reg) = PlayerRegistry::global_live_game_event_registry_like_cpp()
    {
        return dispatch_game_event_smart_ai_scripts_like_cpp(
            manager,
            event_id,
            activate,
            catalogs,
            Some(global_reg.as_ref()),
        );
    }
    let mut out = GameEventSmartAiDispatchSummaryLikeCpp::default();
    let store = catalogs.smart_scripts.as_ref();

    // Collect (map_id, instance_id, difficulty_id, creatures, gameobjects) per map.
    let mut per_map: Vec<(u16, u32, u32, Vec<ObjectGuid>, Vec<ObjectGuid>)> = Vec::new();
    manager.do_for_all_maps(|managed_map| {
        out.maps_visited += 1;
        let (creatures, gameobjects) = managed_map
            .map()
            .game_event_smart_ai_target_guids_like_cpp();
        out.creature_candidates += creatures.len();
        out.gameobject_candidates += gameobjects.len();
        if let Ok(map_id) = u16::try_from(managed_map.map_id()) {
            per_map.push((
                map_id,
                managed_map.instance_id(),
                managed_map.difficulty() as u32,
                creatures,
                gameobjects,
            ));
        }
    });

    if store.is_empty() || (out.creature_candidates == 0 && out.gameobject_candidates == 0) {
        return out;
    }

    let recipients = player_registry
        .map(|r| r.creature_text_recipients_with_map_manager(manager, |_| None))
        .unwrap_or_default();
    let mut deliveries = Vec::new();
    let mut tick_summary = SmartScriptTickSummaryLikeCpp::default();
    let mut admitted_creatures: Vec<(u16, u32, ObjectGuid)> = Vec::new();

    if let Ok(mut state) = catalogs.smart_runtime_state.lock() {
        for (map_id, instance_id, diff_id, creatures, gameobjects) in per_map {
            for guid in &creatures {
                admitted_creatures.push((map_id, instance_id, *guid));
            }
            let Some(managed_map) = manager.find_map_mut(u32::from(map_id), instance_id) else {
                continue;
            };

            // 1. In-world Creatures (`SmartAI::OnGameEvent`, `SmartAI.cpp:864-867`).
            for guid in creatures {
                let _ = managed_map
                    .map_mut()
                    .with_creature_mut_like_cpp(guid, |creature| {
                        let entry = creature.entry();
                        let spawn_id = creature.spawn_id();
                        if let Some((rt, _newly_created)) = state.ensure_runtime(
                            (map_id, instance_id, guid),
                            entry,
                            spawn_id,
                            store,
                        ) {
                            let ctx = build_event_context(
                                creature,
                                None,
                                u32::from(event_id),
                                0,
                                diff_id,
                            );
                            let actions =
                                rt.on_game_event_like_cpp(activate, event_id, &ctx, Some(store));
                            out.creatures_dispatched += 1;
                            for action in actions {
                                apply_smart_action_to_creature(
                                    creature,
                                    map_id,
                                    instance_id,
                                    guid,
                                    action,
                                    catalogs,
                                    &recipients,
                                    None,
                                    &mut deliveries,
                                    &mut tick_summary,
                                );
                            }
                        }
                    });
            }

            // 2. In-world GameObjects (`SmartGameObjectAI::OnGameEvent`, `SmartAI.cpp:1073-1076`).
            for guid in gameobjects {
                let Some((entry, spawn_id)) = managed_map
                    .map()
                    .get_typed_game_object(guid)
                    .map(|go| (go.world().object().entry(), go.spawn_id()))
                else {
                    continue;
                };
                if let Some((rt, _newly_created)) = state.ensure_gameobject_runtime(
                    (map_id, instance_id, guid),
                    entry,
                    spawn_id,
                    store,
                ) {
                    let ctx = SmartEventContext {
                        var0: u32::from(event_id),
                        difficulty_id: diff_id,
                        ..SmartEventContext::default()
                    };
                    let actions = rt.on_game_event_like_cpp(activate, event_id, &ctx, Some(store));
                    out.gameobjects_dispatched += 1;
                    for action in actions {
                        tick_summary.actions_executed += 1;
                        tick_summary
                            .deferred_actions
                            .push((map_id, instance_id, guid, action));
                    }
                }
            }
        }

        // 3. Execute map-level deferred SmartAI actions (GO state/flags, world effects, etc.).
        if !tick_summary.deferred_actions.is_empty() {
            execute_map_smart_actions_like_cpp(
                manager,
                &mut state,
                &admitted_creatures,
                catalogs,
                &recipients,
                None,
                &mut deliveries,
                &mut tick_summary,
            );
        }
    }

    if !tick_summary.pending_casts.is_empty() {
        let executed = execute_smart_pending_casts_like_cpp(
            manager,
            &tick_summary.pending_casts,
            catalogs.spell_store.as_deref(),
            catalogs.spell_duration_store.as_deref(),
            catalogs.difficulty_store.as_deref(),
        );
        if !executed.is_empty() {
            let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();
            for r in &recipients {
                if !r.is_in_world {
                    continue;
                }
                if let Some(map_entry) = manager.find_map(u32::from(r.map_id), r.instance_id)
                    && let Some(player) = map_entry.map().get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, player.unit().world().phase_shift().clone());
                }
            }
            append_executed_smart_cast_deliveries_like_cpp(
                &executed,
                &recipients,
                &recipient_phases,
                catalogs.spell_x_spell_visual_store.as_deref(),
                catalogs.difficulty_store.as_deref(),
                &mut deliveries,
            );
        }
    }

    if let Some(registry) = player_registry {
        out.packets_delivered = deliver_creature_text_packets_like_cpp(&deliveries, registry);
        for &(map_id, instance_id) in &tick_summary.visibility_dirty_maps {
            for r in &recipients {
                if r.is_in_world && r.map_id == map_id && r.instance_id == instance_id {
                    let _ = registry.request_current_visibility_refresh(
                        r.registration,
                        map_id,
                        instance_id,
                    );
                }
            }
        }
    }
    out.actions_executed = tick_summary.actions_executed;
    out.state_mutations = tick_summary.state_mutations;
    out
}

#[cfg(test)]
#[path = "../unit_tests/smart_script_game_event.rs"]
mod tests;
