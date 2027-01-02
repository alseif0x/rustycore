// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Wasmtime Core Wasm executor bridging sandboxed guests into `ModuleRegistry` (#583 M4).

use std::sync::Arc;

use thiserror::Error;
use tracing::warn;
use wasmtime::{Caller, Config, Engine, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
use wow_module_api::{
    ChatDecision, ChatMessageSnapshot, ChatModule, ExecutorKind, MAX_SYSTEM_MESSAGE_BYTES,
    ModuleDescriptor, ModuleHooks, ModuleId, ModuleRegistrationError, ModuleRegistry,
    ModuleRuntimeHost, PlayerLoginModule, PlayerLoginSnapshot, ScopedEffects, StateKey, StateScope,
    StateValue, XpGainSnapshot, XpPolicyContribution, XpPolicyModule,
};

use crate::abi::{
    ALLOWED_HOST_IMPORTS, CORE_WASM_ABI_VERSION, HOST_IMPORT_MODULE, WasmCapabilities,
    decode_xp_contribution, encode_chat_kind, encode_xp_source, validate_guest_self_message,
};

/// Resource limits enforced on every Core Wasm guest invocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WasmExecutionLimits {
    /// Deterministic fuel budget per callback invocation.
    pub fuel_per_call: u64,
    /// Upper bound on linear memory bytes a guest instance may allocate/grow.
    pub max_memory_bytes: usize,
    /// Maximum host-import side-effect actions permitted in a single callback.
    pub max_actions_per_call: usize,
    /// Maximum UTF-8 byte length of one emitted self-message payload.
    pub max_message_bytes: usize,
}

impl Default for WasmExecutionLimits {
    fn default() -> Self {
        Self {
            fuel_per_call: 50_000,
            max_memory_bytes: 4 * 1024 * 1024,
            max_actions_per_call: 16,
            max_message_bytes: MAX_SYSTEM_MESSAGE_BYTES,
        }
    }
}

/// Why a Core Wasm guest failed load-time verification or instantiation.
#[derive(Debug, Error)]
pub enum WasmModuleError {
    #[error("failed to compile Wasm module: {0}")]
    Compile(String),
    #[error("unauthorized Wasm import {module:?}.{name:?} (sandbox forbids ambient access)")]
    UnauthorizedImport { module: String, name: String },
    #[error("missing required Wasm export {0:?}")]
    MissingExport(&'static str),
    #[error("unsupported Core Wasm ABI version {actual} (expected {expected})")]
    UnsupportedAbiVersion { expected: i32, actual: i32 },
    #[error("invalid capability bitmask 0x{0:08x}")]
    InvalidCapabilities(u32),
    #[error("Wasm initialization probe trapped or failed: {0}")]
    InitTrap(String),
}

struct InvocationState {
    module_id: ModuleId,
    runtime: Arc<ModuleRuntimeHost>,
    character_guid: u64,
    limits: WasmExecutionLimits,
    store_limits: StoreLimits,
    actions_used: usize,
    pending_messages: Vec<String>,
}

impl InvocationState {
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

fn read_guest_bytes(
    caller: &mut Caller<'_, InvocationState>,
    ptr: i32,
    len: i32,
    max_len: usize,
) -> Option<Vec<u8>> {
    let ptr = usize::try_from(ptr).ok()?;
    let len = usize::try_from(len).ok()?;
    if len > max_len {
        return None;
    }
    let memory = caller.get_export("memory")?.into_memory()?;
    let data = memory.data(caller);
    let end = ptr.checked_add(len)?;
    if end > data.len() {
        return None;
    }
    Some(data[ptr..end].to_vec())
}

fn build_engine() -> Result<Engine, WasmModuleError> {
    let mut config = Config::new();
    config.consume_fuel(true);
    Engine::new(&config).map_err(|e| WasmModuleError::Compile(e.to_string()))
}

fn build_linker(engine: &Engine) -> Result<Linker<InvocationState>, WasmModuleError> {
    let mut linker = Linker::new(engine);

    linker
        .func_wrap(
            HOST_IMPORT_MODULE,
            "host_emit_self_message",
            |mut caller: Caller<'_, InvocationState>, ptr: i32, len: i32| -> i32 {
                let max_bytes = caller
                    .data()
                    .limits
                    .max_message_bytes
                    .min(MAX_SYSTEM_MESSAGE_BYTES);
                if !caller.data_mut().consume_action() {
                    return -2;
                }
                let Some(bytes) = read_guest_bytes(&mut caller, ptr, len, max_bytes) else {
                    return -1;
                };
                let Ok(text) = String::from_utf8(bytes) else {
                    return -3;
                };
                if let Err(code) = validate_guest_self_message(&text, max_bytes) {
                    return code;
                }
                caller.data_mut().pending_messages.push(text);
                0
            },
        )
        .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

