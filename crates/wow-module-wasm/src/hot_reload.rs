// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Safe restart-free hot-reload controller for Wasm (Core ABI v1 + Component
//! Model WIT) and Dynamic Native C-ABI v1 modules (`#99`).
//!
//! # Safety & rollback contract
//! 1. Artifact reading, compilation, import allowlist checks, ABI/capability
//!    probing, and state-portability verification run **completely off-lock**
//!    before touching [`ModuleRegistry`].
//! 2. If any validation step fails, the error is returned and the currently
//!    live module generation continues running untouched (atomic rollback).
//! 3. On success, [`ModuleRegistry::replace_module`] swaps the immutable table
//!    `Arc` under a microsecond write guard; in-flight dispatches finish on the
//!    previous generation before old handles drop.
//! 4. Unloading removes callbacks without deleting durable state or SQL history.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use thiserror::Error;
use tracing::{info, warn};
use wow_module_api::{
    ExecutorKind, ModuleDescriptor, ModuleId, ModuleRegistrationError, ModuleRegistry,
    ModuleVersion, StateFormatVersion, StatePortabilityError,
};

use crate::component::is_wasm_component_bytes;
use crate::{
    DynamicNativeError, DynamicNativeLoadedModule, WasmComponentLoadedModule, WasmExecutionLimits,
    WasmLoadedModule, WasmModuleError,
};

/// Artifact flavor tracked by [`HotReloadController`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DynamicArtifactKind {
    /// Core Wasm ABI v1 or WIT Component Model (auto-detected on load).
    Wasm,
    /// Dynamically loaded native C-ABI v1 shared library (`.so` / `cdylib`).
    DynamicNative,
}

/// Content fingerprint used to detect on-disk artifact changes deterministically
/// even when filesystem mtime granularity is 1 second.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ContentFingerprint {
    len: usize,
    hash_a: u64,
    hash_b: u64,
}

impl ContentFingerprint {
    fn from_bytes(bytes: &[u8]) -> Self {
        // Dual independent 64-bit FNV-1a / splitmix hashes (zero external deps).
        let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
        let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
        for (idx, &b) in bytes.iter().enumerate() {
            h1 ^= u64::from(b);
            h1 = h1.wrapping_mul(0x0100_0000_01b3);
            h2 ^= u64::from(b).wrapping_add((idx as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15));
            h2 = h2.rotate_left(13).wrapping_mul(0xff51_afd7_ed55_8ccd);
        }
        Self {
            len: bytes.len(),
            hash_a: h1,
            hash_b: h2,
        }
    }
}

/// Tracked dynamic module entry registered with [`HotReloadController`].
#[derive(Clone, Debug)]
struct TrackedModule {
    id: ModuleId,
    version: ModuleVersion,
    path: PathBuf,
    kind: DynamicArtifactKind,
    limits: WasmExecutionLimits,
    fingerprint: ContentFingerprint,
}

/// Outcome of one hot-reload attempt for a tracked module.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HotReloadOutcome {
    /// Artifact bytes matched the active fingerprint; no swap needed.
    Unchanged {
        module_id: ModuleId,
        generation: u64,
    },
    /// New artifact validated and atomically swapped into [`ModuleRegistry`].
    Reloaded {
        module_id: ModuleId,
        generation: u64,
        executor: ExecutorKind,
    },
}

/// Why a hot-reload failed (the previous live module remains untouched).
#[derive(Debug, Error)]
pub enum HotReloadError {
    #[error("module {0} is not tracked by HotReloadController")]
    Untracked(String),
    #[error("failed to read artifact {path:?} for module {id}: {source}")]
    ReadArtifact {
        id: String,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to validate Wasm replacement for {id} ({path:?}): {source}")]
    WasmLoad {
        id: String,
        path: PathBuf,
        #[source]
        source: WasmModuleError,
    },
    #[error("failed to validate dynamic native replacement for {id} ({path:?}): {source}")]
    DynamicNativeLoad {
        id: String,
        path: PathBuf,
        #[source]
        source: DynamicNativeError,
    },
    #[error("incompatible durable state format while reloading {id}: {source}")]
    StatePortability {
        id: String,
        #[source]
        source: StatePortabilityError,
    },
    #[error("registry refused atomic hot-swap for {id}: {source}")]
    RegistrySwap {
        id: String,
        #[source]
        source: ModuleRegistrationError,
    },
}

/// Process-lifetime restart-free hot-reload coordinator sharing `Arc<ModuleRegistry>`.
pub struct HotReloadController {
    registry: Arc<ModuleRegistry>,
    tracked: Mutex<BTreeMap<ModuleId, TrackedModule>>,
}

impl HotReloadController {
    #[must_use]
    pub fn new(registry: Arc<ModuleRegistry>) -> Self {
        Self {
            registry,
            tracked: Mutex::new(BTreeMap::new()),
        }
    }

    #[must_use]
    pub fn registry(&self) -> &Arc<ModuleRegistry> {
        &self.registry
    }

