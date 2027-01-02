// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wasmtime WebAssembly Component Model (WIT) executor (`rustycore:module@0.1.0`, `#99`).
//!
//! Runs WIT-conforming Wasm Components alongside Core Wasm ABI v1 guests under
//! the exact same sandbox guarantees:
//! - Strict Component Model import allowlist (`rustycore:module/host@0.1.0` only;
//!   WASI and unknown imports are rejected before instantiation).
//! - Deterministic per-call fuel budget, linear memory `StoreLimits`, action count
//!   limit, and UTF-8 message byte limit.
//! - Shared canonical [`ModuleRuntimeHost`] state namespace (`ExecutorKind::Wasm`).

use std::sync::Arc;

use tracing::warn;
use wasmtime::component::{Component, Linker as ComponentLinker, types::ComponentItem};
use wasmtime::{Config, Engine, Store, StoreContextMut, StoreLimits, StoreLimitsBuilder};
use wow_module_api::{
    ChatDecision, ChatMessageSnapshot, ChatModule, ExecutorKind, ModuleDescriptor, ModuleHooks,
    ModuleId, ModuleRegistrationError, ModuleRegistry, ModuleRuntimeHost, PlayerLoginModule,
    PlayerLoginSnapshot, ScopedEffects, StateKey, StateScope, StateValue, XpGainSnapshot,
    XpPolicyContribution, XpPolicyModule,
};

use crate::abi::{
    CORE_WASM_ABI_VERSION, WasmCapabilities, decode_xp_contribution, encode_chat_kind,
    encode_xp_source, validate_guest_self_message,
};
use crate::{WasmExecutionLimits, WasmModuleError};

/// Canonical WIT host interface name permitted for Wasm Component guests.
pub const WIT_HOST_INTERFACE: &str = "rustycore:module/host@0.1.0";

/// Allowed host function names inside [`WIT_HOST_INTERFACE`].
pub const WIT_ALLOWED_HOST_FUNCTIONS: &[&str] =
    &["emit-self-message", "state-get-u64", "state-set-u64"];

/// Binary Wasm component magic prefix (`\0asm` + version `0x000d` + layer `0x0001`).
const WASM_COMPONENT_BINARY_HEADER: [u8; 8] = [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00];

/// Whether `bytes` is a Wasm Component (binary component header or WAT `(component ...)`).
#[must_use]
pub fn is_wasm_component_bytes(bytes: &[u8]) -> bool {
    if bytes.starts_with(&WASM_COMPONENT_BINARY_HEADER) {
        return true;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with(";;") {
            continue;
        }
        return trimmed.starts_with("(component");
    }
    false
}

struct ComponentInvocationState {
    module_id: ModuleId,
    runtime: Arc<ModuleRuntimeHost>,
    character_guid: u64,
    limits: WasmExecutionLimits,
    store_limits: StoreLimits,
    actions_used: usize,
    pending_messages: Vec<String>,
}

impl ComponentInvocationState {
    fn new(
        module_id: ModuleId,
        runtime: Arc<ModuleRuntimeHost>,
        character_guid: u64,
        limits: WasmExecutionLimits,
    ) -> Self {
        let store_limits = StoreLimitsBuilder::new()
            .memory_size(limits.max_memory_bytes)
            .build();
        Self {
            module_id,
            runtime,
            character_guid,
            limits,
            store_limits,
            actions_used: 0,
            pending_messages: Vec::new(),
        }
    }

    fn consume_action(&mut self) -> bool {
        if self.actions_used >= self.limits.max_actions_per_call {
            return false;
        }
        self.actions_used += 1;
        true
    }
}

fn build_component_engine() -> Result<Engine, WasmModuleError> {
    let mut config = Config::new();
    config.consume_fuel(true);
    config.wasm_component_model(true);
    Engine::new(&config).map_err(|e| WasmModuleError::Compile(e.to_string()))
}

