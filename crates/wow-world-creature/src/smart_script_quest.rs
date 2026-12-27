// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ `SmartAI::OnQuestAccept` / `SmartAI::OnQuestReward` and
//! `SmartGameObjectAI::OnQuestAccept` / `SmartGameObjectAI::OnQuestReward`
//! (`Player.cpp:14256-14295, 14889-14910`, `SmartAI.cpp:766-774, 1039-1048`,
//! `SMART_EVENT_ACCEPTED_QUEST = 19`, `SMART_EVENT_REWARD_QUEST = 20`)
//! dispatcher for canonical in-world creatures and GameObjects.

use std::collections::HashMap;

use wow_ai::SmartEventContext;
use wow_core::ObjectGuid;
use wow_entities::PhaseShift;
use wow_world_core::session::SharedCanonicalMapManager;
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

/// Result summary of one `OnQuestAccept` or `OnQuestReward` SmartAI dispatch.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct QuestSmartAiDispatchSummaryLikeCpp {
    pub events_processed: usize,
    pub actions_executed: usize,
    pub casts_executed: usize,
    pub packets_delivered: usize,
    pub state_mutations: usize,
}

/// Dispatch C++ `OnQuestAccept` (`reward_opt == None`, `SMART_EVENT_ACCEPTED_QUEST = 19`)
/// or `OnQuestReward` (`reward_opt == Some(opt)`, `SMART_EVENT_REWARD_QUEST = 20`)
/// for a canonical in-world `Creature` or `GameObject` quest giver.
///
/// Lock contract: snapshots `PlayerRegistry` recipients outside `MapManager`,
/// acquires `MapManager` -> `catalogs.smart_runtime_state`, drops
/// `smart_runtime_state` before any `spawn_group_hook`, executes pending casts
/// while holding `MapManager`, drops `MapManager`, and delivers all packets,
/// game-event hooks, conversation script events, and visibility refreshes
/// strictly outside all locks.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_quest_smart_ai_like_cpp(
    map_id: u16,
    instance_id: u32,
    quest_giver_guid: ObjectGuid,
    player_guid: ObjectGuid,
    quest_id: u32,
    reward_opt: Option<u32>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> QuestSmartAiDispatchSummaryLikeCpp {
    let mut out = QuestSmartAiDispatchSummaryLikeCpp::default();
    if (!quest_giver_guid.is_creature() && !quest_giver_guid.is_game_object())
        || catalogs.smart_scripts.is_empty()
    {
        return out;
    }

    let recipients = registry.creature_text_recipients(&group_for_player);
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let mut executed_casts = Vec::new();
    let mut recipient_phases: HashMap<ObjectGuid, PhaseShift> = HashMap::new();

    {
        let Ok(mut map_guard) = manager.lock() else {
            return out;
        };
        let store = catalogs.smart_scripts.as_ref();
        if let Ok(mut state) = catalogs.smart_runtime_state.lock() {
            if let Some(managed_map) = map_guard.find_map_mut(u32::from(map_id), instance_id) {
                let diff_id = managed_map.difficulty() as u32;
                if quest_giver_guid.is_creature() {
                    let _ = managed_map.map_mut().with_creature_mut_like_cpp(
                        quest_giver_guid,
                        |creature| {
                            let entry = creature.entry();
                            let spawn_id = creature.spawn_id();
                            if let Some((rt, newly_created)) = state.ensure_runtime(
                                (map_id, instance_id, quest_giver_guid),
                                entry,
                                spawn_id,
                                store,
                            ) {
                                let ctx = build_event_context(
                                    creature,
                                    Some(player_guid),
                                    quest_id,
                                    reward_opt.unwrap_or(0),
                                    diff_id,
                                );
                                let mut actions = if newly_created {
                                    rt.on_initialize(Some(store), &ctx)
                                } else {
                                    Vec::new()
                                };
                                let quest_actions = match reward_opt {
                                    None => rt.on_accepted_quest_like_cpp(
                                        player_guid,
                                        quest_id,
                                        &ctx,
                                        Some(store),
                                    ),
                                    Some(opt) => rt.on_reward_quest_like_cpp(
                                        player_guid,
                                        quest_id,
                                        opt,
                                        &ctx,
                                        Some(store),
                                    ),
                                };
                                if !quest_actions.is_empty() {
                                    out.events_processed += 1;
                                }
                                actions.extend(quest_actions);
                                for action in actions {
                                    apply_smart_action_to_creature(
                                        creature,
                                        map_id,
                                        instance_id,
                                        quest_giver_guid,
                                        action,
                                        catalogs,
                                        &recipients,
                                        None,
                                        &mut deliveries,
                                        &mut summary,
                                    );
                                }
                            }
                        },
                    );
                } else if quest_giver_guid.is_game_object()
                    && let Some((entry, spawn_id)) = managed_map
                        .map()
                        .get_typed_game_object(quest_giver_guid)
                        .map(|go| (go.world().object().entry(), go.spawn_id()))
                    && let Some((rt, newly_created)) = state.ensure_gameobject_runtime(
                        (map_id, instance_id, quest_giver_guid),
                        entry,
                        spawn_id,
                        store,
                    )
                {
                    let ctx = SmartEventContext {
                        invoker: Some(player_guid),
                        is_player_invoker: player_guid.is_player(),
                        var0: quest_id,
                        var1: reward_opt.unwrap_or(0),
                        difficulty_id: diff_id,
                        ..SmartEventContext::default()
                    };
                    let mut actions = if newly_created {
                        rt.on_initialize(Some(store), &ctx)
                    } else {
                        Vec::new()
                    };
                    let quest_actions = match reward_opt {
                        None => {
                            rt.on_accepted_quest_like_cpp(player_guid, quest_id, &ctx, Some(store))
                        }
                        Some(opt) => rt.on_reward_quest_like_cpp(
                            player_guid,
                            quest_id,
                            opt,
                            &ctx,
                            Some(store),
                        ),
                    };
                    if !quest_actions.is_empty() {
                        out.events_processed += 1;
                    }
                    actions.extend(quest_actions);
                    for action in actions {
                        summary.actions_executed += 1;
                        summary.deferred_actions.push((
                            map_id,
                            instance_id,
                            quest_giver_guid,
                            action,
                        ));
                    }
                }
            }

            if !summary.deferred_actions.is_empty() {
                let admitted: Vec<(u16, u32, ObjectGuid)> = if quest_giver_guid.is_creature() {
                    vec![(map_id, instance_id, quest_giver_guid)]
                } else {
                    Vec::new()
                };
                execute_map_smart_actions_like_cpp(
                    &mut map_guard,
                    &mut state,
                    &admitted,
                    catalogs,
                    &recipients,
                    None,
                    &mut deliveries,
                    &mut summary,
                );
            }
            drop(state);
        }

        if !summary.pending_spawn_group_actions.is_empty()
            && let Some(hook) = catalogs.spawn_group_hook.as_deref()
        {
            for req in &summary.pending_spawn_group_actions.clone() {
                if let Some(map_entry) =
                    map_guard.find_map_mut(u32::from(req.map_id), req.instance_id)
                    && hook(
                        map_entry.map_mut(),
                        req.group_id,
                        req.spawn,
                        req.spawn_flags,
                    )
                {
                    summary.state_mutations += 1;
                    summary.mark_visibility_dirty_like_cpp(req.map_id, req.instance_id);
                }
            }
        }

        if !summary.pending_casts.is_empty() {
            executed_casts = execute_smart_pending_casts_like_cpp(
                &mut map_guard,
                &summary.pending_casts,
                catalogs.spell_store.as_deref(),
                catalogs.spell_duration_store.as_deref(),
                catalogs.difficulty_store.as_deref(),
            );
            for r in &recipients {
                if !r.is_in_world {
                    continue;
                }
                if let Some(map_entry) = map_guard.find_map(u32::from(r.map_id), r.instance_id)
                    && let Some(player) = map_entry.map().get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, player.unit().world().phase_shift().clone());
                }
            }
        }
    }

    if !executed_casts.is_empty() {
        append_executed_smart_cast_deliveries_like_cpp(
            &executed_casts,
            &recipients,
            &recipient_phases,
            catalogs.spell_x_spell_visual_store.as_deref(),
            catalogs.difficulty_store.as_deref(),
            &mut deliveries,
        );
    }

    out.casts_executed = executed_casts.len();
    out.actions_executed = summary.actions_executed;
    out.state_mutations = summary.state_mutations;
    out.packets_delivered = deliver_creature_text_packets_like_cpp(&deliveries, registry);

    if !summary.pending_game_event_controls.is_empty()
        && let Some(hook) = catalogs.game_event_control_hook.as_deref()
    {
        for &(start, event_id) in &summary.pending_game_event_controls {
            if hook(start, event_id) {
                out.state_mutations += 1;
            }
        }
    }
    if !summary.pending_conversation_script_events.is_empty() {
        let conv_registry = wow_world_core::session::global_conversation_script_registry_like_cpp();
        for ev in &summary.pending_conversation_script_events {
            conv_registry.dispatch_like_cpp(ev);
        }
    }
    for &(dirty_map_id, dirty_instance_id) in &summary.visibility_dirty_maps {
        for r in &recipients {
            if r.is_in_world && r.map_id == dirty_map_id && r.instance_id == dirty_instance_id {
                let _ = registry.request_current_visibility_refresh(
                    r.registration,
                    dirty_map_id,
                    dirty_instance_id,
                );
            }
        }
    }
    out
}

