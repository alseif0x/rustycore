// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Canonical world-loop tick driver for registered `CreatureScript` and
//! `GameObjectScript` `UpdateAi` handlers.
//!
//! Operates strictly on `&SharedCanonicalMapManager` with zero session state
//! and zero nested locks:
//! 1. O(1) short-circuit when no `UpdateAi` handlers exist or an entity has an
//!    empty/unregistered `script_name`.
//! 2. Snapshot scripted entities under a single brief `MapManager` lock, then
//!    drop `MapManager` before executing script logic (safe for state tables).
//! 3. Flush emitted map actions under a fresh `MapManager` lock, drop it, and
//!    finally execute post-map state/delayed-cast actions.

use wow_core::{ObjectGuid, Position};
use wow_data::GameObjectTemplateLifecycleStoreLikeCpp;
use wow_world_core::session::SharedCanonicalMapManager;

use super::actions::WorldScriptActionLikeCpp;
use super::executor::{
    apply_post_map_world_script_actions_like_cpp, flush_world_script_actions_on_map_like_cpp,
};
use super::registry::{WorldScriptRegistryLikeCpp, global_world_script_registry_like_cpp};
use super::types::{
    CreatureHookKindLikeCpp, CreatureScriptCtxLikeCpp, GameObjectHookKindLikeCpp,
    GameObjectScriptCtxLikeCpp, WorldScriptUnitSnapLikeCpp,
};

/// Tick summary returned by [`tick_world_scripts_on_maps_like_cpp`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WorldScriptTickSummaryLikeCpp {
    pub creatures_ticked: usize,
    pub gameobjects_ticked: usize,
    pub actions_executed: usize,
    pub actions_deferred: usize,
}

struct CreatureTickSnap {
    map_id: u16,
    instance_id: u32,
    script_name: String,
    unit: WorldScriptUnitSnapLikeCpp,
}

struct GameObjectTickSnap {
    map_id: u16,
    instance_id: u32,
    script_name: String,
    guid: ObjectGuid,
    entry: u32,
    position: Position,
    go_state: i8,
    loot_state: u8,
}

fn resolve_gameobject_script_name<'a>(
    go: &'a wow_entities::GameObject,
    go_templates: Option<&'a GameObjectTemplateLifecycleStoreLikeCpp>,
) -> &'a str {
    let entry = go.world().object().entry();
    if let Some(tpl) = go_templates.and_then(|store| store.get(entry))
        && !tpl.script_name.is_empty()
    {
        return tpl.script_name.as_str();
    }
    go.lifecycle_string_id()
}

fn collect_scripted_entities_for_tick(
    manager: &SharedCanonicalMapManager,
    registry: &WorldScriptRegistryLikeCpp,
    go_templates: Option<&GameObjectTemplateLifecycleStoreLikeCpp>,
) -> (Vec<CreatureTickSnap>, Vec<GameObjectTickSnap>) {
    let check_creatures = registry.has_any_creature_update_ai();
    let check_gos = registry.has_any_gameobject_update_ai();
    let mut creature_snaps = Vec::new();
    let mut go_snaps = Vec::new();
    let Ok(guard) = manager.lock() else {
        return (creature_snaps, go_snaps);
    };
    guard.do_for_all_maps(|mm| {
        let Ok(map_id) = u16::try_from(mm.map_id()) else {
            return;
        };
        let instance_id = mm.instance_id();
        let map = mm.map();
        let (creatures, gameobjects) = map.game_event_smart_ai_target_guids_like_cpp();
        if check_creatures {
            for guid in creatures {
                let Some(creature) = map.get_typed_creature(guid) else {
                    continue;
                };
                let script_name = creature.lifecycle_metadata().script_name.as_str();
                if !registry.has_creature_hook(script_name, CreatureHookKindLikeCpp::UpdateAi) {
                    continue;
                }
                creature_snaps.push(CreatureTickSnap {
                    map_id,
                    instance_id,
                    script_name: script_name.to_owned(),
                    unit: WorldScriptUnitSnapLikeCpp::from_creature_like_cpp(creature, map_id),
                });
            }
        }
        if check_gos {
            for guid in gameobjects {
                let Some(go) = map.get_typed_game_object(guid) else {
                    continue;
                };
                let script_name = resolve_gameobject_script_name(go, go_templates);
                if !registry.has_gameobject_hook(script_name, GameObjectHookKindLikeCpp::UpdateAi) {
                    continue;
                }
                go_snaps.push(GameObjectTickSnap {
                    map_id,
                    instance_id,
                    script_name: script_name.to_owned(),
                    guid,
                    entry: go.world().object().entry(),
                    position: go.world().position(),
                    go_state: go.data().state,
                    loot_state: go.loot_state() as u8,
                });
            }
        }
    });
    (creature_snaps, go_snaps)
}

