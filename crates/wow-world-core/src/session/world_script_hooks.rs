// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Zero-edge process-wide function-pointer dispatch bridge for C++ non-spell
//! world scripts (`CreatureScript`, `GameObjectScript`, `AreaTriggerScript`,
//! `ConditionScript`, `ConversationScript`, `AchievementCriteriaScript`, and
//! `PlayerScript`).
//!
//! Mirrors `smart_ai_combat_hook.rs` so `wow-world-instances`,
//! `wow-world-application`, `wow-world`, and `wow-world-creature` can dispatch
//! world-script callbacks without adding crate edges or session state.

use std::sync::OnceLock;

use wow_core::ObjectGuid;

/// Structured outcome returned by a dispatched world-script hook.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WorldScriptHookOutcomeLikeCpp {
    /// `true` iff a registered script handler matched and executed.
    pub handled: bool,
    /// Boolean result for `ConditionCheck`, `AchievementCriteriaCheck`,
    /// `AreaTriggerOnTrigger`, or gossip handlers.
    pub verdict: bool,
    /// Optional `(npc_text_id, menu_id)` emitted by `SendGossipMenu`.
    pub send_gossip_menu: Option<(u32, u32)>,
    /// `true` iff the script requested closing the gossip menu.
    pub close_gossip: bool,
}

/// One cross-crate world-script event dispatched through the zero-edge hook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorldScriptEventLikeCpp {
    /// C++ `ConditionScript::OnConditionCheck`.
    ConditionCheck {
        script_name: String,
        source_guid: ObjectGuid,
        target_guid: Option<ObjectGuid>,
        map_id: u16,
        instance_id: u32,
        param0: u32,
        param1: u32,
        param2: u32,
    },
    /// C++ `AchievementCriteriaScript::OnCheck`.
    AchievementCriteriaCheck {
        script_name: String,
        player_guid: ObjectGuid,
        target_guid: Option<ObjectGuid>,
        criteria_id: u32,
        map_id: u16,
        instance_id: u32,
    },
    /// C++ `AreaTriggerScript::OnTrigger` / `OnExit`.
    AreaTriggerOnTrigger {
        script_name: String,
        trigger_id: u32,
        player_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
        entered: bool,
    },
    /// C++ `CreatureAI::OnGossipHello`.
    CreatureGossipHello {
        script_name: String,
        creature_guid: ObjectGuid,
        creature_entry: u32,
        player_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
    },
    /// C++ `CreatureAI::OnGossipSelect` / `OnGossipSelectCode`.
    CreatureGossipSelect {
        script_name: String,
        creature_guid: ObjectGuid,
        creature_entry: u32,
        player_guid: ObjectGuid,
        menu_id: u32,
        gossip_list_id: u32,
        action: u32,
        code: Option<String>,
        map_id: u16,
        instance_id: u32,
    },
    /// C++ `GameObjectAI::OnGossipHello`.
    GameObjectGossipHello {
        script_name: String,
        go_guid: ObjectGuid,
        go_entry: u32,
        player_guid: ObjectGuid,
        map_id: u16,
        instance_id: u32,
    },
    /// C++ `GameObjectAI::OnGossipSelect` / `OnGossipSelectCode`.
    GameObjectGossipSelect {
        script_name: String,
        go_guid: ObjectGuid,
        go_entry: u32,
        player_guid: ObjectGuid,
        menu_id: u32,
        gossip_list_id: u32,
        action: u32,
        code: Option<String>,
        map_id: u16,
        instance_id: u32,
    },
    /// C++ `PlayerScript` lifecycle / world callback (`hook_kind` matches
    /// `PlayerHookKindLikeCpp` discriminants `0..=9`).
    PlayerHook {
        script_name: String,
        hook_kind: u8,
        player_guid: ObjectGuid,
        other_guid: Option<ObjectGuid>,
        map_id: u16,
        instance_id: u32,
        param0: u32,
        param1: u32,
    },
}

/// Process-installed world-script dispatcher function pointer.
pub type WorldScriptDispatchHookLikeCpp =
    fn(&WorldScriptEventLikeCpp) -> WorldScriptHookOutcomeLikeCpp;

static WORLD_SCRIPT_DISPATCH_HOOK: OnceLock<WorldScriptDispatchHookLikeCpp> = OnceLock::new();

/// Install the process-wide world-script dispatcher once at startup.
pub fn register_world_script_dispatch_hook_like_cpp(hook: WorldScriptDispatchHookLikeCpp) {
    let _ = WORLD_SCRIPT_DISPATCH_HOOK.set(hook);
}

/// Returns `true` when a process-wide world-script dispatcher is installed.
#[must_use]
pub fn has_world_script_dispatch_hook_like_cpp() -> bool {
    WORLD_SCRIPT_DISPATCH_HOOK.get().is_some()
}

/// Dispatch one world-script event through an explicit hook (primarily for
/// deterministic unit tests without touching global `OnceLock` state).
#[must_use]
pub fn dispatch_world_script_with_hook_like_cpp(
    hook: Option<WorldScriptDispatchHookLikeCpp>,
    event: &WorldScriptEventLikeCpp,
) -> WorldScriptHookOutcomeLikeCpp {
    hook.map_or_else(WorldScriptHookOutcomeLikeCpp::default, |cb| cb(event))
}

/// Dispatch one world-script event through the process-wide hook, returning
/// `WorldScriptHookOutcomeLikeCpp::default()` (`handled = false`) when no hook
/// is registered. Caller MUST NOT hold `MapManager` locks across dispatch.
#[must_use]
pub fn dispatch_world_script_hook_like_cpp(
    event: &WorldScriptEventLikeCpp,
) -> WorldScriptHookOutcomeLikeCpp {
    dispatch_world_script_with_hook_like_cpp(WORLD_SCRIPT_DISPATCH_HOOK.get().copied(), event)
}