    linker
        .func_wrap(
            HOST_IMPORT_MODULE,
            "host_state_get_u64",
            |mut caller: Caller<'_, InvocationState>, key_ptr: i32, key_len: i32| -> i64 {
                let Some(bytes) = read_guest_bytes(&mut caller, key_ptr, key_len, 64) else {
                    return -1;
                };
                let Ok(key_str) = std::str::from_utf8(&bytes) else {
                    return -1;
                };
                let Ok(key) = StateKey::new(key_str) else {
                    return -1;
                };
                let scope = StateScope::Character(caller.data().character_guid);
                let module_id = caller.data().module_id.clone();
                match caller.data().runtime.get_state(&module_id, &scope, &key) {
                    Ok(Some(StateValue::U64(v))) => v as i64,
                    _ => -1,
                }
            },
        )
        .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

    linker
        .func_wrap(
            HOST_IMPORT_MODULE,
            "host_state_set_u64",
            |mut caller: Caller<'_, InvocationState>,
             key_ptr: i32,
             key_len: i32,
             value: i64|
             -> i32 {
                if value < 0 {
                    return -4;
                }
                if !caller.data_mut().consume_action() {
                    return -2;
                }
                let Some(bytes) = read_guest_bytes(&mut caller, key_ptr, key_len, 64) else {
                    return -1;
                };
                let Ok(key_str) = std::str::from_utf8(&bytes) else {
                    return -1;
                };
                let Ok(key) = StateKey::new(key_str) else {
                    return -1;
                };
                let scope = StateScope::Character(caller.data().character_guid);
                let module_id = caller.data().module_id.clone();
                match caller.data().runtime.set_state(
                    &module_id,
                    scope,
                    key,
                    StateValue::U64(value as u64),
                ) {
                    Ok(()) => 0,
                    Err(_) => -5,
                }
            },
        )
        .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

    Ok(linker)
}

/// Verified, compiled Core Wasm module ready to register into [`ModuleRegistry`].
pub struct WasmLoadedModule {
    descriptor: ModuleDescriptor,
    capabilities: WasmCapabilities,
    adapter: Arc<WasmModuleAdapter>,
}

struct WasmModuleAdapter {
    module_id: ModuleId,
    engine: Engine,
    module: Module,
    linker: Linker<InvocationState>,
    runtime: Arc<ModuleRuntimeHost>,
    limits: WasmExecutionLimits,
    capabilities: WasmCapabilities,
}

