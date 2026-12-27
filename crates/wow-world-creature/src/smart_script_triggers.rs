// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Live C++ `SmartTrigger`, `SmartEventTrigger`, `SmartGameObjectAI::EventInform`,
//! and `SmartGameObjectAI::OnLootStateChanged` dispatchers (`SmartAI.cpp:1078-1125, 1237-1250`).

use std::collections::HashMap;

use wow_ai::{SmartEventContext, SmartScriptRuntime};
use wow_core::ObjectGuid;
use wow_entities::PhaseShift;
use wow_map::MapManager;
use wow_world_core::session::SharedCanonicalMapManager;
use wow_world_core::session::directory::{PlayerCreatureTextRecipientLikeCpp, PlayerRegistry};

use crate::creature_text_catalogs::CreatureTextCatalogsLikeCpp;
use crate::creature_text_lifecycle::deliver_creature_text_packets_like_cpp;
use crate::creature_text_runtime::CreatureTextDeliveryLikeCpp;
use crate::smart_script_actions::execute_map_smart_actions_like_cpp;
use crate::smart_script_combat::CombatSmartAiDispatchSummaryLikeCpp;
use crate::smart_script_pending_casts::{
    SmartScriptExecutedCastLikeCpp, append_executed_smart_cast_deliveries_like_cpp,
    execute_smart_pending_casts_like_cpp,
};
use crate::smart_script_runtime::{
    CreatureSmartScriptRuntimeStateLikeCpp, SmartScriptTickSummaryLikeCpp,
};

/// Evaluate `SmartGameObjectAI::SpellHit` (`SMART_EVENT_SPELLHIT = 8`) while
/// `map_guard` and `state` are already held, pushing emitted actions to `summary.deferred_actions`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dispatch_smart_go_spell_hit_on_locked_map_like_cpp(
    map_guard: &MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    go_guid: ObjectGuid,
    caster_guid: Option<ObjectGuid>,
    spell_id: u32,
    school_mask: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> usize {
    let store = catalogs.smart_scripts.as_ref();
    let Some(managed_map) = map_guard.find_map(u32::from(map_id), instance_id) else {
        return 0;
    };
    let diff_id = managed_map.difficulty() as u32;
    let Some((entry, spawn_id)) = managed_map
        .map()
        .get_typed_game_object(go_guid)
        .map(|go| (go.world().object().entry(), go.spawn_id()))
    else {
        return 0;
    };
    let Some((rt, newly_created)) =
        state.ensure_gameobject_runtime((map_id, instance_id, go_guid), entry, spawn_id, store)
    else {
        return 0;
    };
    let base_ctx = SmartEventContext {
        invoker: caster_guid,
        is_player_invoker: caster_guid.is_some_and(|g| g.is_player()),
        var0: spell_id,
        var1: school_mask,
        difficulty_id: diff_id,
        ..SmartEventContext::default()
    };
    let mut actions = if newly_created {
        rt.on_initialize(Some(store), &base_ctx)
    } else {
        Vec::new()
    };
    let event_actions =
        rt.on_spell_hit_like_cpp(caster_guid, spell_id, school_mask, &base_ctx, Some(store));
    let fired = usize::from(!event_actions.is_empty());
    if fired > 0 {
        summary.events_processed += 1;
    }
    actions.extend(event_actions);
    for action in actions {
        summary.actions_executed += 1;
        summary
            .deferred_actions
            .push((map_id, instance_id, go_guid, action));
    }
    fired
}