fn validate_component_imports(
    engine: &Engine,
    component: &Component,
) -> Result<(), WasmModuleError> {
    let ty = component.component_type();
    for (import_name, item) in ty.imports(engine) {
        if import_name != WIT_HOST_INTERFACE {
            return Err(WasmModuleError::UnauthorizedImport {
                module: import_name.to_owned(),
                name: "*".to_owned(),
            });
        }
        match item.ty {
            ComponentItem::ComponentInstance(inst) => {
                for (fn_name, _) in inst.exports(engine) {
                    if !WIT_ALLOWED_HOST_FUNCTIONS.contains(&fn_name) {
                        return Err(WasmModuleError::UnauthorizedImport {
                            module: import_name.to_owned(),
                            name: fn_name.to_owned(),
                        });
                    }
                }
            }
            _ => {
                return Err(WasmModuleError::UnauthorizedImport {
                    module: import_name.to_owned(),
                    name: "non-instance-import".to_owned(),
                });
            }
        }
    }
    Ok(())
}

fn build_component_linker(
    engine: &Engine,
) -> Result<ComponentLinker<ComponentInvocationState>, WasmModuleError> {
    let mut linker = ComponentLinker::new(engine);
    let mut host = linker
        .instance(WIT_HOST_INTERFACE)
        .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

    host.func_wrap(
        "emit-self-message",
        |mut store: StoreContextMut<'_, ComponentInvocationState>,
         (message,): (String,)|
         -> wasmtime::Result<(i32,)> {
            let state = store.data_mut();
            if !state.consume_action() {
                return Ok((-2,));
            }
            if let Err(code) = validate_guest_self_message(&message, state.limits.max_message_bytes)
            {
                return Ok((code,));
            }
            state.pending_messages.push(message);
            Ok((0,))
        },
    )
    .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

    host.func_wrap(
        "state-get-u64",
        |store: StoreContextMut<'_, ComponentInvocationState>,
         (key_str,): (String,)|
         -> wasmtime::Result<(Option<u64>,)> {
            let Ok(key) = StateKey::new(&key_str) else {
                return Ok((None,));
            };
            let state = store.data();
            let scope = StateScope::Character(state.character_guid);
            let value = match state.runtime.get_state(&state.module_id, &scope, &key) {
                Ok(Some(StateValue::U64(v))) => Some(v),
                _ => None,
            };
            Ok((value,))
        },
    )
    .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

    host.func_wrap(
        "state-set-u64",
        |mut store: StoreContextMut<'_, ComponentInvocationState>,
         (key_str, value): (String, u64)|
         -> wasmtime::Result<(i32,)> {
            let state = store.data_mut();
            if !state.consume_action() {
                return Ok((-2,));
            }
            let Ok(key) = StateKey::new(&key_str) else {
                return Ok((-1,));
            };
            let scope = StateScope::Character(state.character_guid);
            let module_id = state.module_id.clone();
            let rc = match state
                .runtime
                .set_state(&module_id, scope, key, StateValue::U64(value))
            {
                Ok(()) => 0,
                Err(_) => -5,
            };
            Ok((rc,))
        },
    )
    .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

    Ok(linker)
}

/// Verified, compiled WIT Component Model module ready to register or hot-swap
/// into [`ModuleRegistry`].
pub struct WasmComponentLoadedModule {
    descriptor: ModuleDescriptor,
    capabilities: WasmCapabilities,
    adapter: Arc<WasmComponentAdapter>,
}

struct WasmComponentAdapter {
    module_id: ModuleId,
    engine: Engine,
    component: Component,
    linker: ComponentLinker<ComponentInvocationState>,
    runtime: Arc<ModuleRuntimeHost>,
    limits: WasmExecutionLimits,
    capabilities: WasmCapabilities,
}

impl WasmComponentAdapter {
    fn instantiate_store(
        &self,
        character_guid: u64,
    ) -> Result<
        (
            Store<ComponentInvocationState>,
            wasmtime::component::Instance,
        ),
        String,
    > {
        let mut store = Store::new(
            &self.engine,
            ComponentInvocationState::new(
                self.module_id.clone(),
                Arc::clone(&self.runtime),
                character_guid,
                self.limits,
            ),
        );
        store.limiter(|state| &mut state.store_limits);
        store
            .set_fuel(self.limits.fuel_per_call)
            .map_err(|e| e.to_string())?;
        let instance = self
            .linker
            .instantiate(&mut store, &self.component)
            .map_err(|e| e.to_string())?;
        Ok((store, instance))
    }
}

