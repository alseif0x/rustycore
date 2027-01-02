// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Operator CLI loader for Core Wasm gameplay modules (#583 M4).
//!
//! Consumed by `world-modules` when built with `--features wasm-modules`.
//! Extracts `--wasm-module <id>=<path>` (plus optional `--wasm-fuel` and
//! `--wasm-memory-bytes`), validates and registers every artifact into the
//! production [`wow_module_api::ModuleRegistry`] before startup, and returns
//! all remaining server arguments untouched.

use std::path::PathBuf;
use std::sync::Arc;

use thiserror::Error;
use tracing::info;
use wow_module_api::{
    ExecutorKind, ModuleDescriptor, ModuleId, ModuleRegistrationError, ModuleRegistry,
    ModuleVersion, StateFormatVersion, StatePortabilityError,
};

use crate::component::is_wasm_component_bytes;
use crate::{
    DynamicArtifactKind, DynamicNativeError, DynamicNativeLoadedModule, HotReloadController,
    WasmComponentLoadedModule, WasmExecutionLimits, WasmLoadedModule, WasmModuleError,
};

/// Parsed `--wasm-module <id>=<path>` or `--native-module <id>=<path>` specification.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WasmCliSpec {
    pub id: ModuleId,
    pub version: ModuleVersion,
    pub path: PathBuf,
}

/// Complete parsed operator CLI arguments for dynamic Wasm & Native modules (`#99`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedRuntimeCliArgs {
    pub passthrough_args: Vec<String>,
    pub wasm_specs: Vec<WasmCliSpec>,
    pub native_specs: Vec<WasmCliSpec>,
    pub limits: WasmExecutionLimits,
    /// Optional restart-free hot-reload poll interval in seconds (`0` = disabled).
    pub hot_reload_interval_secs: u64,
}

/// Runtime dynamic-module handles produced before `world_server` starts.
pub struct LoadedRuntimeModules {
    pub passthrough_args: Vec<String>,
    pub controller: Arc<HotReloadController>,
    pub hot_reload_interval_secs: u64,
}

