// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Operator-optional Wasmtime (Core Wasm ABI v1 + WIT Component Model),
//! Dynamic Native C-ABI v1 (`cdylib`), and safe restart-free hot-reload
//! runtime for RustyCore gameplay modules (`#583 M4`, `#99`).
//!
//! Native linked Rust modules remain the default (`world-server` / default
//! `world-modules` do not depend on Wasmtime). Operators who enable
//! `--features wasm-modules` can load:
//! - Sandboxed Core Wasm ABI v1 guests ([`WasmLoadedModule`]),
//! - Sandboxed WIT Component Model guests ([`WasmComponentLoadedModule`]),
//! - Trusted in-process Dynamic Native C-ABI v1 `.so` plugins ([`DynamicNativeLoadedModule`]),
//! - Safe atomic restart-free hot-reload with rollback ([`HotReloadController`]).

mod abi;
mod component;
mod dynamic_native;
mod executor;
mod hot_reload;
mod loader;
#[cfg(unix)]
mod native_staging;

pub use abi::{
    ALLOWED_HOST_IMPORTS, CAP_CHAT_DECISION, CAP_PLAYER_LOGIN, CAP_XP_EXCLUSIVE, CAP_XP_POLICY,
    CORE_WASM_ABI_VERSION, HOST_IMPORT_MODULE, KNOWN_CAPABILITIES_MASK, WasmCapabilities,
};
pub use component::{
    WIT_ALLOWED_HOST_FUNCTIONS, WIT_HOST_INTERFACE, WasmComponentLoadedModule,
    is_wasm_component_bytes,
};
pub use dynamic_native::{
    DYNAMIC_NATIVE_ABI_VERSION, DynamicNativeError, DynamicNativeLoadedModule,
    RustyCoreNativeHostV1,
};
pub use executor::{WasmExecutionLimits, WasmLoadedModule, WasmModuleError};
pub use hot_reload::{DynamicArtifactKind, HotReloadController, HotReloadError, HotReloadOutcome};
pub use loader::{
    LoadedRuntimeModules, ParsedRuntimeCliArgs, WasmCliLoadError, WasmCliSpec,
    extract_and_load_cli_modules, extract_and_load_runtime_modules, parse_runtime_cli_args,
    parse_wasm_cli_args,
};