/// Evaluate `SmartGameObjectAI::OnLootStateChanged` (`SMART_EVENT_GO_LOOT_STATE_CHANGED = 70`)
/// while `map_guard` and `state` are already held, pushing emitted actions to `summary.deferred_actions`.
pub(crate) fn dispatch_smart_go_loot_state_changed_on_locked_map_like_cpp(
    map_guard: &MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    go_guid: ObjectGuid,
    loot_state: u32,
    unit_guid: Option<ObjectGuid>,
    catalogs: &CreatureTextCatalogsLikeCpp,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> usize {
    let store = catalogs.smart_scripts.as_ref();
    let Some(managed_map) = map_guard.find_map(u32::from(map_id), instance_id) else {
        return 0;
    };
    let diff_id = managed_map.difficulty() as u32;
    let Some((entry, spawn_id)) = managed_map
        .map()
        .get_typed_game_object(go_guid)
        .map(|go| (go.world().object().entry(), go.spawn_id()))
    else {
        return 0;
    };
    let Some((rt, newly_created)) =
        state.ensure_gameobject_runtime((map_id, instance_id, go_guid), entry, spawn_id, store)
    else {
        return 0;
    };
    let ctx = SmartEventContext {
        invoker: unit_guid,
        is_player_invoker: unit_guid.is_some_and(|g| g.is_player()),
        var0: loot_state,
        difficulty_id: diff_id,
        ..SmartEventContext::default()
    };
    let mut actions = if newly_created {
        rt.on_initialize(Some(store), &ctx)
    } else {
        Vec::new()
    };
    let event_actions =
        rt.on_go_loot_state_changed_like_cpp(loot_state, unit_guid, &ctx, Some(store));
    let fired = usize::from(!event_actions.is_empty());
    if fired > 0 {
        summary.events_processed += 1;
    }
    actions.extend(event_actions);
    for action in actions {
        summary.actions_executed += 1;
        summary
            .deferred_actions
            .push((map_id, instance_id, go_guid, action));
    }
    fired
}

/// Evaluate `SmartGameObjectAI::EventInform` (`SMART_EVENT_GO_EVENT_INFORM = 71`)
/// while `map_guard` and `state` are already held, pushing emitted actions to `summary.deferred_actions`.
pub(crate) fn dispatch_smart_go_event_inform_on_locked_map_like_cpp(
    map_guard: &MapManager,
    state: &mut CreatureSmartScriptRuntimeStateLikeCpp,
    map_id: u16,
    instance_id: u32,
    go_guid: ObjectGuid,
    event_id: u32,
    catalogs: &CreatureTextCatalogsLikeCpp,
    summary: &mut SmartScriptTickSummaryLikeCpp,
) -> usize {
    let store = catalogs.smart_scripts.as_ref();
    let Some(managed_map) = map_guard.find_map(u32::from(map_id), instance_id) else {
        return 0;
    };
    let diff_id = managed_map.difficulty() as u32;
    let Some((entry, spawn_id)) = managed_map
        .map()
        .get_typed_game_object(go_guid)
        .map(|go| (go.world().object().entry(), go.spawn_id()))
    else {
        return 0;
    };
    let Some((rt, newly_created)) =
        state.ensure_gameobject_runtime((map_id, instance_id, go_guid), entry, spawn_id, store)
    else {
        return 0;
    };
    let ctx = SmartEventContext {
        var0: event_id,
        difficulty_id: diff_id,
        ..SmartEventContext::default()
    };
    let mut actions = if newly_created {
        rt.on_initialize(Some(store), &ctx)
    } else {
        Vec::new()
    };
    let event_actions = rt.on_go_event_inform_like_cpp(event_id, &ctx, Some(store));
    let fired = usize::from(!event_actions.is_empty());
    if fired > 0 {
        summary.events_processed += 1;
    }
    actions.extend(event_actions);
    for action in actions {
        summary.actions_executed += 1;
        summary
            .deferred_actions
            .push((map_id, instance_id, go_guid, action));
    }
    fired
}

/// Execute deferred actions produced by an ephemeral or GO trigger script under `MapManager`,
/// draining spawn groups, pending casts, game-event controls, and visibility marks cleanly.
#[allow(clippy::too_many_arguments)]
fn drain_trigger_summary_like_cpp(
    map_guard: &mut MapManager,
    catalogs: &CreatureTextCatalogsLikeCpp,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
    summary: &mut SmartScriptTickSummaryLikeCpp,
    executed_casts: &mut Vec<SmartScriptExecutedCastLikeCpp>,
    recipient_phases: &mut HashMap<ObjectGuid, PhaseShift>,
) {
    if !summary.deferred_actions.is_empty()
        && let Ok(mut state) = catalogs.smart_runtime_state.lock()
    {
        execute_map_smart_actions_like_cpp(
            map_guard,
            &mut state,
            &[],
            catalogs,
            recipients,
            None,
            deliveries,
            summary,
        );
    }
    if !summary.pending_spawn_group_actions.is_empty()
        && let Some(hook) = catalogs.spawn_group_hook.as_deref()
    {
        for req in &summary.pending_spawn_group_actions.clone() {
            if let Some(map_entry) = map_guard.find_map_mut(u32::from(req.map_id), req.instance_id)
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
        let casts = execute_smart_pending_casts_like_cpp(
            map_guard,
            &summary.pending_casts,
            catalogs.spell_store.as_deref(),
            catalogs.spell_duration_store.as_deref(),
            catalogs.difficulty_store.as_deref(),
        );
        if !casts.is_empty() {
            for r in recipients {
                if !r.is_in_world {
                    continue;
                }
                if let Some(map_entry) = map_guard.find_map(u32::from(r.map_id), r.instance_id)
                    && let Some(player) = map_entry.map().get_typed_player(r.guid)
                {
                    recipient_phases.insert(r.guid, player.unit().world().phase_shift().clone());
                }
            }
            executed_casts.extend(casts);
        }
    }
}

/// Dispatch C++ `SmartTrigger::OnTrigger` (`SmartAI.cpp:1108-1125`,
/// `SMART_SCRIPT_TYPE_AREATRIGGER = 2`, `SMART_EVENT_AREATRIGGER_ONTRIGGER = 46`).
#[allow(clippy::too_many_arguments)]
pub fn dispatch_smart_area_trigger_like_cpp(
    map_id: u16,
    instance_id: u32,
    trigger_id: u32,
    player_guid: ObjectGuid,
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    registry: &PlayerRegistry,
    group_for_player: impl Fn(ObjectGuid) -> Option<ObjectGuid>,
) -> CombatSmartAiDispatchSummaryLikeCpp {
    let mut out = CombatSmartAiDispatchSummaryLikeCpp::default();
    let rows = catalogs
        .smart_scripts
        .get_script_for_areatrigger(trigger_id);
    if rows.is_empty() {
        return out;
    }
    let recipients = registry.creature_text_recipients(&group_for_player);
    let mut deliveries = Vec::new();
    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let mut executed_casts = Vec::new();
    let mut recipient_phases = HashMap::new();
    {
        let Ok(mut map_guard) = manager.lock() else {
            return out;
        };
        let diff_id = map_guard
            .find_map(u32::from(map_id), instance_id)
            .map_or(0, |m| m.difficulty() as u32);
        let mut rt =
            SmartScriptRuntime::new(rows, u64::from(trigger_id) ^ (player_guid.counter() as u64));
        let ctx = SmartEventContext {
            invoker: Some(player_guid),
            is_player_invoker: true,
            var0: trigger_id,
            difficulty_id: diff_id,
            ..SmartEventContext::default()
        };
        let store = catalogs.smart_scripts.as_ref();
        let mut actions = rt.on_initialize(Some(store), &ctx);
        let fired_actions = rt.on_area_trigger_like_cpp(player_guid, trigger_id, &ctx, Some(store));
        if !fired_actions.is_empty() {
            out.events_processed += 1;
            summary.events_processed += 1;
        }
        actions.extend(fired_actions);
        for action in actions {
            summary.actions_executed += 1;
            summary
                .deferred_actions
                .push((map_id, instance_id, player_guid, action));
        }
        drain_trigger_summary_like_cpp(
            &mut map_guard,
            catalogs,
            &recipients,
            &mut deliveries,
            &mut summary,
            &mut executed_casts,
            &mut recipient_phases,
        );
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

/// Dispatch C++ `SmartEventTrigger::OnTrigger` (`SmartAI.cpp:1237-1250`,
/// `SMART_SCRIPT_TYPE_EVENT = 3`, `SMART_EVENT_SEND_EVENT_TRIGGER = 87`) and/or
/// `SmartGameObjectAI::EventInform` (`SmartAI.cpp:1083-1086`, `SMART_EVENT_GO_EVENT_INFORM = 71`)
/// strictly outside `MapManager`.
#[allow(clippy::too_many_arguments)]
pub fn dispatch_smart_game_event_trigger_and_go_inform_like_cpp(
    catalogs: &CreatureTextCatalogsLikeCpp,
    manager: &SharedCanonicalMapManager,
    map_id: u16,
    instance_id: u32,
    event_id: u32,
    script_name: &str,
    source_guid: Option<ObjectGuid>,
    target_guid: Option<ObjectGuid>,
    recipients: &[PlayerCreatureTextRecipientLikeCpp],
    executed_casts: &mut Vec<SmartScriptExecutedCastLikeCpp>,
    dirty_maps: &mut Vec<(u16, u32)>,
    deliveries: &mut Vec<CreatureTextDeliveryLikeCpp>,
) -> usize {
    if catalogs.smart_scripts.is_empty() || event_id == 0 {
        return 0;
    }
    let event_rows = if script_name == "SmartEventTrigger" {
        catalogs.smart_scripts.get_script_for_event(event_id)
    } else {
        &[]
    };
    let go_target = target_guid.filter(ObjectGuid::is_game_object);
    if event_rows.is_empty() && go_target.is_none() {
        return 0;
    }

    let mut summary = SmartScriptTickSummaryLikeCpp::default();
    let mut new_casts = Vec::new();
    let mut recipient_phases = HashMap::new();
    let mut fired = 0usize;
    {
        let Ok(mut map_guard) = manager.lock() else {
            return 0;
        };
        let diff_id = map_guard
            .find_map(u32::from(map_id), instance_id)
            .map_or(0, |m| m.difficulty() as u32);
        let store = catalogs.smart_scripts.as_ref();

        // 1. C++ `GameEvents::Trigger` (`GameEventSender.cpp:41`): `sScriptMgr->OnEventTrigger`
        //    -> `SmartEventTrigger::OnTrigger` (`SmartAI.cpp:1242-1249`).
        if !event_rows.is_empty() {
            let base_guid = target_guid.or(source_guid).unwrap_or(ObjectGuid::EMPTY);
            let mut rt = SmartScriptRuntime::new(
                event_rows,
                u64::from(event_id) ^ (base_guid.counter() as u64),
            );
            let ctx = SmartEventContext {
                invoker: source_guid,
                is_player_invoker: source_guid.is_some_and(|g| g.is_player()),
                difficulty_id: diff_id,
                ..SmartEventContext::default()
            };
            let mut actions = rt.on_initialize(Some(store), &ctx);
            let ev_actions = rt.on_send_event_trigger_like_cpp(source_guid, &ctx, Some(store));
            if !ev_actions.is_empty() {
                fired += 1;
                summary.events_processed += 1;
            }
            actions.extend(ev_actions);
            for action in actions {
                summary.actions_executed += 1;
                summary
                    .deferred_actions
                    .push((map_id, instance_id, base_guid, action));
            }
        }

        // 2. C++ `GameEvents::Trigger` (`GameEventSender.cpp:43-45`): `goTarget->AI()->EventInform`.
        if let Some(go_guid) = go_target
            && let Ok(mut state) = catalogs.smart_runtime_state.lock()
        {
            fired += dispatch_smart_go_event_inform_on_locked_map_like_cpp(
                &map_guard,
                &mut state,
                map_id,
                instance_id,
                go_guid,
                event_id,
                catalogs,
                &mut summary,
            );
        }

        drain_trigger_summary_like_cpp(
            &mut map_guard,
            catalogs,
            recipients,
            deliveries,
            &mut summary,
            &mut new_casts,
            &mut recipient_phases,
        );
    }

    if !new_casts.is_empty() {
        append_executed_smart_cast_deliveries_like_cpp(
            &new_casts,
            recipients,
            &recipient_phases,
            catalogs.spell_x_spell_visual_store.as_deref(),
            catalogs.difficulty_store.as_deref(),
            deliveries,
        );
        executed_casts.extend(new_casts);
    }
    if !summary.pending_game_event_controls.is_empty()
        && let Some(hook) = catalogs.game_event_control_hook.as_deref()
    {
        for &(start, ge_id) in &summary.pending_game_event_controls {
            let _ = hook(start, ge_id);
        }
    }
    for key in summary.visibility_dirty_maps {
        if !dirty_maps.contains(&key) {
            dirty_maps.push(key);
        }
    }
    fired
}