impl XpPolicyModule for WasmComponentAdapter {
    fn is_exclusive_xp_policy(&self) -> bool {
        self.capabilities.xp_exclusive()
    }

    fn on_xp_gain(&self, snapshot: &XpGainSnapshot) -> XpPolicyContribution {
        let (mut store, instance) = self
            .instantiate_store(snapshot.player_guid.counter() as u64)
            .unwrap_or_else(|err| panic!("wit component xp.policy instantiation failed: {err}"));
        let func = instance
            .get_typed_func::<(u64, u8, u32, u32), (i64,)>(&mut store, "on-xp-gain")
            .unwrap_or_else(|err| panic!("wit component missing on-xp-gain: {err}"));
        let (encoded,) = func
            .call(
                &mut store,
                (
                    snapshot.player_guid.counter() as u64,
                    snapshot.level,
                    snapshot.base_xp,
                    encode_xp_source(snapshot.source) as u32,
                ),
            )
            .unwrap_or_else(|err| panic!("wit component xp.policy trap: {err}"));
        decode_xp_contribution(encoded).unwrap_or_else(|| {
            warn!(
                module = %self.module_id,
                encoded,
                "wit component xp.policy returned invalid contribution tag; failing closed to Pass"
            );
            XpPolicyContribution::Pass
        })
    }
}

impl PlayerLoginModule for WasmComponentAdapter {
    fn on_player_login(&self, snapshot: &PlayerLoginSnapshot, effects: &mut ScopedEffects<'_>) {
        let (mut store, instance) = self
            .instantiate_store(snapshot.guid.counter() as u64)
            .unwrap_or_else(|err| panic!("wit component player.login instantiation failed: {err}"));
        let func = instance
            .get_typed_func::<(u64, u8, u32, bool), (i32,)>(&mut store, "on-player-login")
            .unwrap_or_else(|err| panic!("wit component missing on-player-login: {err}"));
        let (rc,) = func
            .call(
                &mut store,
                (
                    snapshot.guid.counter() as u64,
                    snapshot.level,
                    u32::from(snapshot.map_id),
                    snapshot.first_login,
                ),
            )
            .unwrap_or_else(|err| panic!("wit component player.login trap: {err}"));
        if rc != 0 {
            panic!("wit component player.login returned non-zero error code {rc}");
        }
        for message in &store.data().pending_messages {
            effects.send_system_message_self(message.clone());
        }
    }
}

impl ChatModule for WasmComponentAdapter {
    fn on_chat_message(&self, snapshot: &ChatMessageSnapshot) -> ChatDecision {
        let (mut store, instance) = self
            .instantiate_store(snapshot.guid.counter() as u64)
            .unwrap_or_else(|err| panic!("wit component chat.message instantiation failed: {err}"));
        let func = instance
            .get_typed_func::<(u64, u32, u32), (i32,)>(&mut store, "on-chat-message")
            .unwrap_or_else(|err| panic!("wit component missing on-chat-message: {err}"));
        let (verdict,) = func
            .call(
                &mut store,
                (
                    snapshot.guid.counter() as u64,
                    encode_chat_kind(snapshot.kind) as u32,
                    snapshot.text.len() as u32,
                ),
            )
            .unwrap_or_else(|err| panic!("wit component chat.message trap: {err}"));
        match verdict {
            0 => ChatDecision::Allow,
            1 => ChatDecision::Deny,
            other => panic!("wit component chat.message returned invalid verdict {other}"),
        }
    }
}