impl WasmModuleAdapter {
    fn instantiate_store(
        &self,
        character_guid: u64,
    ) -> Result<(Store<InvocationState>, wasmtime::Instance), String> {
        let mut store = Store::new(
            &self.engine,
            InvocationState::new(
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
            .instantiate(&mut store, &self.module)
            .map_err(|e| e.to_string())?;
        Ok((store, instance))
    }
}

impl XpPolicyModule for WasmModuleAdapter {
    fn is_exclusive_xp_policy(&self) -> bool {
        self.capabilities.xp_exclusive()
    }

    fn on_xp_gain(&self, snapshot: &XpGainSnapshot) -> XpPolicyContribution {
        let (mut store, instance) = self
            .instantiate_store(snapshot.player_guid.counter() as u64)
            .unwrap_or_else(|err| panic!("wasm xp.policy instantiation failed: {err}"));
        let func = instance
            .get_typed_func::<(i64, i32, i32, i32), i64>(&mut store, "rustycore_on_xp_gain")
            .unwrap_or_else(|err| panic!("wasm missing rustycore_on_xp_gain: {err}"));
        let encoded = func
            .call(
                &mut store,
                (
                    snapshot.player_guid.counter(),
                    i32::from(snapshot.level),
                    snapshot.base_xp as i32,
                    encode_xp_source(snapshot.source),
                ),
            )
            .unwrap_or_else(|err| panic!("wasm xp.policy trap: {err}"));
        decode_xp_contribution(encoded).unwrap_or_else(|| {
            warn!(
                module = %self.module_id,
                encoded,
                "wasm xp.policy returned invalid contribution tag; failing closed to Pass"
            );
            XpPolicyContribution::Pass
        })
    }
}

impl PlayerLoginModule for WasmModuleAdapter {
    fn on_player_login(&self, snapshot: &PlayerLoginSnapshot, effects: &mut ScopedEffects<'_>) {
        let (mut store, instance) = self
            .instantiate_store(snapshot.guid.counter() as u64)
            .unwrap_or_else(|err| panic!("wasm player.login instantiation failed: {err}"));
        let func = instance
            .get_typed_func::<(i64, i32, i32, i32), i32>(&mut store, "rustycore_on_player_login")
            .unwrap_or_else(|err| panic!("wasm missing rustycore_on_player_login: {err}"));
        let rc = func
            .call(
                &mut store,
                (
                    snapshot.guid.counter(),
                    i32::from(snapshot.level),
                    snapshot.map_id as i32,
                    i32::from(snapshot.first_login),
                ),
            )
            .unwrap_or_else(|err| panic!("wasm player.login trap: {err}"));
        if rc != 0 {
            panic!("wasm player.login returned non-zero error code {rc}");
        }
        // Only emit queued self-messages after the guest callback completes cleanly.
        for message in store.data().pending_messages.iter() {
            effects.send_system_message_self(message.clone());
        }
    }
}

impl ChatModule for WasmModuleAdapter {
    fn on_chat_message(&self, snapshot: &ChatMessageSnapshot) -> ChatDecision {
        let (mut store, instance) = self
            .instantiate_store(snapshot.guid.counter() as u64)
            .unwrap_or_else(|err| panic!("wasm chat.message instantiation failed: {err}"));
        let func = instance
            .get_typed_func::<(i64, i32, i32), i32>(&mut store, "rustycore_on_chat_message")
            .unwrap_or_else(|err| panic!("wasm missing rustycore_on_chat_message: {err}"));
        let verdict = func
            .call(
                &mut store,
                (
                    snapshot.guid.counter(),
                    encode_chat_kind(snapshot.kind),
                    snapshot.text.len() as i32,
                ),
            )
            .unwrap_or_else(|err| panic!("wasm chat.message trap: {err}"));
        match verdict {
            0 => ChatDecision::Allow,
            1 => ChatDecision::Deny,
            other => panic!("wasm chat.message returned invalid verdict {other}"),
        }
    }
}

impl WasmLoadedModule {
    /// Compile, sandbox-validate, and probe a Core Wasm module (binary `.wasm` or `.wat`).
    pub fn load(
        descriptor: ModuleDescriptor,
        wasm_or_wat: &[u8],
        runtime: Arc<ModuleRuntimeHost>,
        limits: WasmExecutionLimits,
    ) -> Result<Self, WasmModuleError> {
        let engine = build_engine()?;
        let module = Module::new(&engine, wasm_or_wat)
            .map_err(|e| WasmModuleError::Compile(e.to_string()))?;

        // 1. Strict import allowlist: reject WASI, filesystem, network, or unknown imports.
        for import in module.imports() {
            if import.module() != HOST_IMPORT_MODULE
                || !ALLOWED_HOST_IMPORTS.contains(&import.name())
            {
                return Err(WasmModuleError::UnauthorizedImport {
                    module: import.module().to_owned(),
                    name: import.name().to_owned(),
                });
            }
        }

        // 2. Verify required metadata exports exist before instantiation.
        let has_export = |name: &str| module.exports().any(|exp| exp.name() == name);
        for required in ["memory", "rustycore_abi_version", "rustycore_capabilities"] {
            if !has_export(required) {
                return Err(WasmModuleError::MissingExport(required));
            }
        }

        let linker = build_linker(&engine)?;
        let probe_adapter = WasmModuleAdapter {
            module_id: descriptor.id.clone(),
            engine,
            module,
            linker,
            runtime,
            limits,
            capabilities: WasmCapabilities::from_raw(1).expect("const valid"),
        };

        // 3. Instantiate under bounded fuel + memory limits and probe ABI version + capabilities.
        let (mut store, instance) = probe_adapter
            .instantiate_store(0)
            .map_err(WasmModuleError::InitTrap)?;

        let abi_fn = instance
            .get_typed_func::<(), i32>(&mut store, "rustycore_abi_version")
            .map_err(|e| WasmModuleError::InitTrap(e.to_string()))?;
        let actual_abi = abi_fn
            .call(&mut store, ())
            .map_err(|e| WasmModuleError::InitTrap(e.to_string()))?;
        if actual_abi != CORE_WASM_ABI_VERSION {
            return Err(WasmModuleError::UnsupportedAbiVersion {
                expected: CORE_WASM_ABI_VERSION,
                actual: actual_abi,
            });
        }

        let cap_fn = instance
            .get_typed_func::<(), i32>(&mut store, "rustycore_capabilities")
            .map_err(|e| WasmModuleError::InitTrap(e.to_string()))?;
        let raw_caps = cap_fn
            .call(&mut store, ())
            .map_err(|e| WasmModuleError::InitTrap(e.to_string()))?;
        let capabilities =
            WasmCapabilities::from_raw(raw_caps).map_err(WasmModuleError::InvalidCapabilities)?;

        // 4. Verify every declared capability has its exact typed export.
        if capabilities.xp_policy()
            && instance
                .get_typed_func::<(i64, i32, i32, i32), i64>(&mut store, "rustycore_on_xp_gain")
                .is_err()
        {
            return Err(WasmModuleError::MissingExport("rustycore_on_xp_gain"));
        }
        if capabilities.player_login()
            && instance
                .get_typed_func::<(i64, i32, i32, i32), i32>(
                    &mut store,
                    "rustycore_on_player_login",
                )
                .is_err()
        {
            return Err(WasmModuleError::MissingExport("rustycore_on_player_login"));
        }
        if capabilities.chat_decision()
            && instance
                .get_typed_func::<(i64, i32, i32), i32>(&mut store, "rustycore_on_chat_message")
                .is_err()
        {
            return Err(WasmModuleError::MissingExport("rustycore_on_chat_message"));
        }

        let adapter = Arc::new(WasmModuleAdapter {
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

    /// Build [`ModuleHooks`] backed by this validated Core Wasm guest.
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

    /// Register this Wasm guest into `registry` under [`ExecutorKind::Wasm`].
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
    use wow_module_api::{ModuleVersion, NotificationEffect, ObjectGuid};

    #[test]
    fn default_message_limit_matches_module_api_and_host_rejects_invalid_messages() {
        assert_eq!(
            WasmExecutionLimits::default().max_message_bytes,
            MAX_SYSTEM_MESSAGE_BYTES
        );

        let overlong = "a".repeat(MAX_SYSTEM_MESSAGE_BYTES + 1);
        let wat = format!(
            r#"
            (module
              (import "rustycore" "host_emit_self_message" (func $emit (param i32 i32) (result i32)))
              (memory (export "memory") 1)
              (data (i32.const 0) "{overlong}")
              (data (i32.const 300) "bad\07bell")
              (data (i32.const 320) "ok\0aline")
              (func (export "rustycore_abi_version") (result i32) (i32.const 1))
              (func (export "rustycore_capabilities") (result i32) (i32.const 2))
              (func (export "rustycore_on_player_login") (param i64 i32 i32 i32) (result i32)
                ;; 256-byte payload must be rejected at host boundary with -1.
                (if (i32.ne (call $emit (i32.const 0) (i32.const 256)) (i32.const -1))
                  (then (return (i32.const 10))))
                ;; Empty payload must be rejected at host boundary with -1.
                (if (i32.ne (call $emit (i32.const 0) (i32.const 0)) (i32.const -1))
                  (then (return (i32.const 11))))
                ;; Control-char payload (BEL) must be rejected at host boundary with -4.
                (if (i32.ne (call $emit (i32.const 300) (i32.const 8)) (i32.const -4))
                  (then (return (i32.const 12))))
                ;; 255-byte payload and newline-containing payload must succeed with 0.
                (if (i32.ne (call $emit (i32.const 0) (i32.const 255)) (i32.const 0))
                  (then (return (i32.const 13))))
                (if (i32.ne (call $emit (i32.const 320) (i32.const 7)) (i32.const 0))
                  (then (return (i32.const 14))))
                (i32.const 0))
            )
            "#
        );

        let mut registry = ModuleRegistry::new();
        let runtime = Arc::clone(registry.runtime());
        let descriptor = ModuleDescriptor::new(
            "wasm.msg_bounds",
            ModuleVersion {
                major: 1,
                minor: 0,
                patch: 0,
            },
            "Message Bounds",
        )
        .expect("descriptor");
        // Even if a caller configures a larger limit, the host clamps to MAX_SYSTEM_MESSAGE_BYTES.
        let oversized_cfg = WasmExecutionLimits {
            max_message_bytes: 512,
            ..WasmExecutionLimits::default()
        };
        WasmLoadedModule::load(descriptor, wat.as_bytes(), runtime, oversized_cfg)
            .expect("load core wasm")
            .register_into(&mut registry)
            .expect("register");

        let outcome = registry.dispatch_player_login_outcome(&PlayerLoginSnapshot {
            guid: ObjectGuid::create_player(1, 11),
            name: "Tester".to_owned(),
            race: 1,
            class: 1,
            level: 10,
            map_id: 0,
            first_login: true,
        });
        assert!(outcome.disabled.is_empty());
        assert!(outcome.rejected.is_empty());
        let effects = outcome.effects.expect("valid messages only");
        let texts: Vec<&str> = effects
            .iter()
            .map(|(_, NotificationEffect::SendSystemMessageSelf { text })| text.as_str())
            .collect();
        let expected_max = "a".repeat(MAX_SYSTEM_MESSAGE_BYTES);
        assert_eq!(texts, vec![expected_max.as_str(), "ok\nline"]);
    }
}
