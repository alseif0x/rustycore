// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zero-edge cross-crate dispatch adapter connecting
//! `wow_world_core::session::WorldScriptEventLikeCpp` to
//! [`WorldScriptRegistryLikeCpp`] without holding session or map locks.

use wow_core::{ObjectGuid, Position};
use wow_world_core::session::{
    WorldScriptEventLikeCpp, WorldScriptHookOutcomeLikeCpp,
    register_world_script_dispatch_hook_like_cpp,
};

use super::actions::WorldScriptActionLikeCpp;
use super::registry::{WorldScriptRegistryLikeCpp, global_world_script_registry_like_cpp};
use super::types::{
    AchievementCriteriaCtxLikeCpp, AreaTriggerHookKindLikeCpp, AreaTriggerScriptCtxLikeCpp,
    ConditionScriptCtxLikeCpp, CreatureHookKindLikeCpp, CreatureScriptCtxLikeCpp,
    GameObjectHookKindLikeCpp, GameObjectScriptCtxLikeCpp, PlayerHookKindLikeCpp,
    PlayerScriptCtxLikeCpp, WorldScriptUnitSnapLikeCpp,
};

fn gossip_outcome_from_actions(
    invoked: bool,
    handled: bool,
    menu_id: u32,
    actions: &[WorldScriptActionLikeCpp],
) -> WorldScriptHookOutcomeLikeCpp {
    let mut outcome = WorldScriptHookOutcomeLikeCpp {
        handled: invoked,
        verdict: handled,
        send_gossip_menu: None,
        close_gossip: false,
    };
    for action in actions {
        match action {
            WorldScriptActionLikeCpp::SendGossipMenu { text_id, .. } => {
                outcome.send_gossip_menu = Some((*text_id, menu_id));
            }
            WorldScriptActionLikeCpp::CloseGossipMenu { .. } => {
                outcome.close_gossip = true;
            }
            _ => {}
        }
    }
    outcome
}

fn verdict_outcome(result: Option<bool>) -> WorldScriptHookOutcomeLikeCpp {
    result.map_or_else(WorldScriptHookOutcomeLikeCpp::default, |verdict| {
        WorldScriptHookOutcomeLikeCpp {
            handled: true,
            verdict,
            ..WorldScriptHookOutcomeLikeCpp::default()
        }
    })
}

fn dispatch_creature_gossip_bridge(
    registry: &WorldScriptRegistryLikeCpp,
    script_name: &str,
    creature_guid: ObjectGuid,
    creature_entry: u32,
    player_guid: ObjectGuid,
    map_id: u16,
    select: Option<(u32, u32, u32, Option<&str>)>,
) -> WorldScriptHookOutcomeLikeCpp {
    let mut snap = WorldScriptUnitSnapLikeCpp::minimal_like_cpp(creature_guid, map_id);
    snap.entry = creature_entry;
    let mut ctx = CreatureScriptCtxLikeCpp::new(snap);
    ctx.actor = Some(WorldScriptUnitSnapLikeCpp::minimal_like_cpp(
        player_guid,
        map_id,
    ));
    let (hook, menu_id) = if let Some((menu_id, list_id, action, code)) = select {
        ctx.menu_id = menu_id;
        ctx.gossip_list_id = list_id;
        ctx.gossip_action = action;
        ctx.gossip_code = code.map(str::to_owned);
        (CreatureHookKindLikeCpp::GossipSelect, menu_id)
    } else {
        (CreatureHookKindLikeCpp::GossipHello, 0)
    };
    let invoked = registry.dispatch_creature_hook(script_name, hook, &mut ctx);
    gossip_outcome_from_actions(invoked, ctx.handled, menu_id, &ctx.actions)
}

fn dispatch_go_gossip_bridge(
    registry: &WorldScriptRegistryLikeCpp,
    script_name: &str,
    go_guid: ObjectGuid,
    go_entry: u32,
    player_guid: ObjectGuid,
    map_id: u16,
    select: Option<(u32, u32, u32, Option<&str>)>,
) -> WorldScriptHookOutcomeLikeCpp {
    let mut ctx = GameObjectScriptCtxLikeCpp::new(go_guid, go_entry, Position::ZERO, map_id);
    ctx.actor = Some(WorldScriptUnitSnapLikeCpp::minimal_like_cpp(
        player_guid,
        map_id,
    ));
    let (hook, menu_id) = if let Some((menu_id, list_id, action, code)) = select {
        ctx.menu_id = menu_id;
        ctx.gossip_list_id = list_id;
        ctx.gossip_action = action;
        ctx.gossip_code = code.map(str::to_owned);
        (GameObjectHookKindLikeCpp::OnGossipSelect, menu_id)
    } else {
        (GameObjectHookKindLikeCpp::OnGossipHello, 0)
    };
    let invoked = registry.dispatch_gameobject_hook(script_name, hook, &mut ctx);
    gossip_outcome_from_actions(invoked, ctx.handled, menu_id, &ctx.actions)
}

