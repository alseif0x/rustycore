// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Operator-optional Wasmtime Core Wasm executor for RustyCore gameplay modules (#583 M4).
//!
//! Native Rust modules remain the default (`world-server` / `world-modules` do
//! not depend on Wasmtime). Operators who enable Wasm modules load Core Wasm
//! guests through [`WasmLoadedModule::load`] and register them into the exact
//! same [`wow_module_api::ModuleRegistry`] alongside native modules.

mod abi;
mod executor;
mod loader;

pub use abi::{
    ALLOWED_HOST_IMPORTS, CAP_CHAT_DECISION, CAP_PLAYER_LOGIN, CAP_XP_EXCLUSIVE, CAP_XP_POLICY,
    CORE_WASM_ABI_VERSION, HOST_IMPORT_MODULE, KNOWN_CAPABILITIES_MASK, WasmCapabilities,
};
pub use executor::{WasmExecutionLimits, WasmLoadedModule, WasmModuleError};
pub use loader::{
    WasmCliLoadError, WasmCliSpec, extract_and_load_cli_modules, parse_wasm_cli_args,
};