/// Dispatch live `OnQuestAccept` (`reward_opt == None`) or `OnQuestReward`
/// (`reward_opt == Some(opt)`) from a session's `SessionCore` using the
/// startup-registered `CreatureTextCatalogsLikeCpp`.
pub fn dispatch_quest_smart_ai_from_session_core_like_cpp(
    core: &wow_world_core::session::SessionCore,
    quest_giver_guid: ObjectGuid,
    quest_id: u32,
    reward_opt: Option<u32>,
) -> QuestSmartAiDispatchSummaryLikeCpp {
    if !quest_giver_guid.is_creature() && !quest_giver_guid.is_game_object() {
        return Default::default();
    }
    let (Some(player_guid), Some(manager), Some(registry), Some(catalogs)) = (
        core.player_guid,
        core.canonical_map_manager.as_ref(),
        core.player_registry.as_deref(),
        crate::live_creature_text_catalogs_like_cpp(),
    ) else {
        return Default::default();
    };
    let (map_id, instance_id) = core.current_runtime_map_key_like_cpp();
    let group_snapshots = core
        .group_registry()
        .map(|reg| reg.snapshots())
        .unwrap_or_default();
    dispatch_quest_smart_ai_like_cpp(
        map_id,
        instance_id,
        quest_giver_guid,
        player_guid,
        quest_id,
        reward_opt,
        catalogs,
        manager,
        registry,
        |p_guid| {
            group_snapshots
                .iter()
                .find(|group| group.members.contains(&p_guid))
                .map(|group| ObjectGuid::create_group(group.group_guid))
        },
    )
}

/// Thin `fn`-pointer adapter registered into `wow_world_core` when
/// `register_live_creature_text_catalogs_like_cpp` runs at startup.
pub(crate) fn dispatch_quest_smart_ai_from_session_core_hook_like_cpp(
    core: &wow_world_core::session::SessionCore,
    quest_giver_guid: ObjectGuid,
    quest_id: u32,
    reward_opt: Option<u32>,
) {
    let _ = dispatch_quest_smart_ai_from_session_core_like_cpp(
        core,
        quest_giver_guid,
        quest_id,
        reward_opt,
    );
}