#[allow(clippy::too_many_arguments)]
fn dispatch_player_bridge_event(
    registry: &WorldScriptRegistryLikeCpp,
    script_name: &str,
    hook_kind: u8,
    player_guid: ObjectGuid,
    other_guid: Option<ObjectGuid>,
    map_id: u16,
    param0: u32,
    param1: u32,
) -> WorldScriptHookOutcomeLikeCpp {
    let Some(hook) = PlayerHookKindLikeCpp::from_u8(hook_kind) else {
        return WorldScriptHookOutcomeLikeCpp::default();
    };
    let mut ctx = PlayerScriptCtxLikeCpp::new(WorldScriptUnitSnapLikeCpp::minimal_like_cpp(
        player_guid,
        map_id,
    ));
    ctx.other = other_guid.map(|g| WorldScriptUnitSnapLikeCpp::minimal_like_cpp(g, map_id));
    match hook {
        PlayerHookKindLikeCpp::OnUpdateZone => {
            ctx.zone_id = param0;
            ctx.area_id = param1;
        }
        PlayerHookKindLikeCpp::OnUpdateArea => ctx.area_id = param0,
        PlayerHookKindLikeCpp::OnQuestStatusChange => {
            ctx.quest_id = param0;
            ctx.quest_status = param1 as u8;
        }
        PlayerHookKindLikeCpp::OnSpellCast => ctx.spell_id = param0,
        PlayerHookKindLikeCpp::OnMovieComplete => ctx.movie_id = param0,
        PlayerHookKindLikeCpp::OnMapChanged => {
            ctx.old_map_id = param0 as u16;
            ctx.new_map_id = map_id;
        }
        _ => {}
    }
    let invoked = if script_name.is_empty() {
        registry.dispatch_all_player_hooks(hook, &mut ctx) > 0
    } else {
        registry.dispatch_player_hook(script_name, hook, &mut ctx)
    };
    WorldScriptHookOutcomeLikeCpp {
        handled: invoked,
        verdict: invoked,
        ..WorldScriptHookOutcomeLikeCpp::default()
    }
}

fn dispatch_areatrigger_bridge(
    registry: &WorldScriptRegistryLikeCpp,
    script_name: &str,
    trigger_id: u32,
    player_guid: ObjectGuid,
    map_id: u16,
    entered: bool,
) -> WorldScriptHookOutcomeLikeCpp {
    let mut ctx = AreaTriggerScriptCtxLikeCpp {
        trigger_id,
        map_id,
        unit: Some(WorldScriptUnitSnapLikeCpp::minimal_like_cpp(
            player_guid,
            map_id,
        )),
        entered,
        damage_multiplier: 1.0,
        ..AreaTriggerScriptCtxLikeCpp::default()
    };
    let invoked = registry.dispatch_areatrigger_hook(
        script_name,
        AreaTriggerHookKindLikeCpp::OnTrigger,
        &mut ctx,
    );
    WorldScriptHookOutcomeLikeCpp {
        handled: invoked,
        verdict: ctx.handled,
        ..WorldScriptHookOutcomeLikeCpp::default()
    }
}

