// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Unified O(1) lookup and dispatch registry for all 7 non-spell C++ script
//! categories (`CreatureScript`, `GameObjectScript`, `AreaTriggerScript`,
//! `ConditionScript`, `ConversationScript`, `AchievementCriteriaScript`, and
//! `PlayerScript`).
//!
//! All lookup and dispatch paths short-circuit in O(1) when `script_name` is
//! empty or unregistered, guaranteeing zero overhead for `SmartAI` / unscripted
//! entities.

use std::collections::HashMap;
use std::sync::OnceLock;

pub use super::bridge::{
    dispatch_world_script_event_with_registry_like_cpp, install_world_script_dispatch_hook_like_cpp,
};
use super::types::{
    AchievementCriteriaCtxLikeCpp, AchievementCriteriaHandlerLikeCpp, AreaTriggerHookKindLikeCpp,
    AreaTriggerScriptCtxLikeCpp, AreaTriggerScriptHandlerLikeCpp, ConditionScriptCtxLikeCpp,
    ConditionScriptHandlerLikeCpp, ConversationWorldScriptCtxLikeCpp,
    ConversationWorldScriptHandlerLikeCpp, CreatureHookKindLikeCpp, CreatureScriptCtxLikeCpp,
    CreatureScriptHandlerLikeCpp, GameObjectHookKindLikeCpp, GameObjectScriptCtxLikeCpp,
    GameObjectScriptHandlerLikeCpp, PlayerHookKindLikeCpp, PlayerScriptCtxLikeCpp,
    PlayerScriptHandlerLikeCpp,
};

/// Diagnostic registration counts across all 7 non-spell script categories.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WorldScriptRegistryCountsLikeCpp {
    pub creatures: usize,
    pub gameobjects: usize,
    pub areatriggers: usize,
    pub conditions: usize,
    pub conversations: usize,
    pub achievement_criteria: usize,
    pub players: usize,
}

impl WorldScriptRegistryCountsLikeCpp {
    #[must_use]
    pub const fn total(self) -> usize {
        self.creatures
            + self.gameobjects
            + self.areatriggers
            + self.conditions
            + self.conversations
            + self.achievement_criteria
            + self.players
    }
}

/// Process-wide (or test-local) registry mapping `ScriptName` -> typed handler
/// across all 7 non-spell C++ script categories.
#[derive(Debug, Default)]
pub struct WorldScriptRegistryLikeCpp {
    creatures: HashMap<&'static str, CreatureScriptHandlerLikeCpp>,
    gameobjects: HashMap<&'static str, GameObjectScriptHandlerLikeCpp>,
    areatriggers: HashMap<&'static str, AreaTriggerScriptHandlerLikeCpp>,
    conditions: HashMap<&'static str, ConditionScriptHandlerLikeCpp>,
    conversations: HashMap<&'static str, ConversationWorldScriptHandlerLikeCpp>,
    achievement_criteria: HashMap<&'static str, AchievementCriteriaHandlerLikeCpp>,
    players: HashMap<&'static str, PlayerScriptHandlerLikeCpp>,
}

