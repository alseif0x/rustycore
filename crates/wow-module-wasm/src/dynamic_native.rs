// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Dynamic Native C-ABI v1 (`cdylib` / `.so`) loader (`#99`).
//!
//! # Trust model (stated plainly)
//! Dynamically loaded native shared libraries run **in-process with full server
//! privileges — they are NOT sandboxed**. Install only trusted code you would
//! link into the binary. This adapter provides a versioned C-ABI
//! (`include/rustycore_native_abi.h`) so trusted native modules can be loaded
//! and hot-reloaded without recompiling `world-server`.
//!
//! # Safe hot-reload lifetime
//! On Linux, `dlopen` caches libraries by path/inode. To guarantee hot-reload
//! loads fresh machine code when an operator replaces a `.so` file in place,
//! each load stages a private copy in a `0700` staging directory (derived from
//! `RUSTYCORE_MODULE_STAGING_DIR` or `<module_parent>/.rustycore-staging`,
//! never world-writable `/tmp`) using `O_CREAT | O_EXCL | O_NOFOLLOW` and owns
//! the `dlopen` handle inside an `Arc`-shared [`DynamicLibraryHandle`].
//! `dlclose` and staged-file removal execute in `Drop` only after every
//! in-flight callback on the previous generation has completed.

#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use thiserror::Error;
use tracing::warn;
use wow_module_api::{
    ChatDecision, ChatMessageSnapshot, ChatModule, ExecutorKind, MAX_SYSTEM_MESSAGE_BYTES,
    ModuleDescriptor, ModuleHooks, ModuleId, ModuleRegistrationError, ModuleRegistry,
    ModuleRuntimeHost, PlayerLoginModule, PlayerLoginSnapshot, ScopedEffects, StateKey, StateScope,
    StateValue, XpGainSnapshot, XpPolicyContribution, XpPolicyModule,
};

use crate::WasmExecutionLimits;
use crate::abi::{
    WasmCapabilities, decode_xp_contribution, encode_chat_kind, encode_xp_source,
    validate_guest_self_message,
};

/// Supported Dynamic Native C-ABI version (`include/rustycore_native_abi.h`).
pub const DYNAMIC_NATIVE_ABI_VERSION: i32 = 1;

/// Errors returned while loading or validating a Dynamic Native `.so` module.
#[derive(Debug, Error)]
pub enum DynamicNativeError {
    #[error("dynamic native module loading is only supported on Unix platforms")]
    UnsupportedPlatform,
    #[error("failed to stage dynamic native library from {path:?}: {source}")]
    StageIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("dlopen failed for {path:?}: {detail}")]
    OpenFailed { path: PathBuf, detail: String },
    #[error("missing required dynamic native symbol {0:?}")]
    MissingSymbol(&'static str),
    #[error("unsupported dynamic native ABI version {actual} (expected {expected})")]
    UnsupportedAbiVersion { expected: i32, actual: i32 },
    #[error("invalid dynamic native capability bitmask 0x{0:08x}")]
    InvalidCapabilities(u32),
}

/// C-ABI v1 host callback table passed into dynamic native module hooks.
#[repr(C)]
pub struct RustyCoreNativeHostV1 {
    pub abi_version: u32,
    pub host_ctx: *mut c_void,
    pub emit_self_message:
        unsafe extern "C" fn(host_ctx: *mut c_void, ptr: *const c_char, len: i32) -> i32,
    pub state_get_u64:
        unsafe extern "C" fn(host_ctx: *mut c_void, key_ptr: *const c_char, key_len: i32) -> i64,
    pub state_set_u64: unsafe extern "C" fn(
        host_ctx: *mut c_void,
        key_ptr: *const c_char,
        key_len: i32,
        value: i64,
    ) -> i32,
}

type AbiVersionFn = unsafe extern "C" fn() -> i32;
type CapabilitiesFn = unsafe extern "C" fn() -> i32;
type OnXpGainFn = unsafe extern "C" fn(*const RustyCoreNativeHostV1, i64, i32, i32, i32) -> i64;
type OnPlayerLoginFn =
    unsafe extern "C" fn(*const RustyCoreNativeHostV1, i64, i32, i32, i32) -> i32;
type OnChatMessageFn = unsafe extern "C" fn(*const RustyCoreNativeHostV1, i64, i32, i32) -> i32;

