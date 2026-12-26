// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Registry and multimap dispatch engine for C++ `SpellScript` + `AuraScript`
//! bindings (`spell_script_names` -> Rust handlers).
//!
//! Supports all 4 C++ registration forms (`SpellScript`, `AuraScript`,
//! `SpellAndAuraPair`, and `WithArgs` / `SpellScriptLoader` parameterized scripts)
//! plus test-injectable local registries so tests never pollute global state.

use std::collections::HashMap;
use std::sync::OnceLock;

use wow_data::SpellScriptNamesStoreLikeCpp;

use super::context::{AuraScriptCtxLikeCpp, SpellScriptCtxLikeCpp};
use super::hooks::{
    AuraHookKindLikeCpp, AuraScriptHandlerLikeCpp, ScriptArgsLikeCpp, ScriptBindingLikeCpp,
    SpellHookKindLikeCpp, SpellScriptHandlerLikeCpp,
};

/// Registry mapping `spell_script_names.ScriptName` -> [`ScriptBindingLikeCpp`].
#[derive(Debug, Default)]
pub struct SpellScriptRegistryLikeCpp {
    bindings: HashMap<&'static str, ScriptBindingLikeCpp>,
}

impl SpellScriptRegistryLikeCpp {
    #[must_use]
    pub fn new() -> Self {
        Self {
            bindings: HashMap::new(),
        }
    }

    /// Register a `SpellScript`-only handler with no arguments.
    pub fn register_spell_script(
        &mut self,
        script_name: &'static str,
        handler: SpellScriptHandlerLikeCpp,
    ) {
        self.register_spell_script_with_args(script_name, handler, ScriptArgsLikeCpp::None);
    }

    /// Register a `SpellScript`-only handler with static [`ScriptArgsLikeCpp`]
    /// (`RegisterSpellScriptWithArgs` / `SpellScriptLoader`).
    pub fn register_spell_script_with_args(
        &mut self,
        script_name: &'static str,
        handler: SpellScriptHandlerLikeCpp,
        args: ScriptArgsLikeCpp,
    ) {
        self.bindings
            .insert(script_name, ScriptBindingLikeCpp::spell_only(handler, args));
    }

    /// Register an `AuraScript`-only handler with no arguments.
    pub fn register_aura_script(
        &mut self,
        script_name: &'static str,
        handler: AuraScriptHandlerLikeCpp,
    ) {
        self.register_aura_script_with_args(script_name, handler, ScriptArgsLikeCpp::None);
    }

    /// Register an `AuraScript`-only handler with static [`ScriptArgsLikeCpp`].
    pub fn register_aura_script_with_args(
        &mut self,
        script_name: &'static str,
        handler: AuraScriptHandlerLikeCpp,
        args: ScriptArgsLikeCpp,
    ) {
        self.bindings
            .insert(script_name, ScriptBindingLikeCpp::aura_only(handler, args));
    }

    /// Register a combined `SpellScript` + `AuraScript` pair under one `ScriptName`.
    pub fn register_spell_and_aura_script(
        &mut self,
        script_name: &'static str,
        spell: SpellScriptHandlerLikeCpp,
        aura: AuraScriptHandlerLikeCpp,
    ) {
        self.register_spell_and_aura_script_with_args(
            script_name,
            spell,
            aura,
            ScriptArgsLikeCpp::None,
        );
    }

    /// Register a combined `SpellScript` + `AuraScript` pair with static
    /// [`ScriptArgsLikeCpp`].
    pub fn register_spell_and_aura_script_with_args(
        &mut self,
        script_name: &'static str,
        spell: SpellScriptHandlerLikeCpp,
        aura: AuraScriptHandlerLikeCpp,
        args: ScriptArgsLikeCpp,
    ) {
        self.bindings.insert(
            script_name,
            ScriptBindingLikeCpp::spell_and_aura(spell, aura, args),
        );
    }

    #[must_use]
    pub fn get(&self, script_name: &str) -> Option<(&'static str, &ScriptBindingLikeCpp)> {
        self.bindings
            .get_key_value(script_name)
            .map(|(&name, binding)| (name, binding))
    }

    #[must_use]
    pub fn contains(&self, script_name: &str) -> bool {
        self.bindings.contains_key(script_name)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.bindings.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }

    /// Resolve all registered script bindings for `spell_id` in exact multimap
    /// order preserved by `SpellScriptNamesStoreLikeCpp`.
    #[must_use]
    pub fn resolve_bound_scripts<'a>(
        &'a self,
        store: Option<&SpellScriptNamesStoreLikeCpp>,
        spell_id: u32,
    ) -> Vec<(&'static str, &'a ScriptBindingLikeCpp)> {
        let Some(store) = store else {
            return Vec::new();
        };
        let names = store.script_names_for_spell_like_cpp(spell_id);
        if names.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(names.len());
        for name in names {
            if let Some(binding) = self.get(name.as_ref()) {
                out.push(binding);
            }
        }
        out
    }

    /// True iff `store` binds at least one `ScriptName` for `spell_id` whose
    /// registered entry carries a `SpellScript` handler.
    #[must_use]
    pub fn has_registered_spell_script(
        &self,
        store: Option<&SpellScriptNamesStoreLikeCpp>,
        spell_id: u32,
    ) -> bool {
        let Some(store) = store else {
            return false;
        };
        store
            .script_names_for_spell_like_cpp(spell_id)
            .iter()
            .any(|name| {
                self.bindings
                    .get(name.as_ref())
                    .is_some_and(ScriptBindingLikeCpp::has_spell)
            })
    }

    /// True iff `store` binds at least one `ScriptName` for `spell_id` whose
    /// registered entry carries an `AuraScript` handler.
    #[must_use]
    pub fn has_registered_aura_script(
        &self,
        store: Option<&SpellScriptNamesStoreLikeCpp>,
        spell_id: u32,
    ) -> bool {
        let Some(store) = store else {
            return false;
        };
        store
            .script_names_for_spell_like_cpp(spell_id)
            .iter()
            .any(|name| {
                self.bindings
                    .get(name.as_ref())
                    .is_some_and(ScriptBindingLikeCpp::has_aura)
            })
    }

    /// Fast O(1) short-circuit check before allocating any snapshot/context.
    #[must_use]
    pub fn has_spell_hook_for_spell(
        &self,
        store: Option<&SpellScriptNamesStoreLikeCpp>,
        spell_id: u32,
        hook: SpellHookKindLikeCpp,
    ) -> bool {
        let Some(store) = store else {
            return false;
        };
        store
            .script_names_for_spell_like_cpp(spell_id)
            .iter()
            .any(|name| {
                self.bindings
                    .get(name.as_ref())
                    .is_some_and(|binding| binding.handles_spell_hook(hook))
            })
    }

    /// Fast O(1) short-circuit check before allocating any snapshot/context.
    #[must_use]
    pub fn has_aura_hook_for_spell(
        &self,
        store: Option<&SpellScriptNamesStoreLikeCpp>,
        spell_id: u32,
        hook: AuraHookKindLikeCpp,
    ) -> bool {
        let Some(store) = store else {
            return false;
        };
        store
            .script_names_for_spell_like_cpp(spell_id)
            .iter()
            .any(|name| {
                self.bindings
                    .get(name.as_ref())
                    .is_some_and(|binding| binding.handles_aura_hook(hook))
            })
    }

    /// Invoke every registered `SpellScript` bound to `ctx.spell_id` whose bitmask
    /// includes `hook`, preserving exact `spell_script_names` multimap order.
    /// Returns the number of script handlers invoked.
    pub fn dispatch_spell_hook(
        &self,
        store: Option<&SpellScriptNamesStoreLikeCpp>,
        hook: SpellHookKindLikeCpp,
        ctx: &mut SpellScriptCtxLikeCpp<'_>,
    ) -> usize {
        let Some(store) = store else {
            return 0;
        };
        let names = store.script_names_for_spell_like_cpp(ctx.spell_id);
        if names.is_empty() {
            return 0;
        }
        let mut invoked = 0usize;
        for name in names {
            let Some(binding) = self.bindings.get(name.as_ref()) else {
                continue;
            };
            let Some(handler) = binding.spell else {
                continue;
            };
            if !handler.handles(hook) {
                continue;
            }
            ctx.args = binding.args;
            (handler.dispatch)(ctx, hook);
            invoked += 1;
            if hook == SpellHookKindLikeCpp::CheckCast && ctx.custom_cast_result.is_some() {
                break;
            }
        }
        invoked
    }

    /// Invoke every registered `AuraScript` bound to `ctx.spell_id` whose bitmask
    /// includes `hook`, preserving exact `spell_script_names` multimap order.
    /// Returns the number of script handlers invoked.
    pub fn dispatch_aura_hook(
        &self,
        store: Option<&SpellScriptNamesStoreLikeCpp>,
        hook: AuraHookKindLikeCpp,
        ctx: &mut AuraScriptCtxLikeCpp,
    ) -> usize {
        let Some(store) = store else {
            return 0;
        };
        let names = store.script_names_for_spell_like_cpp(ctx.spell_id);
        if names.is_empty() {
            return 0;
        }
        let mut invoked = 0usize;
        for name in names {
            let Some(binding) = self.bindings.get(name.as_ref()) else {
                continue;
            };
            let Some(handler) = binding.aura else {
                continue;
            };
            if !handler.handles(hook) {
                continue;
            }
            ctx.args = binding.args;
            (handler.dispatch)(ctx, hook);
            invoked += 1;
            if matches!(
                hook,
                AuraHookKindLikeCpp::DoCheckProc | AuraHookKindLikeCpp::DoCheckEffectProc
            ) && !ctx.allow_proc
            {
                break;
            }
        }
        invoked
    }
}

static GLOBAL_SPELL_SCRIPT_REGISTRY: OnceLock<SpellScriptRegistryLikeCpp> = OnceLock::new();

/// Process-wide singleton registry initialized once via
/// [`register_all_builtin_spell_scripts_like_cpp`].
#[must_use]
pub fn global_spell_script_registry_like_cpp() -> &'static SpellScriptRegistryLikeCpp {
    GLOBAL_SPELL_SCRIPT_REGISTRY.get_or_init(|| {
        let mut reg = SpellScriptRegistryLikeCpp::new();
        register_all_builtin_spell_scripts_like_cpp(&mut reg);
        reg
    })
}

/// Built-in registration entry point populated by Waves `P2.246`–`P2.256`
/// (one `family::register(reg);` call per spell-script family).
pub(crate) fn register_all_builtin_spell_scripts_like_cpp(reg: &mut SpellScriptRegistryLikeCpp) {
    super::classes::register(reg);
    super::quest::register(reg);
    super::pet::register(reg);
    super::generic::register(reg);
    super::item::register(reg);
    super::events::register(reg);
    super::zones::register(reg);
}