impl WorldScriptRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register_creature_script(
        &mut self,
        script_name: &'static str,
        handler: CreatureScriptHandlerLikeCpp,
    ) {
        self.creatures.insert(script_name, handler);
    }

    pub fn register_gameobject_script(
        &mut self,
        script_name: &'static str,
        handler: GameObjectScriptHandlerLikeCpp,
    ) {
        self.gameobjects.insert(script_name, handler);
    }

    pub fn register_areatrigger_script(
        &mut self,
        script_name: &'static str,
        handler: AreaTriggerScriptHandlerLikeCpp,
    ) {
        self.areatriggers.insert(script_name, handler);
    }

    pub fn register_condition_script(
        &mut self,
        script_name: &'static str,
        handler: ConditionScriptHandlerLikeCpp,
    ) {
        self.conditions.insert(script_name, handler);
    }

    pub fn register_conversation_script(
        &mut self,
        script_name: &'static str,
        handler: ConversationWorldScriptHandlerLikeCpp,
    ) {
        self.conversations.insert(script_name, handler);
    }

    pub fn register_achievement_criteria_script(
        &mut self,
        script_name: &'static str,
        handler: AchievementCriteriaHandlerLikeCpp,
    ) {
        self.achievement_criteria.insert(script_name, handler);
    }

    pub fn register_player_script(
        &mut self,
        script_name: &'static str,
        handler: PlayerScriptHandlerLikeCpp,
    ) {
        self.players.insert(script_name, handler);
    }

    #[must_use]
    pub fn counts(&self) -> WorldScriptRegistryCountsLikeCpp {
        WorldScriptRegistryCountsLikeCpp {
            creatures: self.creatures.len(),
            gameobjects: self.gameobjects.len(),
            areatriggers: self.areatriggers.len(),
            conditions: self.conditions.len(),
            conversations: self.conversations.len(),
            achievement_criteria: self.achievement_criteria.len(),
            players: self.players.len(),
        }
    }

    #[must_use]
    pub fn has_creature_script(&self, script_name: &str) -> bool {
        !script_name.is_empty() && self.creatures.contains_key(script_name)
    }

    #[must_use]
    pub fn has_creature_hook(&self, script_name: &str, hook: CreatureHookKindLikeCpp) -> bool {
        !script_name.is_empty()
            && self
                .creatures
                .get(script_name)
                .is_some_and(|h| h.handles(hook))
    }

    #[must_use]
    pub fn has_gameobject_script(&self, script_name: &str) -> bool {
        !script_name.is_empty() && self.gameobjects.contains_key(script_name)
    }

    #[must_use]
    pub fn has_gameobject_hook(&self, script_name: &str, hook: GameObjectHookKindLikeCpp) -> bool {
        !script_name.is_empty()
            && self
                .gameobjects
                .get(script_name)
                .is_some_and(|h| h.handles(hook))
    }

    #[must_use]
    pub fn has_areatrigger_script(&self, script_name: &str) -> bool {
        !script_name.is_empty() && self.areatriggers.contains_key(script_name)
    }

    #[must_use]
    pub fn has_areatrigger_hook(
        &self,
        script_name: &str,
        hook: AreaTriggerHookKindLikeCpp,
    ) -> bool {
        !script_name.is_empty()
            && self
                .areatriggers
                .get(script_name)
                .is_some_and(|h| h.handles(hook))
    }

    #[must_use]
    pub fn has_condition_script(&self, script_name: &str) -> bool {
        !script_name.is_empty() && self.conditions.contains_key(script_name)
    }

    #[must_use]
    pub fn has_conversation_script(&self, script_name: &str) -> bool {
        !script_name.is_empty() && self.conversations.contains_key(script_name)
    }

    #[must_use]
    pub fn has_achievement_criteria_script(&self, script_name: &str) -> bool {
        !script_name.is_empty() && self.achievement_criteria.contains_key(script_name)
    }

    #[must_use]
    pub fn has_player_script(&self, script_name: &str) -> bool {
        !script_name.is_empty() && self.players.contains_key(script_name)
    }

    #[must_use]
    pub fn has_player_hook(&self, script_name: &str, hook: PlayerHookKindLikeCpp) -> bool {
        !script_name.is_empty()
            && self
                .players
                .get(script_name)
                .is_some_and(|h| h.handles(hook))
    }

    #[must_use]
    pub fn has_any_creature_update_ai(&self) -> bool {
        self.creatures
            .values()
            .any(|h| h.handles(CreatureHookKindLikeCpp::UpdateAi))
    }

    #[must_use]
    pub fn has_any_gameobject_update_ai(&self) -> bool {
        self.gameobjects
            .values()
            .any(|h| h.handles(GameObjectHookKindLikeCpp::UpdateAi))
    }

    /// Invoke `script_name`'s `CreatureScript` handler for `hook` if registered
    /// and its bitmask includes `hook`. Returns `true` iff invoked.
    pub fn dispatch_creature_hook(
        &self,
        script_name: &str,
        hook: CreatureHookKindLikeCpp,
        ctx: &mut CreatureScriptCtxLikeCpp,
    ) -> bool {
        if script_name.is_empty() {
            return false;
        }
        let Some(&handler) = self.creatures.get(script_name) else {
            return false;
        };
        if !handler.handles(hook) {
            return false;
        }
        ctx.args = handler.args;
        (handler.dispatch)(ctx, hook);
        true
    }

    /// Invoke `script_name`'s `GameObjectScript` handler for `hook` if registered
    /// and its bitmask includes `hook`. Returns `true` iff invoked.
    pub fn dispatch_gameobject_hook(
        &self,
        script_name: &str,
        hook: GameObjectHookKindLikeCpp,
        ctx: &mut GameObjectScriptCtxLikeCpp,
    ) -> bool {
        if script_name.is_empty() {
            return false;
        }
        let Some(&handler) = self.gameobjects.get(script_name) else {
            return false;
        };
        if !handler.handles(hook) {
            return false;
        }
        ctx.args = handler.args;
        (handler.dispatch)(ctx, hook);
        true
    }

    /// Invoke `script_name`'s `AreaTriggerScript` / `AreaTriggerAI` handler for
    /// `hook` if registered and its bitmask includes `hook`. Returns `true` iff invoked.
    pub fn dispatch_areatrigger_hook(
        &self,
        script_name: &str,
        hook: AreaTriggerHookKindLikeCpp,
        ctx: &mut AreaTriggerScriptCtxLikeCpp,
    ) -> bool {
        if script_name.is_empty() {
            return false;
        }
        let Some(&handler) = self.areatriggers.get(script_name) else {
            return false;
        };
        if !handler.handles(hook) {
            return false;
        }
        ctx.args = handler.args;
        (handler.dispatch)(ctx, hook);
        true
    }

    /// Evaluate a registered `ConditionScript` (`None` when unregistered).
    pub fn dispatch_condition(
        &self,
        script_name: &str,
        ctx: &mut ConditionScriptCtxLikeCpp,
    ) -> Option<bool> {
        if script_name.is_empty() {
            return None;
        }
        let &handler = self.conditions.get(script_name)?;
        ctx.args = handler.args;
        let passed = (handler.dispatch)(ctx);
        ctx.result = passed;
        Some(passed)
    }

    /// Invoke a registered `ConversationScript` handler. Returns `true` iff invoked.
    pub fn dispatch_conversation(
        &self,
        script_name: &str,
        ctx: &mut ConversationWorldScriptCtxLikeCpp,
    ) -> bool {
        if script_name.is_empty() {
            return false;
        }
        let Some(&handler) = self.conversations.get(script_name) else {
            return false;
        };
        ctx.args = handler.args;
        (handler.dispatch)(ctx);
        true
    }

    /// Evaluate a registered `AchievementCriteriaScript` (`None` when unregistered).
    pub fn dispatch_achievement_criteria(
        &self,
        script_name: &str,
        ctx: &mut AchievementCriteriaCtxLikeCpp,
    ) -> Option<bool> {
        if script_name.is_empty() {
            return None;
        }
        let &handler = self.achievement_criteria.get(script_name)?;
        ctx.args = handler.args;
        let passed = (handler.dispatch)(ctx);
        ctx.result = passed;
        Some(passed)
    }

    /// Invoke one named `PlayerScript` handler for `hook`. Returns `true` iff invoked.
    pub fn dispatch_player_hook(
        &self,
        script_name: &str,
        hook: PlayerHookKindLikeCpp,
        ctx: &mut PlayerScriptCtxLikeCpp,
    ) -> bool {
        if script_name.is_empty() {
            return false;
        }
        let Some(&handler) = self.players.get(script_name) else {
            return false;
        };
        if !handler.handles(hook) {
            return false;
        }
        ctx.args = handler.args;
        (handler.dispatch)(ctx, hook);
        true
    }

    /// Invoke every registered `PlayerScript` handling `hook` in deterministic
    /// script-name order (`ScriptMgr::OnPlayer*`). Returns count invoked.
    pub fn dispatch_all_player_hooks(
        &self,
        hook: PlayerHookKindLikeCpp,
        ctx: &mut PlayerScriptCtxLikeCpp,
    ) -> usize {
        if self.players.is_empty() {
            return 0;
        }
        let mut matching: Vec<(&'static str, PlayerScriptHandlerLikeCpp)> = self
            .players
            .iter()
            .filter(|(_, handler)| handler.handles(hook))
            .map(|(&name, &handler)| (name, handler))
            .collect();
        matching.sort_unstable_by_key(|&(name, _)| name);
        for (_, handler) in &matching {
            ctx.args = handler.args;
            (handler.dispatch)(ctx, hook);
        }
        matching.len()
    }
}

static GLOBAL_WORLD_SCRIPT_REGISTRY: OnceLock<WorldScriptRegistryLikeCpp> = OnceLock::new();

/// Access the process-wide [`WorldScriptRegistryLikeCpp`] initialized once via
/// [`register_all_builtin_world_scripts_like_cpp`].
#[must_use]
pub fn global_world_script_registry_like_cpp() -> &'static WorldScriptRegistryLikeCpp {
    GLOBAL_WORLD_SCRIPT_REGISTRY.get_or_init(|| {
        let mut reg = WorldScriptRegistryLikeCpp::new();
        register_all_builtin_world_scripts_like_cpp(&mut reg);
        reg
    })
}

/// Built-in world-script registration entry point populated across Track B2/B3.
pub fn register_all_builtin_world_scripts_like_cpp(reg: &mut WorldScriptRegistryLikeCpp) {
    super::spell_areatriggers::register(reg);
    super::events::register(reg);
    super::zones::register(reg);
}