fn dispatch_non_gossip_bridge(
    registry: &WorldScriptRegistryLikeCpp,
    event: &WorldScriptEventLikeCpp,
) -> Option<WorldScriptHookOutcomeLikeCpp> {
    match event {
        WorldScriptEventLikeCpp::ConditionCheck {
            script_name,
            source_guid,
            target_guid,
            map_id,
            instance_id,
            param0,
            param1,
            param2,
        } => {
            let mut ctx = ConditionScriptCtxLikeCpp {
                source: WorldScriptUnitSnapLikeCpp::minimal_like_cpp(*source_guid, *map_id),
                target: target_guid
                    .map(|g| WorldScriptUnitSnapLikeCpp::minimal_like_cpp(g, *map_id)),
                map_id: *map_id,
                instance_id: *instance_id,
                param0: *param0,
                param1: *param1,
                param2: *param2,
                ..ConditionScriptCtxLikeCpp::default()
            };
            Some(verdict_outcome(
                registry.dispatch_condition(script_name, &mut ctx),
            ))
        }
        WorldScriptEventLikeCpp::AchievementCriteriaCheck {
            script_name,
            player_guid,
            target_guid,
            criteria_id,
            map_id,
            instance_id,
        } => {
            let mut ctx = AchievementCriteriaCtxLikeCpp {
                player: WorldScriptUnitSnapLikeCpp::minimal_like_cpp(*player_guid, *map_id),
                target: target_guid
                    .map(|g| WorldScriptUnitSnapLikeCpp::minimal_like_cpp(g, *map_id)),
                criteria_id: *criteria_id,
                map_id: *map_id,
                instance_id: *instance_id,
                ..AchievementCriteriaCtxLikeCpp::default()
            };
            Some(verdict_outcome(
                registry.dispatch_achievement_criteria(script_name, &mut ctx),
            ))
        }
        WorldScriptEventLikeCpp::AreaTriggerOnTrigger {
            script_name,
            trigger_id,
            player_guid,
            map_id,
            entered,
            ..
        } => Some(dispatch_areatrigger_bridge(
            registry,
            script_name,
            *trigger_id,
            *player_guid,
            *map_id,
            *entered,
        )),
        WorldScriptEventLikeCpp::PlayerHook {
            script_name,
            hook_kind,
            player_guid,
            other_guid,
            map_id,
            param0,
            param1,
            ..
        } => Some(dispatch_player_bridge_event(
            registry,
            script_name,
            *hook_kind,
            *player_guid,
            *other_guid,
            *map_id,
            *param0,
            *param1,
        )),
        _ => None,
    }
}

/// Dispatch one cross-crate [`WorldScriptEventLikeCpp`] against `registry`
/// without holding session or map locks.
#[must_use]
pub fn dispatch_world_script_event_with_registry_like_cpp(
    registry: &WorldScriptRegistryLikeCpp,
    event: &WorldScriptEventLikeCpp,
) -> WorldScriptHookOutcomeLikeCpp {
    if let Some(outcome) = dispatch_non_gossip_bridge(registry, event) {
        return outcome;
    }
    match event {
        WorldScriptEventLikeCpp::CreatureGossipHello {
            script_name,
            creature_guid,
            creature_entry,
            player_guid,
            map_id,
            ..
        } => dispatch_creature_gossip_bridge(
            registry,
            script_name,
            *creature_guid,
            *creature_entry,
            *player_guid,
            *map_id,
            None,
        ),
        WorldScriptEventLikeCpp::CreatureGossipSelect {
            script_name,
            creature_guid,
            creature_entry,
            player_guid,
            menu_id,
            gossip_list_id,
            action,
            code,
            map_id,
            ..
        } => dispatch_creature_gossip_bridge(
            registry,
            script_name,
            *creature_guid,
            *creature_entry,
            *player_guid,
            *map_id,
            Some((*menu_id, *gossip_list_id, *action, code.as_deref())),
        ),
        WorldScriptEventLikeCpp::GameObjectGossipHello {
            script_name,
            go_guid,
            go_entry,
            player_guid,
            map_id,
            ..
        } => dispatch_go_gossip_bridge(
            registry,
            script_name,
            *go_guid,
            *go_entry,
            *player_guid,
            *map_id,
            None,
        ),
        WorldScriptEventLikeCpp::GameObjectGossipSelect {
            script_name,
            go_guid,
            go_entry,
            player_guid,
            menu_id,
            gossip_list_id,
            action,
            code,
            map_id,
            ..
        } => dispatch_go_gossip_bridge(
            registry,
            script_name,
            *go_guid,
            *go_entry,
            *player_guid,
            *map_id,
            Some((*menu_id, *gossip_list_id, *action, code.as_deref())),
        ),
        _ => WorldScriptHookOutcomeLikeCpp::default(),
    }
}

fn global_world_script_bridge_fn(event: &WorldScriptEventLikeCpp) -> WorldScriptHookOutcomeLikeCpp {
    dispatch_world_script_event_with_registry_like_cpp(
        global_world_script_registry_like_cpp(),
        event,
    )
}

/// Install the process-wide `wow-world-core` world-script dispatch bridge once
/// at server bootstrap.
pub fn install_world_script_dispatch_hook_like_cpp() {
    register_world_script_dispatch_hook_like_cpp(global_world_script_bridge_fn);
}