struct NativeCallContext {
    module_id: ModuleId,
    runtime: Arc<ModuleRuntimeHost>,
    character_guid: u64,
    limits: WasmExecutionLimits,
    actions_used: usize,
    pending_messages: Vec<String>,
}

impl NativeCallContext {
    fn consume_action(&mut self) -> bool {
        if self.actions_used >= self.limits.max_actions_per_call {
            return false;
        }
        self.actions_used += 1;
        true
    }
}

unsafe fn read_c_bytes<'a>(ptr: *const c_char, len: i32, max_len: usize) -> Option<&'a [u8]> {
    if ptr.is_null() {
        return None;
    }
    let len = usize::try_from(len).ok()?;
    if len > max_len {
        return None;
    }
    // SAFETY: trusted in-process C-ABI caller passes a valid pointer of `len` bytes.
    Some(unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) })
}

unsafe extern "C" fn host_emit_self_message_cb(
    host_ctx: *mut c_void,
    ptr: *const c_char,
    len: i32,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if host_ctx.is_null() {
            return -1;
        }
        // SAFETY: `host_ctx` points to the stack-pinned `NativeCallContext` created by this adapter.
        let ctx = unsafe { &mut *host_ctx.cast::<NativeCallContext>() };
        if !ctx.consume_action() {
            return -2;
        }
        let max_bytes = ctx.limits.max_message_bytes.min(MAX_SYSTEM_MESSAGE_BYTES);
        let Some(bytes) = (unsafe { read_c_bytes(ptr, len, max_bytes) }) else {
            return -1;
        };
        let Ok(text) = std::str::from_utf8(bytes) else {
            return -3;
        };
        if let Err(code) = validate_guest_self_message(text, max_bytes) {
            return code;
        }
        ctx.pending_messages.push(text.to_owned());
        0
    }))
    .unwrap_or(-6)
}

unsafe extern "C" fn host_state_get_u64_cb(
    host_ctx: *mut c_void,
    key_ptr: *const c_char,
    key_len: i32,
) -> i64 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if host_ctx.is_null() {
            return -1;
        }
        // SAFETY: `host_ctx` points to the active `NativeCallContext`.
        let ctx = unsafe { &*host_ctx.cast::<NativeCallContext>() };
        let Some(bytes) = (unsafe { read_c_bytes(key_ptr, key_len, 64) }) else {
            return -1;
        };
        let Ok(key_str) = std::str::from_utf8(bytes) else {
            return -1;
        };
        let Ok(key) = StateKey::new(key_str) else {
            return -1;
        };
        let scope = StateScope::Character(ctx.character_guid);
        match ctx.runtime.get_state(&ctx.module_id, &scope, &key) {
            Ok(Some(StateValue::U64(v))) => v as i64,
            _ => -1,
        }
    }))
    .unwrap_or(-1)
}

unsafe extern "C" fn host_state_set_u64_cb(
    host_ctx: *mut c_void,
    key_ptr: *const c_char,
    key_len: i32,
    value: i64,
) -> i32 {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if host_ctx.is_null() {
            return -1;
        }
        if value < 0 {
            return -4;
        }
        // SAFETY: `host_ctx` points to the active `NativeCallContext`.
        let ctx = unsafe { &mut *host_ctx.cast::<NativeCallContext>() };
        if !ctx.consume_action() {
            return -2;
        }
        let Some(bytes) = (unsafe { read_c_bytes(key_ptr, key_len, 64) }) else {
            return -1;
        };
        let Ok(key_str) = std::str::from_utf8(bytes) else {
            return -1;
        };
        let Ok(key) = StateKey::new(key_str) else {
            return -1;
        };
        let scope = StateScope::Character(ctx.character_guid);
        match ctx
            .runtime
            .set_state(&ctx.module_id, scope, key, StateValue::U64(value as u64))
        {
            Ok(()) => 0,
            Err(_) => -5,
        }
    }))
    .unwrap_or(-6)
}

#[cfg(unix)]
struct DynamicLibraryHandle {
    handle: *mut c_void,
    staged_path: PathBuf,
}

#[cfg(unix)]
// SAFETY: dynamic library symbols are read-only function pointers in process address space
// and the handle is only closed on final `Drop` when no references remain.
unsafe impl Send for DynamicLibraryHandle {}
#[cfg(unix)]
// SAFETY: same as above; concurrent threads only invoke exported reentrant C-ABI functions.
unsafe impl Sync for DynamicLibraryHandle {}