/// Advance all scripted creatures and `GameObject`s across canonical maps using an
/// explicit `registry` and optional `GameObjectTemplateLifecycleStoreLikeCpp`.
pub fn tick_world_scripts_on_maps_with_registry_like_cpp(
    manager: &SharedCanonicalMapManager,
    diff_ms: u32,
    registry: &WorldScriptRegistryLikeCpp,
    go_templates: Option<&GameObjectTemplateLifecycleStoreLikeCpp>,
) -> WorldScriptTickSummaryLikeCpp {
    if !registry.has_any_creature_update_ai() && !registry.has_any_gameobject_update_ai() {
        return WorldScriptTickSummaryLikeCpp::default();
    }
    let (creature_snaps, go_snaps) =
        collect_scripted_entities_for_tick(manager, registry, go_templates);
    if creature_snaps.is_empty() && go_snaps.is_empty() {
        return WorldScriptTickSummaryLikeCpp::default();
    }
    let mut summary = WorldScriptTickSummaryLikeCpp::default();
    let mut pending_batches: Vec<(u16, u32, ObjectGuid, Vec<WorldScriptActionLikeCpp>)> =
        Vec::new();
    for snap in creature_snaps {
        let guid = snap.unit.guid;
        let mut ctx = CreatureScriptCtxLikeCpp::new(snap.unit);
        ctx.diff_ms = diff_ms;
        if registry.dispatch_creature_hook(
            &snap.script_name,
            CreatureHookKindLikeCpp::UpdateAi,
            &mut ctx,
        ) {
            summary.creatures_ticked += 1;
            if !ctx.actions.is_empty() {
                pending_batches.push((snap.map_id, snap.instance_id, guid, ctx.actions));
            }
        }
    }
    for snap in go_snaps {
        let mut ctx =
            GameObjectScriptCtxLikeCpp::new(snap.guid, snap.entry, snap.position, snap.map_id);
        ctx.go_state = snap.go_state;
        ctx.loot_state = snap.loot_state;
        ctx.diff_ms = diff_ms;
        if registry.dispatch_gameobject_hook(
            &snap.script_name,
            GameObjectHookKindLikeCpp::UpdateAi,
            &mut ctx,
        ) {
            summary.gameobjects_ticked += 1;
            if !ctx.actions.is_empty() {
                pending_batches.push((snap.map_id, snap.instance_id, snap.guid, ctx.actions));
            }
        }
    }
    if pending_batches.is_empty() {
        return summary;
    }
    let mut post_map_actions = Vec::new();
    if let Ok(mut guard) = manager.lock() {
        for (map_id, instance_id, source_guid, actions) in pending_batches {
            if let Some(managed) = guard.find_map_mut(u32::from(map_id), instance_id) {
                let flushed = flush_world_script_actions_on_map_like_cpp(
                    managed.map_mut(),
                    source_guid,
                    &actions,
                );
                summary.actions_executed += flushed.actions_executed;
                summary.actions_deferred += flushed.actions_deferred;
                post_map_actions.extend(flushed.deferred_actions);
            }
        }
    }
    let post_executed = apply_post_map_world_script_actions_like_cpp(&post_map_actions);
    summary.actions_executed += post_executed;
    summary.actions_deferred = summary.actions_deferred.saturating_sub(post_executed);
    summary
}

/// Advance all scripted creatures and `GameObject`s across canonical maps using
/// the process-wide [`global_world_script_registry_like_cpp`].
pub fn tick_world_scripts_on_maps_like_cpp(
    manager: &SharedCanonicalMapManager,
    diff_ms: u32,
) -> WorldScriptTickSummaryLikeCpp {
    tick_world_scripts_on_maps_with_registry_like_cpp(
        manager,
        diff_ms,
        global_world_script_registry_like_cpp(),
        None,
    )
}