impl WasmComponentLoadedModule {
    /// Compile, sandbox-validate, and probe a WIT Wasm Component (binary `.wasm` or WAT `(component ...)`).
    pub fn load(
        descriptor: ModuleDescriptor,
        component_bytes: &[u8],
        runtime: Arc<ModuleRuntimeHost>,
        limits: WasmExecutionLimits,
    ) -> Result<Self, WasmModuleError> {
        let engine = build_component_engine()?;
        let component = Component::new(&engine, component_bytes)
            .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

        // 1. Strict Component Model import allowlist.
        validate_component_imports(&engine, &component)?;

        let linker = build_component_linker(&engine)?;
        let probe_adapter = WasmComponentAdapter {
            module_id: descriptor.id.clone(),
            engine,
            component,
            linker,
            runtime,
            limits,
            capabilities: WasmCapabilities::from_raw(1).expect("const valid"),
        };

        // 2. Instantiate under fuel + memory limits and probe ABI version + capabilities.
        let (mut store, instance) = probe_adapter
            .instantiate_store(0)
            .map_err(WasmModuleError::InitTrap)?;

        let abi_fn = instance
            .get_typed_func::<(), (u32,)>(&mut store, "abi-version")
            .map_err(|_| WasmModuleError::MissingExport("abi-version"))?;
        let (actual_abi,) = abi_fn
            .call(&mut store, ())
            .map_err(|e| WasmModuleError::InitTrap(e.to_string()))?;
        if actual_abi != CORE_WASM_ABI_VERSION as u32 {
            return Err(WasmModuleError::UnsupportedAbiVersion {
                expected: CORE_WASM_ABI_VERSION,
                actual: actual_abi as i32,
            });
        }

        let cap_fn = instance
            .get_typed_func::<(), (u32,)>(&mut store, "capabilities")
            .map_err(|_| WasmModuleError::MissingExport("capabilities"))?;
        let (raw_caps,) = cap_fn
            .call(&mut store, ())
            .map_err(|e| WasmModuleError::InitTrap(e.to_string()))?;
        let capabilities = WasmCapabilities::from_raw(raw_caps as i32)
            .map_err(WasmModuleError::InvalidCapabilities)?;

        // 3. Verify every declared capability has its exact typed WIT export.
        if capabilities.xp_policy()
            && instance
                .get_typed_func::<(u64, u8, u32, u32), (i64,)>(&mut store, "on-xp-gain")
                .is_err()
        {
            return Err(WasmModuleError::MissingExport("on-xp-gain"));
        }
        if capabilities.player_login()
            && instance
                .get_typed_func::<(u64, u8, u32, bool), (i32,)>(&mut store, "on-player-login")
                .is_err()
        {
            return Err(WasmModuleError::MissingExport("on-player-login"));
        }
        if capabilities.chat_decision()
            && instance
                .get_typed_func::<(u64, u32, u32), (i32,)>(&mut store, "on-chat-message")
                .is_err()
        {
            return Err(WasmModuleError::MissingExport("on-chat-message"));
        }

        let adapter = Arc::new(WasmComponentAdapter {
            capabilities,
            ..probe_adapter
        });
        Ok(Self {
            descriptor,
            capabilities,
            adapter,
        })
    }

    #[must_use]
    pub fn descriptor(&self) -> &ModuleDescriptor {
        &self.descriptor
    }

    #[must_use]
    pub fn capabilities(&self) -> WasmCapabilities {
        self.capabilities
    }

    /// Build [`ModuleHooks`] backed by this validated WIT Component.
    #[must_use]
    pub fn into_hooks(self) -> (ModuleDescriptor, ModuleHooks) {
        let mut hooks = ModuleHooks::new().executor(ExecutorKind::Wasm);
        if self.capabilities.xp_policy() {
            hooks = hooks.xp_policy(Arc::clone(&self.adapter) as Arc<dyn XpPolicyModule>);
        }
        if self.capabilities.player_login() {
            hooks = hooks.player_login(Arc::clone(&self.adapter) as Arc<dyn PlayerLoginModule>);
        }
        if self.capabilities.chat_decision() {
            hooks = hooks.chat(Arc::clone(&self.adapter) as Arc<dyn ChatModule>);
        }
        (self.descriptor, hooks)
    }