#[cfg(unix)]
impl DynamicLibraryHandle {
    fn open_staged_bytes(source_path: &Path, bytes: &[u8]) -> Result<Self, DynamicNativeError> {
        let staged_path = crate::native_staging::stage_shared_object(source_path, bytes)?;

        let c_path = CString::new(staged_path.as_os_str().as_encoded_bytes()).map_err(|_| {
            let _ = std::fs::remove_file(&staged_path);
            DynamicNativeError::OpenFailed {
                path: staged_path.clone(),
                detail: "staged path contains interior NUL byte".to_owned(),
            }
        })?;

        // SAFETY: `c_path` is a valid NUL-terminated path to the staged shared object.
        let handle = unsafe { libc::dlopen(c_path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        if handle.is_null() {
            // SAFETY: `dlerror()` returns a NUL-terminated error string or NULL.
            let detail = unsafe {
                let err_ptr = libc::dlerror();
                if err_ptr.is_null() {
                    "unknown dlopen error".to_owned()
                } else {
                    CStr::from_ptr(err_ptr).to_string_lossy().into_owned()
                }
            };
            let _ = std::fs::remove_file(&staged_path);
            return Err(DynamicNativeError::OpenFailed {
                path: source_path.to_path_buf(),
                detail,
            });
        }

        Ok(Self {
            handle,
            staged_path,
        })
    }

    fn symbol(&self, name: &'static str) -> Result<*mut c_void, DynamicNativeError> {
        let c_name = CString::new(name).expect("static C symbol name contains no NUL");
        // SAFETY: `self.handle` is a valid `dlopen` handle and `c_name` is NUL-terminated.
        let ptr = unsafe { libc::dlsym(self.handle, c_name.as_ptr()) };
        if ptr.is_null() {
            return Err(DynamicNativeError::MissingSymbol(name));
        }
        Ok(ptr)
    }
}

#[cfg(unix)]
impl Drop for DynamicLibraryHandle {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            // SAFETY: `self.handle` was opened by `dlopen` and no other Arc holds a pointer to it.
            unsafe {
                let _ = libc::dlclose(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
        let _ = std::fs::remove_file(&self.staged_path);
    }
}

#[cfg(unix)]
struct DynamicNativeAdapter {
    module_id: ModuleId,
    _library: DynamicLibraryHandle,
    runtime: Arc<ModuleRuntimeHost>,
    limits: WasmExecutionLimits,
    capabilities: WasmCapabilities,
    on_xp_gain_fn: Option<OnXpGainFn>,
    on_player_login_fn: Option<OnPlayerLoginFn>,
    on_chat_message_fn: Option<OnChatMessageFn>,
}

#[cfg(unix)]
impl DynamicNativeAdapter {
    fn make_host(ctx: &mut NativeCallContext) -> RustyCoreNativeHostV1 {
        RustyCoreNativeHostV1 {
            abi_version: DYNAMIC_NATIVE_ABI_VERSION as u32,
            host_ctx: std::ptr::from_mut(ctx).cast::<c_void>(),
            emit_self_message: host_emit_self_message_cb,
            state_get_u64: host_state_get_u64_cb,
            state_set_u64: host_state_set_u64_cb,
        }
    }
}

#[cfg(unix)]
impl XpPolicyModule for DynamicNativeAdapter {
    fn is_exclusive_xp_policy(&self) -> bool {
        self.capabilities.xp_exclusive()
    }

    fn on_xp_gain(&self, snapshot: &XpGainSnapshot) -> XpPolicyContribution {
        let func = self
            .on_xp_gain_fn
            .expect("verified on_xp_gain symbol at load time");
        let mut ctx = NativeCallContext {
            module_id: self.module_id.clone(),
            runtime: Arc::clone(&self.runtime),
            character_guid: snapshot.player_guid.counter() as u64,
            limits: self.limits,
            actions_used: 0,
            pending_messages: Vec::new(),
        };
        let host = Self::make_host(&mut ctx);
        // SAFETY: `func` was verified via C-ABI v1 probe and `host` remains valid for the call.
        let encoded = unsafe {
            func(
                &host,
                snapshot.player_guid.counter(),
                i32::from(snapshot.level),
                snapshot.base_xp as i32,
                encode_xp_source(snapshot.source),
            )
        };
        decode_xp_contribution(encoded).unwrap_or_else(|| {
            warn!(
                module = %self.module_id,
                encoded,
                "dynamic native xp.policy returned invalid contribution tag; failing closed to Pass"
            );
            XpPolicyContribution::Pass
        })
    }
}

#[cfg(unix)]
impl PlayerLoginModule for DynamicNativeAdapter {
    fn on_player_login(&self, snapshot: &PlayerLoginSnapshot, effects: &mut ScopedEffects<'_>) {
        let func = self
            .on_player_login_fn
            .expect("verified on_player_login symbol at load time");
        let mut ctx = NativeCallContext {
            module_id: self.module_id.clone(),
            runtime: Arc::clone(&self.runtime),
            character_guid: snapshot.guid.counter() as u64,
            limits: self.limits,
            actions_used: 0,
            pending_messages: Vec::new(),
        };
        let host = Self::make_host(&mut ctx);
        // SAFETY: `func` was verified via C-ABI v1 probe and `host` remains valid for the call.
        let rc = unsafe {
            func(
                &host,
                snapshot.guid.counter(),
                i32::from(snapshot.level),
                snapshot.map_id as i32,
                i32::from(snapshot.first_login),
            )
        };
        if rc != 0 {
            panic!("dynamic native player.login returned non-zero error code {rc}");
        }
        for message in ctx.pending_messages {
            effects.send_system_message_self(message);
        }
    }
}

#[cfg(unix)]
impl ChatModule for DynamicNativeAdapter {
    fn on_chat_message(&self, snapshot: &ChatMessageSnapshot) -> ChatDecision {
        let func = self
            .on_chat_message_fn
            .expect("verified on_chat_message symbol at load time");
        let mut ctx = NativeCallContext {
            module_id: self.module_id.clone(),
            runtime: Arc::clone(&self.runtime),
            character_guid: snapshot.guid.counter() as u64,
            limits: self.limits,
            actions_used: 0,
            pending_messages: Vec::new(),
        };
        let host = Self::make_host(&mut ctx);
        // SAFETY: `func` was verified via C-ABI v1 probe and `host` remains valid for the call.
        let verdict = unsafe {
            func(
                &host,
                snapshot.guid.counter(),
                encode_chat_kind(snapshot.kind),
                snapshot.text.len() as i32,
            )
        };
        match verdict {
            0 => ChatDecision::Allow,
            1 => ChatDecision::Deny,
            other => panic!("dynamic native chat.message returned invalid verdict {other}"),
        }
    }
}

/// Verified dynamic native C-ABI v1 shared library ready to register or hot-swap
/// into [`ModuleRegistry`] under [`ExecutorKind::DynamicNative`].
pub struct DynamicNativeLoadedModule {
    descriptor: ModuleDescriptor,
    capabilities: WasmCapabilities,
    #[cfg(unix)]
    adapter: Arc<DynamicNativeAdapter>,
}

impl DynamicNativeLoadedModule {
    /// Load, ABI-probe, and verify a dynamic native C-ABI v1 shared object (`.so`)
    /// from disk by reading it once and staging those exact bytes.
    #[cfg(unix)]
    pub fn load_from_path(
        descriptor: ModuleDescriptor,
        path: &Path,
        runtime: Arc<ModuleRuntimeHost>,
        limits: WasmExecutionLimits,
    ) -> Result<Self, DynamicNativeError> {
        let bytes = std::fs::read(path).map_err(|source| DynamicNativeError::StageIo {
            path: path.to_path_buf(),
            source,
        })?;
        Self::load_from_bytes(descriptor, path, &bytes, runtime, limits)
    }

    /// Load, ABI-probe, and verify a dynamic native C-ABI v1 shared object from
    /// already-read bytes, eliminating double-read TOCTOU races between
    /// fingerprinting and `dlopen` staging.
    #[cfg(unix)]
    pub fn load_from_bytes(
        descriptor: ModuleDescriptor,
        source_path: &Path,
        bytes: &[u8],
        runtime: Arc<ModuleRuntimeHost>,
        limits: WasmExecutionLimits,
    ) -> Result<Self, DynamicNativeError> {
        let library = DynamicLibraryHandle::open_staged_bytes(source_path, bytes)?;

        let abi_ptr = library.symbol("rustycore_native_abi_version")?;
        // SAFETY: symbol matches the C-ABI v1 `int32_t (*)(void)` contract.
        let abi_fn: AbiVersionFn = unsafe { std::mem::transmute(abi_ptr) };
        let actual_abi = unsafe { abi_fn() };
        if actual_abi != DYNAMIC_NATIVE_ABI_VERSION {
            return Err(DynamicNativeError::UnsupportedAbiVersion {
                expected: DYNAMIC_NATIVE_ABI_VERSION,
                actual: actual_abi,
            });
        }

        let caps_ptr = library.symbol("rustycore_native_capabilities")?;
        // SAFETY: symbol matches the C-ABI v1 `int32_t (*)(void)` contract.
        let caps_fn: CapabilitiesFn = unsafe { std::mem::transmute(caps_ptr) };
        let raw_caps = unsafe { caps_fn() };
        let capabilities = WasmCapabilities::from_raw(raw_caps)
            .map_err(DynamicNativeError::InvalidCapabilities)?;

        let on_xp_gain_fn = if capabilities.xp_policy() {
            let ptr = library.symbol("rustycore_native_on_xp_gain")?;
            // SAFETY: symbol matches C-ABI v1 `rustycore_native_on_xp_gain`.
            Some(unsafe { std::mem::transmute::<*mut c_void, OnXpGainFn>(ptr) })
        } else {
            None
        };
        let on_player_login_fn = if capabilities.player_login() {
            let ptr = library.symbol("rustycore_native_on_player_login")?;
            // SAFETY: symbol matches C-ABI v1 `rustycore_native_on_player_login`.
            Some(unsafe { std::mem::transmute::<*mut c_void, OnPlayerLoginFn>(ptr) })
        } else {
            None
        };
        let on_chat_message_fn = if capabilities.chat_decision() {
            let ptr = library.symbol("rustycore_native_on_chat_message")?;
            // SAFETY: symbol matches C-ABI v1 `rustycore_native_on_chat_message`.
            Some(unsafe { std::mem::transmute::<*mut c_void, OnChatMessageFn>(ptr) })
        } else {
            None
        };

        let adapter = Arc::new(DynamicNativeAdapter {
            module_id: descriptor.id.clone(),
            _library: library,
            runtime,
            limits,
            capabilities,
            on_xp_gain_fn,
            on_player_login_fn,
            on_chat_message_fn,
        });
        Ok(Self {
            descriptor,
            capabilities,
            adapter,
        })
    }

    #[cfg(not(unix))]
    pub fn load_from_path(
        _descriptor: ModuleDescriptor,
        _path: &Path,
        _runtime: Arc<ModuleRuntimeHost>,
        _limits: WasmExecutionLimits,
    ) -> Result<Self, DynamicNativeError> {
        Err(DynamicNativeError::UnsupportedPlatform)
    }

    #[cfg(not(unix))]
    pub fn load_from_bytes(
        _descriptor: ModuleDescriptor,
        _source_path: &Path,
        _bytes: &[u8],
        _runtime: Arc<ModuleRuntimeHost>,
        _limits: WasmExecutionLimits,
    ) -> Result<Self, DynamicNativeError> {
        Err(DynamicNativeError::UnsupportedPlatform)
    }

    #[must_use]
    pub fn descriptor(&self) -> &ModuleDescriptor {
        &self.descriptor
    }

    #[must_use]
    pub fn capabilities(&self) -> WasmCapabilities {
        self.capabilities
    }

    /// Build [`ModuleHooks`] backed by this validated dynamic native library.
    #[cfg(unix)]
    #[must_use]
    pub fn into_hooks(self) -> (ModuleDescriptor, ModuleHooks) {
        let mut hooks = ModuleHooks::new().executor(ExecutorKind::DynamicNative);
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

    #[cfg(not(unix))]
    #[must_use]
    pub fn into_hooks(self) -> (ModuleDescriptor, ModuleHooks) {
        (
            self.descriptor,
            ModuleHooks::new().executor(ExecutorKind::DynamicNative),
        )
    }

    /// Register this dynamic native library into `registry`.
    pub fn register_into(
        self,
        registry: &mut ModuleRegistry,
    ) -> Result<(), ModuleRegistrationError> {
        let (descriptor, hooks) = self.into_hooks();
        registry.register_module(descriptor, hooks)
    }
}