    /// Number of dynamic artifacts currently tracked for hot-reload.
    #[must_use]
    pub fn tracked_count(&self) -> usize {
        self.tracked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// Record an already-loaded dynamic artifact so later [`Self::reload_module`]
    /// or [`Self::reload_all_changed`] calls can watch and atomically replace it.
    pub fn track_loaded(
        &self,
        id: ModuleId,
        version: ModuleVersion,
        path: PathBuf,
        kind: DynamicArtifactKind,
        limits: WasmExecutionLimits,
        initial_bytes: &[u8],
    ) {
        let mut guard = self
            .tracked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.insert(
            id.clone(),
            TrackedModule {
                id,
                version,
                path,
                kind,
                limits,
                fingerprint: ContentFingerprint::from_bytes(initial_bytes),
            },
        );
    }

    /// Unload a tracked module from [`ModuleRegistry`] and stop watching it
    /// (retains durable state and SQL schema history).
    pub fn unload_module(&self, id: &ModuleId) -> bool {
        let removed_tracked = self
            .tracked
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(id)
            .is_some();
        let removed_reg = self.registry.unload_module(id);
        removed_tracked || removed_reg
    }

    /// Reload one tracked module from disk if its bytes changed (or unconditionally
    /// when `force = true`). Fails closed with zero mutation on error.
    pub fn reload_module(
        &self,
        id: &ModuleId,
        force: bool,
    ) -> Result<HotReloadOutcome, HotReloadError> {
        let entry = {
            let guard = self
                .tracked
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard
                .get(id)
                .cloned()
                .ok_or_else(|| HotReloadError::Untracked(id.to_string()))?
        };

        let bytes = std::fs::read(&entry.path).map_err(|source| HotReloadError::ReadArtifact {
            id: entry.id.to_string(),
            path: entry.path.clone(),
            source,
        })?;
        let new_fp = ContentFingerprint::from_bytes(&bytes);
        if !force && new_fp == entry.fingerprint {
            let generation = self.registry.generation_of(&entry.id).unwrap_or(0);
            return Ok(HotReloadOutcome::Unchanged {
                module_id: entry.id,
                generation,
            });
        }

        let descriptor = ModuleDescriptor::new(entry.id.as_str(), entry.version, entry.id.as_str())
            .map_err(|source| HotReloadError::RegistrySwap {
                id: entry.id.to_string(),
                source,
            })?;
        let runtime = Arc::clone(self.registry.runtime());

        // Prepare + validate completely off-lock before touching ModuleRegistry.
        let (executor, (desc, hooks)) = match entry.kind {
            DynamicArtifactKind::Wasm => {
                let prepared = if is_wasm_component_bytes(&bytes) {
                    WasmComponentLoadedModule::load(
                        descriptor,
                        &bytes,
                        Arc::clone(&runtime),
                        entry.limits,
                    )
                    .map_err(|source| HotReloadError::WasmLoad {
                        id: entry.id.to_string(),
                        path: entry.path.clone(),
                        source,
                    })?
                    .into_hooks()
                } else {
                    WasmLoadedModule::load(descriptor, &bytes, Arc::clone(&runtime), entry.limits)
                        .map_err(|source| HotReloadError::WasmLoad {
                            id: entry.id.to_string(),
                            path: entry.path.clone(),
                            source,
                        })?
                        .into_hooks()
                };
                (ExecutorKind::Wasm, prepared)
            }
            DynamicArtifactKind::DynamicNative => {
                let loaded = DynamicNativeLoadedModule::load_from_bytes(
                    descriptor,
                    &entry.path,
                    &bytes,
                    Arc::clone(&runtime),
                    entry.limits,
                )
                .map_err(|source| HotReloadError::DynamicNativeLoad {
                    id: entry.id.to_string(),
                    path: entry.path.clone(),
                    source,
                })?;
                (ExecutorKind::DynamicNative, loaded.into_hooks())
            }
        };

        // Enforce state-format portability before swapping callbacks.
        runtime
            .activate_state_format(
                &entry.id,
                executor,
                StateFormatVersion {
                    major: 1,
                    minor: 0,
                    portable: true,
                },
            )
            .map_err(|source| HotReloadError::StatePortability {
                id: entry.id.to_string(),
                source,
            })?;

        let generation = self
            .registry
            .replace_module(desc, hooks)
            .map_err(|source| HotReloadError::RegistrySwap {
                id: entry.id.to_string(),
                source,
            })?;

        {
            let mut guard = self
                .tracked
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(tracked) = guard.get_mut(&entry.id) {
                tracked.fingerprint = new_fp;
            }
        }

        info!(
            module_id = %entry.id,
            path = %entry.path.display(),
            executor = %executor,
            generation,
            "Hot-reloaded module atomically without restart"
        );
        Ok(HotReloadOutcome::Reloaded {
            module_id: entry.id,
            generation,
            executor,
        })
    }

    /// Poll every tracked module and atomically reload those whose on-disk
    /// artifact bytes changed. Failed reloads log a warning and keep their
    /// previous healthy generation running.
    pub fn reload_all_changed(&self) -> Vec<Result<HotReloadOutcome, HotReloadError>> {
        let ids: Vec<ModuleId> = {
            let guard = self
                .tracked
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            guard.keys().cloned().collect()
        };
        let mut results = Vec::with_capacity(ids.len());
        for id in ids {
            let outcome = self.reload_module(&id, false);
            if let Err(ref err) = outcome {
                warn!(module_id = %id, error = %err, "Hot-reload rolled back; keeping previous module generation live");
            }
            results.push(outcome);
        }
        results
    }
}