    /// Register this Wasm Component into `registry` under [`ExecutorKind::Wasm`].
    pub fn register_into(
        self,
        registry: &mut ModuleRegistry,
    ) -> Result<(), ModuleRegistrationError> {
        let (descriptor, hooks) = self.into_hooks();
        registry.register_module(descriptor, hooks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_module_api::{MAX_SYSTEM_MESSAGE_BYTES, ModuleVersion, NotificationEffect, ObjectGuid};

    #[test]
    fn wit_host_rejects_overlong_empty_and_control_char_messages_at_boundary() {
        let overlong = "b".repeat(MAX_SYSTEM_MESSAGE_BYTES + 1);
        let wat = format!(
            r#"
            (component
              (import "rustycore:module/host@0.1.0"
                (instance $host
                  (export "emit-self-message" (func (param "message" string) (result s32)))
                )
              )
              (core module $mem_mod
                (memory (export "memory") 1)
                (data (i32.const 0) "{overlong}")
                (data (i32.const 300) "bad\07bell")
                (data (i32.const 320) "wit\0aok")
                (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
                  (i32.const 1024))
              )
              (core instance $mem_inst (instantiate $mem_mod))
              (alias core export $mem_inst "memory" (core memory $mem))
              (alias export $host "emit-self-message" (func $host_emit_fn))
              (core func $host_emit
                (canon lower (func $host_emit_fn) (memory $mem) string-encoding=utf8)
              )
              (core module $logic
                (import "env" "emit" (func $emit (param i32 i32) (result i32)))
                (func (export "abi-version") (result i32) (i32.const 1))
                (func (export "capabilities") (result i32) (i32.const 2))
                (func (export "on-player-login") (param i64 i32 i32 i32) (result i32)
                  (if (i32.ne (call $emit (i32.const 0) (i32.const 256)) (i32.const -1))
                    (then (return (i32.const 20))))
                  (if (i32.ne (call $emit (i32.const 0) (i32.const 0)) (i32.const -1))
                    (then (return (i32.const 21))))
                  (if (i32.ne (call $emit (i32.const 300) (i32.const 8)) (i32.const -4))
                    (then (return (i32.const 22))))
                  (if (i32.ne (call $emit (i32.const 320) (i32.const 6)) (i32.const 0))
                    (then (return (i32.const 23))))
                  (i32.const 0))
              )
              (core instance $logic_inst
                (instantiate $logic
                  (with "env" (instance (export "emit" (func $host_emit))))
                )
              )
              (func (export "abi-version") (result u32)
                (canon lift (core func $logic_inst "abi-version")))
              (func (export "capabilities") (result u32)
                (canon lift (core func $logic_inst "capabilities")))
              (func (export "on-player-login")
                (param "player-guid" u64)
                (param "level" u8)
                (param "map-id" u32)
                (param "first-login" bool)
                (result s32)
                (canon lift (core func $logic_inst "on-player-login")))
            )
            "#
        );

        let mut registry = ModuleRegistry::new();
        let runtime = Arc::clone(registry.runtime());
        let descriptor = ModuleDescriptor::new(
            "wit.msg_bounds",
            ModuleVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
            "WIT Message Bounds",
        )
        .expect("descriptor");
        WasmComponentLoadedModule::load(
            descriptor,
            wat.as_bytes(),
            runtime,
            WasmExecutionLimits::default(),
        )
        .expect("load wit component")
        .register_into(&mut registry)
        .expect("register");

        let outcome = registry.dispatch_player_login_outcome(&PlayerLoginSnapshot {
            guid: ObjectGuid::create_player(1, 12),
            name: "WitTester".to_owned(),
            race: 1,
            class: 1,
            level: 10,
            map_id: 0,
            first_login: false,
        });
        assert!(outcome.disabled.is_empty());
        assert!(outcome.rejected.is_empty());
        let effects = outcome.effects.expect("valid messages only");
        let texts: Vec<&str> = effects
            .iter()
            .map(|(_, NotificationEffect::SendSystemMessageSelf { text })| text.as_str())
            .collect();
        assert_eq!(texts, vec!["wit\nok"]);
    }
}