/// Errors returned while parsing or loading operator `--wasm-module` arguments.
#[derive(Debug, Error)]
pub enum WasmCliLoadError {
    #[error("CLI flag {0} requires a value")]
    MissingFlagValue(&'static str),
    #[error("invalid --wasm-module specification {0:?} (expected <module.id>=<path>)")]
    InvalidSpec(String),
    #[error("invalid Wasm module id in {spec:?}: {source}")]
    InvalidModuleId {
        spec: String,
        #[source]
        source: ModuleRegistrationError,
    },
    #[error("invalid numeric value for {flag}: {value:?}")]
    InvalidLimit { flag: &'static str, value: String },
    #[error("failed to read Wasm artifact {path:?} for module {id}: {source}")]
    ReadArtifact {
        id: String,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to load Wasm module {id} from {path:?}: {source}")]
    LoadModule {
        id: String,
        path: PathBuf,
        #[source]
        source: WasmModuleError,
    },
    #[error("failed to load dynamic native module {id} from {path:?}: {source}")]
    LoadDynamicNative {
        id: String,
        path: PathBuf,
        #[source]
        source: DynamicNativeError,
    },
    #[error("failed to register Wasm module {id}: {source}")]
    RegisterModule {
        id: String,
        #[source]
        source: ModuleRegistrationError,
    },
    #[error("incompatible durable state format for Wasm module {id}: {source}")]
    StatePortability {
        id: String,
        #[source]
        source: StatePortabilityError,
    },
}

/// Parse operator Wasm + Dynamic Native + Hot-Reload CLI flags out of `args`,
/// preserving all other arguments in order (`#99`).
///
/// Supported flags:
/// - `--wasm-module <id>=<path>` / `--wasm-module=<id>=<path>` (repeatable; auto-detects Core Wasm ABI v1 or WIT Component Model)
/// - `--native-module <id>=<path>` / `--native-module=<id>=<path>` (repeatable; Dynamic Native C-ABI v1 `.so`)
/// - `--wasm-fuel <u64>` / `--wasm-fuel=<u64>`
/// - `--wasm-memory-bytes <usize>` / `--wasm-memory-bytes=<usize>`
/// - `--module-hot-reload-secs <u64>` / `--module-hot-reload-secs=<u64>` (`0` disables polling)
pub fn parse_runtime_cli_args(args: Vec<String>) -> Result<ParsedRuntimeCliArgs, WasmCliLoadError> {
    let mut passthrough = Vec::with_capacity(args.len());
    let mut wasm_specs = Vec::new();
    let mut native_specs = Vec::new();
    let mut limits = WasmExecutionLimits::default();
    let mut hot_reload_interval_secs = 0u64;
    let mut iter = args.into_iter();

    while let Some(arg) = iter.next() {
        if arg == "--wasm-module" {
            let value = iter
                .next()
                .ok_or(WasmCliLoadError::MissingFlagValue("--wasm-module"))?;
            wasm_specs.push(parse_spec(&value)?);
        } else if let Some(value) = arg.strip_prefix("--wasm-module=") {
            wasm_specs.push(parse_spec(value)?);
        } else if arg == "--native-module" {
            let value = iter
                .next()
                .ok_or(WasmCliLoadError::MissingFlagValue("--native-module"))?;
            native_specs.push(parse_spec(&value)?);
        } else if let Some(value) = arg.strip_prefix("--native-module=") {
            native_specs.push(parse_spec(value)?);
        } else if arg == "--wasm-fuel" {
            let value = iter
                .next()
                .ok_or(WasmCliLoadError::MissingFlagValue("--wasm-fuel"))?;
            limits.fuel_per_call = parse_nonzero_u64("--wasm-fuel", &value)?;
        } else if let Some(value) = arg.strip_prefix("--wasm-fuel=") {
            limits.fuel_per_call = parse_nonzero_u64("--wasm-fuel", value)?;
        } else if arg == "--wasm-memory-bytes" {
            let value = iter
                .next()
                .ok_or(WasmCliLoadError::MissingFlagValue("--wasm-memory-bytes"))?;
            limits.max_memory_bytes = parse_nonzero_usize("--wasm-memory-bytes", &value)?;
        } else if let Some(value) = arg.strip_prefix("--wasm-memory-bytes=") {
            limits.max_memory_bytes = parse_nonzero_usize("--wasm-memory-bytes", value)?;
        } else if arg == "--module-hot-reload-secs" {
            let value = iter.next().ok_or(WasmCliLoadError::MissingFlagValue(
                "--module-hot-reload-secs",
            ))?;
            hot_reload_interval_secs = parse_u64("--module-hot-reload-secs", &value)?;
        } else if let Some(value) = arg.strip_prefix("--module-hot-reload-secs=") {
            hot_reload_interval_secs = parse_u64("--module-hot-reload-secs", value)?;
        } else {
            passthrough.push(arg);
        }
    }

    Ok(ParsedRuntimeCliArgs {
        passthrough_args: passthrough,
        wasm_specs,
        native_specs,
        limits,
        hot_reload_interval_secs,
    })
}

/// Legacy Core Wasm CLI parser (preserves `#583` callers).
pub fn parse_wasm_cli_args(
    args: Vec<String>,
) -> Result<(Vec<String>, Vec<WasmCliSpec>, WasmExecutionLimits), WasmCliLoadError> {
    let parsed = parse_runtime_cli_args(args)?;
    Ok((parsed.passthrough_args, parsed.wasm_specs, parsed.limits))
}

fn load_and_register_specs(
    parsed: &ParsedRuntimeCliArgs,
    registry: &ModuleRegistry,
    controller: Option<&HotReloadController>,
) -> Result<(), WasmCliLoadError> {
    let runtime = Arc::clone(registry.runtime());

    for spec in &parsed.wasm_specs {
        let id_str = spec.id.as_str().to_owned();
        if registry.executor_of(&spec.id).is_some() {
            return Err(WasmCliLoadError::RegisterModule {
                id: id_str.clone(),
                source: ModuleRegistrationError::DuplicateId { id: id_str },
            });
        }
        let bytes = std::fs::read(&spec.path).map_err(|source| WasmCliLoadError::ReadArtifact {
            id: id_str.clone(),
            path: spec.path.clone(),
            source,
        })?;
        let descriptor =
            ModuleDescriptor::new(&id_str, spec.version, &id_str).map_err(|source| {
                WasmCliLoadError::RegisterModule {
                    id: id_str.clone(),
                    source,
                }
            })?;
        let (caps, flavor, desc, hooks) = if is_wasm_component_bytes(&bytes) {
            let loaded = WasmComponentLoadedModule::load(
                descriptor,
                &bytes,
                Arc::clone(&runtime),
                parsed.limits,
            )
            .map_err(|source| WasmCliLoadError::LoadModule {
                id: id_str.clone(),
                path: spec.path.clone(),
                source,
            })?;
            let caps = loaded.capabilities().bits();
            let (d, h) = loaded.into_hooks();
            (caps, "component-wit", d, h)
        } else {
            let loaded =
                WasmLoadedModule::load(descriptor, &bytes, Arc::clone(&runtime), parsed.limits)
                    .map_err(|source| WasmCliLoadError::LoadModule {
                        id: id_str.clone(),
                        path: spec.path.clone(),
                        source,
                    })?;
            let caps = loaded.capabilities().bits();
            let (d, h) = loaded.into_hooks();
            (caps, "core-abi-v1", d, h)
        };
        runtime
            .activate_state_format(
                &spec.id,
                ExecutorKind::Wasm,
                StateFormatVersion {
                    major: 1,
                    minor: 0,
                    portable: true,
                },
            )
            .map_err(|source| WasmCliLoadError::StatePortability {
                id: id_str.clone(),
                source,
            })?;
        registry
            .upsert_module(desc, hooks)
            .map_err(|source| WasmCliLoadError::RegisterModule {
                id: id_str.clone(),
                source,
            })?;
        if let Some(ctrl) = controller {
            ctrl.track_loaded(
                spec.id.clone(),
                spec.version,
                spec.path.clone(),
                DynamicArtifactKind::Wasm,
                parsed.limits,
                &bytes,
            );
        }
        info!(
            module_id = %id_str,
            path = %spec.path.display(),
            format = flavor,
            capabilities = format_args!("0x{caps:02x}"),
            fuel_per_call = parsed.limits.fuel_per_call,
            max_memory_bytes = parsed.limits.max_memory_bytes,
            "Loaded operator Wasm module into production ModuleRegistry"
        );
    }

    for spec in &parsed.native_specs {
        let id_str = spec.id.as_str().to_owned();
        if registry.executor_of(&spec.id).is_some() {
            return Err(WasmCliLoadError::RegisterModule {
                id: id_str.clone(),
                source: ModuleRegistrationError::DuplicateId { id: id_str },
            });
        }
        let bytes = std::fs::read(&spec.path).map_err(|source| WasmCliLoadError::ReadArtifact {
            id: id_str.clone(),
            path: spec.path.clone(),
            source,
        })?;
        let descriptor =
            ModuleDescriptor::new(&id_str, spec.version, &id_str).map_err(|source| {
                WasmCliLoadError::RegisterModule {
                    id: id_str.clone(),
                    source,
                }
            })?;
        let loaded = DynamicNativeLoadedModule::load_from_bytes(
            descriptor,
            &spec.path,
            &bytes,
            Arc::clone(&runtime),
            parsed.limits,
        )
        .map_err(|source| WasmCliLoadError::LoadDynamicNative {
            id: id_str.clone(),
            path: spec.path.clone(),
            source,
        })?;
        let caps = loaded.capabilities().bits();
        runtime
            .activate_state_format(
                &spec.id,
                ExecutorKind::DynamicNative,
                StateFormatVersion {
                    major: 1,
                    minor: 0,
                    portable: true,
                },
            )
            .map_err(|source| WasmCliLoadError::StatePortability {
                id: id_str.clone(),
                source,
            })?;
        let (desc, hooks) = loaded.into_hooks();
        registry
            .upsert_module(desc, hooks)
            .map_err(|source| WasmCliLoadError::RegisterModule {
                id: id_str.clone(),
                source,
            })?;
        if let Some(ctrl) = controller {
            ctrl.track_loaded(
                spec.id.clone(),
                spec.version,
                spec.path.clone(),
                DynamicArtifactKind::DynamicNative,
                parsed.limits,
                &bytes,
            );
        }
        info!(
            module_id = %id_str,
            path = %spec.path.display(),
            capabilities = format_args!("0x{caps:02x}"),
            "Loaded operator Dynamic Native C-ABI v1 module into production ModuleRegistry"
        );
    }

    Ok(())
}

/// Extract `--wasm-module` / `--native-module` / `--module-hot-reload-secs` flags,
/// load every artifact into the shared `Arc<ModuleRegistry>`, and return a
/// [`HotReloadController`] plus remaining server arguments (`#99`).
pub fn extract_and_load_runtime_modules(
    args: Vec<String>,
    registry: Arc<ModuleRegistry>,
) -> Result<LoadedRuntimeModules, WasmCliLoadError> {
    let parsed = parse_runtime_cli_args(args)?;
    let controller = Arc::new(HotReloadController::new(Arc::clone(&registry)));
    load_and_register_specs(&parsed, &registry, Some(&controller))?;
    Ok(LoadedRuntimeModules {
        passthrough_args: parsed.passthrough_args,
        controller,
        hot_reload_interval_secs: parsed.hot_reload_interval_secs,
    })
}

/// Extract `--wasm-module` / `--native-module` flags from `args`, validate and
/// register every guest into `registry` before startup, and return remaining
/// server arguments.
pub fn extract_and_load_cli_modules(
    args: Vec<String>,
    registry: &mut ModuleRegistry,
) -> Result<Vec<String>, WasmCliLoadError> {
    let parsed = parse_runtime_cli_args(args)?;
    load_and_register_specs(&parsed, registry, None)?;
    Ok(parsed.passthrough_args)
}

fn parse_spec(raw: &str) -> Result<WasmCliSpec, WasmCliLoadError> {
    let Some((id_part, path_part)) = raw.split_once('=') else {
        return Err(WasmCliLoadError::InvalidSpec(raw.to_owned()));
    };
    if id_part.is_empty() || path_part.is_empty() {
        return Err(WasmCliLoadError::InvalidSpec(raw.to_owned()));
    }
    let id = ModuleId::new(id_part).map_err(|source| WasmCliLoadError::InvalidModuleId {
        spec: raw.to_owned(),
        source,
    })?;
    Ok(WasmCliSpec {
        id,
        version: ModuleVersion {
            major: 1,
            minor: 0,
            patch: 0,
        },
        path: PathBuf::from(path_part),
    })
}

fn parse_u64(flag: &'static str, raw: &str) -> Result<u64, WasmCliLoadError> {
    raw.parse::<u64>()
        .map_err(|_| WasmCliLoadError::InvalidLimit {
            flag,
            value: raw.to_owned(),
        })
}

fn parse_nonzero_u64(flag: &'static str, raw: &str) -> Result<u64, WasmCliLoadError> {
    match raw.parse::<u64>() {
        Ok(value) if value > 0 => Ok(value),
        _ => Err(WasmCliLoadError::InvalidLimit {
            flag,
            value: raw.to_owned(),
        }),
    }
}

fn parse_nonzero_usize(flag: &'static str, raw: &str) -> Result<usize, WasmCliLoadError> {
    match raw.parse::<usize>() {
        Ok(value) if value > 0 => Ok(value),
        _ => Err(WasmCliLoadError::InvalidLimit {
            flag,
            value: raw.to_owned(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_module_api::{
        HookFamily, ModuleHooks, PlayerLoginSnapshot, XpGainSnapshot, XpGainSource,
        XpPolicyContribution, XpPolicyModule,
    };

    // FlatBonus(40) => (2 << 32) | 40 = 8589934632
    const VALID_WAT: &str = r#"
        (module
            (import "rustycore" "host_emit_self_message" (func $emit (param i32 i32) (result i32)))
            (memory (export "memory") 1)
            (data (i32.const 0) "Hello from CLI Wasm!")
            (func (export "rustycore_abi_version") (result i32) (i32.const 1))
            (func (export "rustycore_capabilities") (result i32) (i32.const 3))
            (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64)
                (i64.const 8589934632))
            (func (export "rustycore_on_player_login") (param i64 i32 i32 i32) (result i32)
                (drop (call $emit (i32.const 0) (i32.const 20)))
                (i32.const 0))
        )
    "#;

    struct DummyNativeXp;
    impl XpPolicyModule for DummyNativeXp {
        fn on_xp_gain(&self, _snapshot: &XpGainSnapshot) -> XpPolicyContribution {
            XpPolicyContribution::FlatBonus(10)
        }
    }

    fn write_temp_wat(name: &str, body: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rustycore-wasm-loader-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        let path = dir.join(name);
        std::fs::write(&path, body.as_bytes()).expect("write wat fixture");
        path
    }

    #[test]
    fn parse_cli_args_preserves_unrelated_server_flags() {
        let args = vec![
            "--config-dir".to_owned(),
            "/etc/qa".to_owned(),
            "--wasm-module".to_owned(),
            "demo.xp=/tmp/a.wasm".to_owned(),
            "--wasm-fuel=12345".to_owned(),
            "--wasm-memory-bytes".to_owned(),
            "2097152".to_owned(),
            "--extra-flag".to_owned(),
        ];

        let (passthrough, specs, limits) = parse_wasm_cli_args(args).expect("parse ok");
        assert_eq!(passthrough, vec!["--config-dir", "/etc/qa", "--extra-flag"]);
        assert_eq!(specs.len(), 1);
        assert_eq!(specs[0].id.as_str(), "demo.xp");
        assert_eq!(specs[0].path, PathBuf::from("/tmp/a.wasm"));
        assert_eq!(limits.fuel_per_call, 12_345);
        assert_eq!(limits.max_memory_bytes, 2_097_152);
    }

    #[test]
    fn parse_cli_args_rejects_malformed_specs_and_zero_limits() {
        assert!(matches!(
            parse_wasm_cli_args(vec!["--wasm-module".to_owned()]),
            Err(WasmCliLoadError::MissingFlagValue("--wasm-module"))
        ));
        assert!(matches!(
            parse_wasm_cli_args(vec!["--wasm-module=missing_equals".to_owned()]),
            Err(WasmCliLoadError::InvalidSpec(_))
        ));
        assert!(matches!(
            parse_wasm_cli_args(vec!["--wasm-module=BAD_ID=/tmp/x.wasm".to_owned()]),
            Err(WasmCliLoadError::InvalidModuleId { .. })
        ));
        assert!(matches!(
            parse_wasm_cli_args(vec!["--wasm-fuel=0".to_owned()]),
            Err(WasmCliLoadError::InvalidLimit {
                flag: "--wasm-fuel",
                ..
            })
        ));
    }

    #[test]
    fn extract_and_load_registers_wasm_into_production_registry_and_rejects_duplicate_native_id() {
        let wat_path = write_temp_wat("valid_cli_guest.wat", VALID_WAT);
        let mut registry = ModuleRegistry::new();
        registry
            .register_module(
                ModuleDescriptor::new(
                    "native.xp",
                    ModuleVersion {
                        major: 1,
                        minor: 0,
                        patch: 0,
                    },
                    "Native XP",
                )
                .expect("descriptor"),
                ModuleHooks::new().xp_policy(Arc::new(DummyNativeXp)),
            )
            .expect("register native module");

        let passthrough = extract_and_load_cli_modules(
            vec![
                "--config-dir".to_owned(),
                "/etc/qa".to_owned(),
                format!("--wasm-module=wasm.xp={}", wat_path.display()),
            ],
            &mut registry,
        )
        .expect("load valid cli wasm");

        assert_eq!(passthrough, vec!["--config-dir", "/etc/qa"]);
        assert!(registry.handles(HookFamily::XpPolicy));
        assert!(registry.handles(HookFamily::PlayerLogin));

        let xp_res = registry
            .dispatch_xp_gain_policy(&XpGainSnapshot {
                player_guid: wow_module_api::ObjectGuid::create_player(1, 7),
                level: 10,
                base_xp: 100,
                source: XpGainSource::Quest,
            })
            .expect("xp policy dispatch");
        // Native +10 plus Wasm +40 = 150.
        assert_eq!(xp_res.final_xp, 150);

        let login_res = registry
            .dispatch_player_login(&PlayerLoginSnapshot {
                guid: wow_module_api::ObjectGuid::create_player(1, 7),
                name: "Tester".to_owned(),
                race: 1,
                class: 2,
                level: 10,
                map_id: 0,
                first_login: true,
            })
            .expect("player login dispatch");
        assert_eq!(login_res.iter().count(), 1);

        // Duplicate ModuleId against already-registered native module must fail before startup.
        let dup = extract_and_load_cli_modules(
            vec![format!("--wasm-module=native.xp={}", wat_path.display())],
            &mut registry,
        );
        assert!(matches!(dup, Err(WasmCliLoadError::RegisterModule { .. })));

        let _ = std::fs::remove_file(wat_path);
    }

    #[test]
    fn cli_wasm_shares_canonical_registry_runtime_and_enforces_state_portability() {
        const STATEFUL_WAT: &str = r#"
            (module
                (import "rustycore" "host_state_set_u64" (func $set (param i32 i32 i64) (result i32)))
                (memory (export "memory") 1)
                (data (i32.const 0) "logins")
                (func (export "rustycore_abi_version") (result i32) (i32.const 1))
                (func (export "rustycore_capabilities") (result i32) (i32.const 2))
                (func (export "rustycore_on_player_login") (param i64 i32 i32 i32) (result i32)
                    (call $set (i32.const 0) (i32.const 6) (i64.const 9)))
            )
        "#;

        let wat_path = write_temp_wat("stateful_cli_guest.wat", STATEFUL_WAT);
        let mut registry = ModuleRegistry::new();
        let mod_id = ModuleId::new("stateful.wasm").expect("valid id");
        let key = wow_module_api::StateKey::new("logins").expect("valid key");
        let char_scope = wow_module_api::StateScope::Character(42);

        // 1. CLI-loaded Wasm writes directly into registry.runtime() (single canonical authority).
        let _ = extract_and_load_cli_modules(
            vec![format!(
                "--wasm-module=stateful.wasm={}",
                wat_path.display()
            )],
            &mut registry,
        )
        .expect("load stateful cli wasm");
        let _ = registry
            .dispatch_player_login(&PlayerLoginSnapshot {
                guid: wow_module_api::ObjectGuid::create_player(1, 42),
                name: "Tester".to_owned(),
                race: 1,
                class: 2,
                level: 10,
                map_id: 0,
                first_login: false,
            })
            .expect("login dispatch");
        assert_eq!(
            registry.runtime().get_state(&mod_id, &char_scope, &key),
            Ok(Some(wow_module_api::StateValue::U64(9)))
        );

        // 2. Switching a NativeOnly-formatted module to Wasm fails closed before activation,
        // retaining prior stored state untouched.
        let native_only_id = ModuleId::new("native.bound").expect("valid id");
        registry
            .runtime()
            .activate_state_format(
                &native_only_id,
                ExecutorKind::Native,
                StateFormatVersion {
                    major: 1,
                    minor: 0,
                    portable: false,
                },
            )
            .expect("seed native-only format");
        registry
            .runtime()
            .set_state(
                &native_only_id,
                char_scope,
                key.clone(),
                wow_module_api::StateValue::U64(777),
            )
            .expect("seed native state");
        let err = extract_and_load_cli_modules(
            vec![format!("--wasm-module=native.bound={}", wat_path.display())],
            &mut registry,
        )
        .expect_err("NativeOnly -> Wasm switch must reject before activation");
        assert!(matches!(err, WasmCliLoadError::StatePortability { .. }));
        assert!(registry.executor_of(&native_only_id).is_none());
        assert_eq!(
            registry
                .runtime()
                .get_state(&native_only_id, &char_scope, &key),
            Ok(Some(wow_module_api::StateValue::U64(777)))
        );

        let _ = std::fs::remove_file(wat_path);
    }

    #[test]
    fn cli_wasm_artifact_v1_to_v2_restart_disable_reenable_lifecycle() {
        // v1: FlatBonus(40) => (2 << 32) | 40 = 8589934632
        // v2: FlatBonus(75) => (2 << 32) | 75 = 8589934667
        const V2_WAT: &str = r#"
            (module
                (memory (export "memory") 1)
                (func (export "rustycore_abi_version") (result i32) (i32.const 1))
                (func (export "rustycore_capabilities") (result i32) (i32.const 1))
                (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64)
                    (i64.const 8589934667))
            )
        "#;
        let v1_path = write_temp_wat("lifecycle_xp_v1.wat", VALID_WAT);
        let v2_path = write_temp_wat("lifecycle_xp_v2.wat", V2_WAT);
        let snapshot = XpGainSnapshot {
            player_guid: wow_module_api::ObjectGuid::create_player(1, 7),
            level: 10,
            base_xp: 100,
            source: XpGainSource::Quest,
        };

        // Boot 1: Wasm v1 (+40 XP).
        let mut reg_v1 = ModuleRegistry::new();
        let _ = extract_and_load_cli_modules(
            vec![format!("--wasm-module=seasonal.xp={}", v1_path.display())],
            &mut reg_v1,
        )
        .expect("boot v1");
        assert_eq!(
            reg_v1.dispatch_xp_gain_policy(&snapshot).unwrap().final_xp,
            140
        );

        // Boot 2 (restart): upgrade artifact v1 -> v2 (+75 XP) without rebuilding core.
        let mut reg_v2 = ModuleRegistry::new();
        let _ = extract_and_load_cli_modules(
            vec![format!("--wasm-module=seasonal.xp={}", v2_path.display())],
            &mut reg_v2,
        )
        .expect("boot v2");
        assert_eq!(
            reg_v2.dispatch_xp_gain_policy(&snapshot).unwrap().final_xp,
            175
        );

        // Boot 3 (disable): restart without --wasm-module preserves exact base XP (100).
        let mut reg_disabled = ModuleRegistry::new();
        let _ = extract_and_load_cli_modules(Vec::new(), &mut reg_disabled).expect("boot disabled");
        assert!(!reg_disabled.handles(HookFamily::XpPolicy));
        assert_eq!(
            reg_disabled
                .dispatch_xp_gain_policy(&snapshot)
                .unwrap()
                .final_xp,
            100
        );

        // Boot 4 (re-enable): reload v2 cleanly.
        let mut reg_reenabled = ModuleRegistry::new();
        let _ = extract_and_load_cli_modules(
            vec![format!("--wasm-module=seasonal.xp={}", v2_path.display())],
            &mut reg_reenabled,
        )
        .expect("boot re-enabled");
        assert_eq!(
            reg_reenabled
                .dispatch_xp_gain_policy(&snapshot)
                .unwrap()
                .final_xp,
            175
        );

        let _ = std::fs::remove_file(v1_path);
        let _ = std::fs::remove_file(v2_path);
    }
}
