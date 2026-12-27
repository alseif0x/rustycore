// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Conformance suite for `#583` M4 optional Wasmtime Core Wasm executor:
//! - Real `wasm32-unknown-unknown` Rust guest compilation and execution,
//! - C-ABI Core Wasm guest parity and stateful login counter,
//! - Mixed Native + Rust-Wasm + C-Wasm composition in one `ModuleRegistry`,
//! - Invalid ABI/capabilities/WASI import/missing export rejections,
//! - Fuel, linear-memory, action-count limits and trap isolation,
//! - Duplicate ID & exclusive XP policy conflicts across executors,
//! - Artifact v1 -> v2 upgrade with `StateFormatVersion` portability check.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

use wow_module_api::{
    ChatDecision, ChatKind, ChatMessageSnapshot, ExecutorKind, HookFamily, ModuleDescriptor,
    ModuleHooks, ModuleId, ModuleRegistrationError, ModuleRegistry, ModuleVersion,
    NotificationEffect, ObjectGuid, PlayerLoginSnapshot, StateFormatVersion, StateKey,
    StatePortabilityError, StateScope, StateValue, XpGainSnapshot, XpGainSource,
    XpPolicyContribution, XpPolicyModule,
};
use wow_module_wasm::{WasmExecutionLimits, WasmLoadedModule, WasmModuleError};

fn desc(id: &str, minor: u16) -> ModuleDescriptor {
    ModuleDescriptor::new(
        id,
        ModuleVersion {
            major: 1,
            minor,
            patch: 0,
        },
        id,
    )
    .expect("valid descriptor")
}

struct NativeXpFlat {
    bonus: i32,
    exclusive: bool,
}

impl XpPolicyModule for NativeXpFlat {
    fn is_exclusive_xp_policy(&self) -> bool {
        self.exclusive
    }

    fn on_xp_gain(&self, _snapshot: &XpGainSnapshot) -> XpPolicyContribution {
        XpPolicyContribution::FlatBonus(self.bonus)
    }
}

/// Core Wasm module implementing `guests/c_xp_policy_guest.c` ABI v1 semantics:
/// +25 flat XP bonus + stateful `login.count` counter + self greeting.
const C_ABI_GUEST_WAT: &str = r#"
(module
  (import "rustycore" "host_emit_self_message" (func $emit (param i32 i32) (result i32)))
  (import "rustycore" "host_state_get_u64" (func $get (param i32 i32) (result i64)))
  (import "rustycore" "host_state_set_u64" (func $set (param i32 i32 i64) (result i32)))
  (memory (export "memory") 1)
  (data (i32.const 0) "login.count")
  (data (i32.const 32) "Welcome from C Wasm guest!")

  (func (export "rustycore_abi_version") (result i32)
    (i32.const 1))

  (func (export "rustycore_capabilities") (result i32)
    (i32.const 3)) ;; CAP_XP_POLICY (1) | CAP_PLAYER_LOGIN (2)

  (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64)
    ;; FlatBonus(25) => (2 << 32) | 25 = 8589934617
    (i64.const 8589934617))

  (func (export "rustycore_on_player_login") (param i64 i32 i32 i32) (result i32)
    (local $prev i64)
    (local $next i64)
    (local.set $prev (call $get (i32.const 0) (i32.const 11)))
    (if (i64.lt_s (local.get $prev) (i64.const 0))
      (then (local.set $next (i64.const 1)))
      (else (local.set $next (i64.add (local.get $prev) (i64.const 1)))))
    (drop (call $set (i32.const 0) (i32.const 11) (local.get $next)))
    (drop (call $emit (i32.const 32) (i32.const 26)))
    (i32.const 0))
)
"#;

fn compile_rust_wasm_guest() -> Vec<u8> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest_dir.join("guests/rust_xp_policy_guest.rs");
    let out = std::env::temp_dir().join(format!(
        "rustycore_rust_xp_guest_{}.wasm",
        std::process::id()
    ));
    let status = Command::new("rustc")
        .args([
            "--edition=2024",
            "--target=wasm32-unknown-unknown",
            "--crate-type=cdylib",
            "-O",
        ])
        .arg(&src)
        .arg("-o")
        .arg(&out)
        .status()
        .expect("invoke rustc for wasm32-unknown-unknown");
    assert!(
        status.success(),
        "rustc wasm32-unknown-unknown build failed"
    );
    let bytes = std::fs::read(&out).expect("read compiled wasm guest");
    let _ = std::fs::remove_file(&out);
    bytes
}

fn compile_c_wasm_guest_if_clang_available() -> Option<Vec<u8>> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_ID: AtomicU64 = AtomicU64::new(0);
    let seq = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src = manifest_dir.join("guests/c_xp_policy_guest.c");
    let include_dir = manifest_dir.join("include");
    let out = std::env::temp_dir().join(format!(
        "rustycore_c_xp_guest_{}_{}.wasm",
        std::process::id(),
        seq
    ));
    let output = Command::new("clang")
        .args([
            "--target=wasm32-unknown-unknown",
            "-O2",
            "-nostdlib",
            "-ffreestanding",
            "-Wl,--no-entry",
            "-Wl,--export-all",
            "-I",
        ])
        .arg(&include_dir)
        .arg("-o")
        .arg(&out)
        .arg(&src)
        .output()
        .ok()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        if stderr.contains("wasm-ld") || stderr.contains("unable to execute command") {
            return None;
        }
        panic!(
            "clang wasm32-unknown-unknown build failed (status={}): {}",
            output.status, stderr
        );
    }
    let bytes = std::fs::read(&out).expect("read compiled C wasm guest");
    let _ = std::fs::remove_file(&out);
    assert!(
        bytes.starts_with(b"\0asm"),
        "compiled C guest must emit binary Core Wasm"
    );
    Some(bytes)
}

#[test]
fn mixed_native_rust_wasm_and_c_wasm_compose_deterministically_with_state() {
    let rust_wasm = compile_rust_wasm_guest();
    let c_wasm_bytes = compile_c_wasm_guest_if_clang_available()
        .unwrap_or_else(|| C_ABI_GUEST_WAT.as_bytes().to_vec());

    let mut registry = ModuleRegistry::new();
    let runtime = Arc::clone(registry.runtime());

    // Register in non-sorted order to prove deterministic ModuleId composition:
    // 1. mod.a_rust_wasm (Rust wasm32): MultiplyPercent(150) -> 200 * 150% = 300
    // 2. mod.b_c_wasm (C ABI wasm, compiled directly via clang when present): FlatBonus(+25) -> 325
    // 3. mod.c_native (Native Rust): FlatBonus(+10) -> 335
    WasmLoadedModule::load(
        desc("mod.b_c_wasm", 0),
        &c_wasm_bytes,
        Arc::clone(&runtime),
        WasmExecutionLimits::default(),
    )
    .unwrap()
    .register_into(&mut registry)
    .unwrap();

    registry
        .register_module(
            desc("mod.c_native", 0),
            ModuleHooks::new()
                .executor(ExecutorKind::Native)
                .xp_policy(Arc::new(NativeXpFlat {
                    bonus: 10,
                    exclusive: false,
                })),
        )
        .unwrap();

    WasmLoadedModule::load(
        desc("mod.a_rust_wasm", 0),
        &rust_wasm,
        Arc::clone(&runtime),
        WasmExecutionLimits::default(),
    )
    .unwrap()
    .register_into(&mut registry)
    .unwrap();

    assert_eq!(
        registry.executor_of(&ModuleId::new("mod.a_rust_wasm").unwrap()),
        Some(ExecutorKind::Wasm)
    );
    assert_eq!(
        registry.executor_of(&ModuleId::new("mod.b_c_wasm").unwrap()),
        Some(ExecutorKind::Wasm)
    );
    assert_eq!(
        registry.executor_of(&ModuleId::new("mod.c_native").unwrap()),
        Some(ExecutorKind::Native)
    );

    // XP policy composition across all 3 executors in ModuleId order.
    let xp_res = registry
        .dispatch_xp_gain_policy(&XpGainSnapshot {
            player_guid: ObjectGuid::create_player(1, 50),
            level: 60,
            base_xp: 200,
            source: XpGainSource::Kill,
        })
        .unwrap();
    assert_eq!(xp_res.final_xp, 335);
    assert_eq!(xp_res.trace.len(), 3);
    assert_eq!(xp_res.trace[0].module_id.as_str(), "mod.a_rust_wasm");
    assert_eq!(xp_res.trace[0].resulting_xp, 300);
    assert_eq!(xp_res.trace[1].module_id.as_str(), "mod.b_c_wasm");
    assert_eq!(xp_res.trace[1].resulting_xp, 325);
    assert_eq!(xp_res.trace[2].module_id.as_str(), "mod.c_native");
    assert_eq!(xp_res.trace[2].resulting_xp, 335);

    // Player login runs both Wasm guests, emitting greetings and incrementing isolated Character state.
    let login = PlayerLoginSnapshot {
        guid: ObjectGuid::create_player(1, 50),
        name: "WasmTester".to_owned(),
        race: 1,
        class: 1,
        level: 60,
        map_id: 0,
        first_login: true,
    };
    let batch1 = registry.dispatch_player_login(&login).unwrap();
    let messages1: Vec<&str> = batch1
        .iter()
        .map(|(_, eff)| match eff {
            NotificationEffect::SendSystemMessageSelf { text } => text.as_str(),
        })
        .collect();
    assert_eq!(
        messages1,
        vec![
            "Welcome from Rust Wasm guest!",
            "Welcome from C Wasm guest!",
        ]
    );
    let _ = registry.dispatch_player_login(&login).unwrap();

    // Both modules maintain strictly isolated durable login.count = 2.
    let key = StateKey::new("login.count").unwrap();
    let scope = StateScope::Character(50);
    assert_eq!(
        runtime.get_state(&ModuleId::new("mod.a_rust_wasm").unwrap(), &scope, &key),
        Ok(Some(StateValue::U64(2)))
    );
    assert_eq!(
        runtime.get_state(&ModuleId::new("mod.b_c_wasm").unwrap(), &scope, &key),
        Ok(Some(StateValue::U64(2)))
    );
}

#[test]
fn rejects_invalid_abi_capabilities_wasi_imports_missing_exports_and_cross_executor_conflicts() {
    let mut registry = ModuleRegistry::new();
    let runtime = Arc::clone(registry.runtime());

    // 1. Unauthorized WASI import rejected fail-closed.
    let wasi_wat = r#"
    (module
      (import "wasi_snapshot_preview1" "fd_write" (func (param i32 i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 1))
      (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64) (i64.const 0))
    )"#;
    assert!(matches!(
        WasmLoadedModule::load(
            desc("bad.wasi", 0),
            wasi_wat.as_bytes(),
            Arc::clone(&runtime),
            WasmExecutionLimits::default(),
        ),
        Err(WasmModuleError::UnauthorizedImport { ref module, .. }) if module == "wasi_snapshot_preview1"
    ));

    // 2. Wrong ABI version rejected fail-closed.
    let bad_abi_wat = r#"
    (module
      (memory (export "memory") 1)
      (func (export "rustycore_abi_version") (result i32) (i32.const 2))
      (func (export "rustycore_capabilities") (result i32) (i32.const 1))
      (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64) (i64.const 0))
    )"#;
    assert!(matches!(
        WasmLoadedModule::load(
            desc("bad.abi", 0),
            bad_abi_wat.as_bytes(),
            Arc::clone(&runtime),
            WasmExecutionLimits::default(),
        ),
        Err(WasmModuleError::UnsupportedAbiVersion {
            expected: 1,
            actual: 2
        })
    ));

    // 3. Unknown capability bit rejected fail-closed.
    let bad_cap_wat = r#"
    (module
      (memory (export "memory") 1)
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 128))
    )"#;
    assert!(matches!(
        WasmLoadedModule::load(
            desc("bad.cap", 0),
            bad_cap_wat.as_bytes(),
            Arc::clone(&runtime),
            WasmExecutionLimits::default(),
        ),
        Err(WasmModuleError::InvalidCapabilities(128))
    ));

    // 4. Missing declared export rejected fail-closed.
    let missing_export_wat = r#"
    (module
      (memory (export "memory") 1)
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 1))
    )"#;
    assert!(matches!(
        WasmLoadedModule::load(
            desc("bad.export", 0),
            missing_export_wat.as_bytes(),
            Arc::clone(&runtime),
            WasmExecutionLimits::default(),
        ),
        Err(WasmModuleError::MissingExport("rustycore_on_xp_gain"))
    ));

    // 5. Exclusive XP policy conflict and duplicate ModuleId across Native & Wasm.
    registry
        .register_module(
            desc("xp.owner", 0),
            ModuleHooks::new()
                .executor(ExecutorKind::Native)
                .xp_policy(Arc::new(NativeXpFlat {
                    bonus: 5,
                    exclusive: true,
                })),
        )
        .unwrap();

    let exclusive_wasm_wat = r#"
    (module
      (memory (export "memory") 1)
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 9)) ;; XP_POLICY | XP_EXCLUSIVE
      (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64) (i64.const 0))
    )"#;
    assert_eq!(
        WasmLoadedModule::load(
            desc("xp.owner", 0),
            exclusive_wasm_wat.as_bytes(),
            Arc::clone(&runtime),
            WasmExecutionLimits::default(),
        )
        .unwrap()
        .register_into(&mut registry),
        Err(ModuleRegistrationError::DuplicateId {
            id: "xp.owner".to_owned(),
        })
    );
    assert_eq!(
        WasmLoadedModule::load(
            desc("xp.wasm_rival", 0),
            exclusive_wasm_wat.as_bytes(),
            Arc::clone(&runtime),
            WasmExecutionLimits::default(),
        )
        .unwrap()
        .register_into(&mut registry),
        Err(ModuleRegistrationError::ExclusivePolicyConflict {
            family: HookFamily::XpPolicy,
            existing: "xp.owner".to_owned(),
            incoming: "xp.wasm_rival".to_owned(),
        })
    );
}

#[test]
fn enforces_fuel_memory_action_limits_and_isolates_trapping_guests() {
    let mut registry = ModuleRegistry::new();
    let runtime = Arc::clone(registry.runtime());
    let tight_limits = WasmExecutionLimits {
        fuel_per_call: 2_000,
        max_memory_bytes: 64 * 1024, // 1 Wasm page (64 KiB)
        max_actions_per_call: 2,
        max_message_bytes: 64,
    };

    // Infinite-loop guest runs out of fuel -> trapped & disabled while sibling survives.
    let fuel_hog_wat = r#"
    (module
      (memory (export "memory") 1)
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 1))
      (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64)
        (loop $spin (br $spin))
        (i64.const 0))
    )"#;
    WasmLoadedModule::load(
        desc("mod.a_fuel_hog", 0),
        fuel_hog_wat.as_bytes(),
        Arc::clone(&runtime),
        tight_limits,
    )
    .unwrap()
    .register_into(&mut registry)
    .unwrap();

    // Sibling healthy native module still runs cleanly.
    registry
        .register_module(
            desc("mod.b_healthy", 0),
            ModuleHooks::new().xp_policy(Arc::new(NativeXpFlat {
                bonus: 40,
                exclusive: false,
            })),
        )
        .unwrap();

    // Guest that queues one message then traps -> uncommitted partial message is discarded!
    let trap_after_emit_wat = r#"
    (module
      (import "rustycore" "host_emit_self_message" (func $emit (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "should-not-deliver")
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 2))
      (func (export "rustycore_on_player_login") (param i64 i32 i32 i32) (result i32)
        (drop (call $emit (i32.const 0) (i32.const 18)))
        (unreachable))
    )"#;
    WasmLoadedModule::load(
        desc("mod.c_trap_login", 0),
        trap_after_emit_wat.as_bytes(),
        Arc::clone(&runtime),
        tight_limits,
    )
    .unwrap()
    .register_into(&mut registry)
    .unwrap();

    // Action-spammer guest tries 5 messages under max_actions_per_call=2 -> only 2 accepted.
    let action_spam_wat = r#"
    (module
      (import "rustycore" "host_emit_self_message" (func $emit (param i32 i32) (result i32)))
      (memory (export "memory") 1)
      (data (i32.const 0) "ping")
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 2))
      (func (export "rustycore_on_player_login") (param i64 i32 i32 i32) (result i32)
        (drop (call $emit (i32.const 0) (i32.const 4)))
        (drop (call $emit (i32.const 0) (i32.const 4)))
        (drop (call $emit (i32.const 0) (i32.const 4)))
        (drop (call $emit (i32.const 0) (i32.const 4)))
        (drop (call $emit (i32.const 0) (i32.const 4)))
        (i32.const 0))
    )"#;
    WasmLoadedModule::load(
        desc("mod.d_spammer", 0),
        action_spam_wat.as_bytes(),
        Arc::clone(&runtime),
        tight_limits,
    )
    .unwrap()
    .register_into(&mut registry)
    .unwrap();

    // Memory-limit guest requests 2 pages (128 KiB) under 64 KiB cap -> rejected at load!
    let mem_hog_wat = r#"
    (module
      (memory (export "memory") 2)
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 4))
      (func (export "rustycore_on_chat_message") (param i64 i32 i32) (result i32) (i32.const 0))
    )"#;
    assert!(matches!(
        WasmLoadedModule::load(
            desc("mod.e_mem_hog", 0),
            mem_hog_wat.as_bytes(),
            Arc::clone(&runtime),
            tight_limits,
        ),
        Err(WasmModuleError::InitTrap(_))
    ));

    // Chat decision Wasm guest denying messages > 10 bytes.
    let chat_guard_wat = r#"
    (module
      (memory (export "memory") 1)
      (func (export "rustycore_abi_version") (result i32) (i32.const 1))
      (func (export "rustycore_capabilities") (result i32) (i32.const 4))
      (func (export "rustycore_on_chat_message") (param i64 i32 i32) (result i32)
        (if (result i32) (i32.gt_s (local.get 2) (i32.const 10))
          (then (i32.const 1))
          (else (i32.const 0))))
    )"#;
    WasmLoadedModule::load(
        desc("mod.f_chat", 0),
        chat_guard_wat.as_bytes(),
        Arc::clone(&runtime),
        tight_limits,
    )
    .unwrap()
    .register_into(&mut registry)
    .unwrap();

    // Execute XP policy: fuel hog trapped & disabled, sibling native adds +40.
    let xp_res = registry
        .dispatch_xp_gain_policy(&XpGainSnapshot {
            player_guid: ObjectGuid::create_player(1, 77),
            level: 20,
            base_xp: 100,
            source: XpGainSource::Quest,
        })
        .unwrap();
    assert_eq!(xp_res.final_xp, 140);
    assert_eq!(
        xp_res.disabled,
        vec![ModuleId::new("mod.a_fuel_hog").unwrap()]
    );
    assert!(registry.is_disabled(&ModuleId::new("mod.a_fuel_hog").unwrap()));

    // Execute player login: trap_login discarded & disabled, spammer capped at 2 messages.
    let login_outcome = registry.dispatch_player_login_outcome(&PlayerLoginSnapshot {
        guid: ObjectGuid::create_player(1, 77),
        name: "Guard".to_owned(),
        race: 1,
        class: 1,
        level: 20,
        map_id: 0,
        first_login: false,
    });
    assert_eq!(
        login_outcome.disabled,
        vec![ModuleId::new("mod.c_trap_login").unwrap()]
    );
    let effects = login_outcome.effects.unwrap();
    assert_eq!(effects.len(), 2);

    // Chat guard allows short text and denies >10 byte text.
    let allow = registry.dispatch_chat_message(&ChatMessageSnapshot::new(
        ObjectGuid::create_player(1, 77),
        ChatKind::Say,
        0,
        "hi".to_owned(),
        None,
    ));
    assert_eq!(allow.decision, ChatDecision::Allow);
    let deny = registry.dispatch_chat_message(&ChatMessageSnapshot::new(
        ObjectGuid::create_player(1, 77),
        ChatKind::Say,
        0,
        "this message is too long".to_owned(),
        None,
    ));
    assert_eq!(deny.decision, ChatDecision::Deny);
    assert_eq!(deny.denied_by, Some(ModuleId::new("mod.f_chat").unwrap()));
}

#[test]
fn wasm_artifact_upgrade_v1_to_v2_and_portability_gate() {
    let registry = ModuleRegistry::new();
    let runtime = Arc::clone(registry.runtime());
    let id = ModuleId::new("mod.upgradeable").unwrap();

    // v1 portable Wasm activates cleanly and upgrades to v2 (minor 1 -> 2), rejecting major jump.
    runtime
        .activate_state_format(
            &id,
            ExecutorKind::Wasm,
            StateFormatVersion {
                major: 1,
                minor: 0,
                portable: true,
            },
        )
        .unwrap();
    runtime
        .activate_state_format(
            &id,
            ExecutorKind::Wasm,
            StateFormatVersion {
                major: 1,
                minor: 1,
                portable: true,
            },
        )
        .unwrap();
    // Portable switch back to Native succeeds without losing durable state.
    runtime
        .activate_state_format(
            &id,
            ExecutorKind::Native,
            StateFormatVersion {
                major: 1,
                minor: 1,
                portable: true,
            },
        )
        .unwrap();
    // Incompatible major bump rejected fail-closed.
    assert!(matches!(
        runtime.activate_state_format(
            &id,
            ExecutorKind::Wasm,
            StateFormatVersion {
                major: 2,
                minor: 0,
                portable: true,
            },
        ),
        Err(StatePortabilityError::IncompatibleStateVersion { .. })
    ));
}

#[test]
fn clang_compiled_c_wasm_guest_matches_abi_v1_contract() {
    let Some(c_wasm) = compile_c_wasm_guest_if_clang_available() else {
        eprintln!(
            "skipping direct clang C-to-wasm32 parity check: clang/wasm-ld not installed on host"
        );
        return;
    };

    let mut registry = ModuleRegistry::new();
    let runtime = Arc::clone(registry.runtime());
    WasmLoadedModule::load(
        desc("mod.clang_c_guest", 0),
        &c_wasm,
        Arc::clone(&runtime),
        WasmExecutionLimits::default(),
    )
    .expect("clang-compiled C guest must satisfy Core Wasm ABI v1")
    .register_into(&mut registry)
    .expect("register clang-compiled C guest");

    let xp_res = registry
        .dispatch_xp_gain_policy(&XpGainSnapshot {
            player_guid: ObjectGuid::create_player(1, 42),
            level: 20,
            base_xp: 200,
            source: XpGainSource::Kill,
        })
        .expect("dispatch_xp_gain_policy on clang-compiled C guest");
    assert_eq!(xp_res.final_xp, 225);

    let login = PlayerLoginSnapshot {
        guid: ObjectGuid::create_player(1, 42),
        name: "ClangGuestTester".to_owned(),
        race: 1,
        class: 1,
        level: 20,
        map_id: 0,
        first_login: true,
    };
    let batch1 = registry.dispatch_player_login(&login).unwrap();
    let messages1: Vec<&str> = batch1
        .iter()
        .map(|(_, eff)| match eff {
            NotificationEffect::SendSystemMessageSelf { text } => text.as_str(),
        })
        .collect();
    assert_eq!(messages1, vec!["Welcome from C Wasm guest!"]);

    let batch2 = registry.dispatch_player_login(&login).unwrap();
    let messages2: Vec<&str> = batch2
        .iter()
        .map(|(_, eff)| match eff {
            NotificationEffect::SendSystemMessageSelf { text } => text.as_str(),
        })
        .collect();
    assert_eq!(messages2, vec!["Welcome from C Wasm guest!"]);

    let stored = runtime.get_state(
        &ModuleId::new("mod.clang_c_guest").unwrap(),
        &StateScope::Character(42),
        &StateKey::new("login.count").unwrap(),
    );
    assert_eq!(stored, Ok(Some(StateValue::U64(2))));
    eprintln!(
        "verified direct clang C-to-wasm32 guest ({} bytes): xp=225, login.count=2",
        c_wasm.len()
    );
}

#[test]
fn scaffolded_rust_and_c_wasm_templates_build_and_execute_end_to_end() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_path_buf();
    let cli = repo_root.join("tools/modules/rustycore-module");
    let temp_root = std::env::temp_dir().join(format!(
        "rustycore-wasm-scaffold-e2e-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_root);
    std::fs::create_dir_all(&temp_root).expect("create temp dir");

    let rust_dir = temp_root.join("scaffold_rust_guest");
    let c_dir = temp_root.join("scaffold_c_guest");

    let new_rust = Command::new("python3")
        .arg(&cli)
        .args([
            "new",
            "mod.a_scaffold_rust",
            "--template",
            "rust-wasm",
            "--display-name",
            "Scaffold Rust",
            "--out-dir",
        ])
        .arg(&rust_dir)
        .output()
        .expect("run rustycore-module new rust-wasm");
    assert!(
        new_rust.status.success(),
        "new rust-wasm failed: {}",
        String::from_utf8_lossy(&new_rust.stderr)
    );

    let build_rust = Command::new("python3")
        .arg(&cli)
        .arg("build-wasm")
        .arg(&rust_dir)
        .output()
        .expect("run rustycore-module build-wasm rust");
    assert!(
        build_rust.status.success(),
        "build-wasm rust failed: {}",
        String::from_utf8_lossy(&build_rust.stderr)
    );
    let rust_artifact = rust_dir.join("dist/mod_a_scaffold_rust.wasm");
    assert!(rust_artifact.is_file(), "rust artifact must exist");

    let mut cli_args = vec![format!(
        "--wasm-module=mod.a_scaffold_rust={}",
        rust_artifact.display()
    )];
    let mut c_loaded = false;

    let new_c = Command::new("python3")
        .arg(&cli)
        .args([
            "new",
            "mod.b_scaffold_c",
            "--template",
            "c-wasm",
            "--display-name",
            "Scaffold C",
            "--out-dir",
        ])
        .arg(&c_dir)
        .output()
        .expect("run rustycore-module new c-wasm");
    assert!(
        new_c.status.success(),
        "new c-wasm failed: {}",
        String::from_utf8_lossy(&new_c.stderr)
    );

    let build_c = Command::new("python3")
        .arg(&cli)
        .arg("build-wasm")
        .arg(&c_dir)
        .output()
        .expect("run rustycore-module build-wasm c");
    if build_c.status.success() {
        let c_artifact = c_dir.join("dist/mod_b_scaffold_c.wasm");
        assert!(c_artifact.is_file(), "c artifact must exist");
        cli_args.push(format!(
            "--wasm-module=mod.b_scaffold_c={}",
            c_artifact.display()
        ));
        c_loaded = true;
    } else {
        let stderr = String::from_utf8_lossy(&build_c.stderr);
        assert!(
            stderr.contains("clang") || stderr.contains("wasm-ld"),
            "unexpected build-wasm c failure: {stderr}"
        );
    }

    let mut registry = ModuleRegistry::new();
    let passthrough = wow_module_wasm::extract_and_load_cli_modules(cli_args, &mut registry)
        .expect("load scaffolded wasm guests via production CLI loader");
    assert!(passthrough.is_empty());

    // Rust scaffold applies MultiplyPercent(125): 200 -> 250.
    // C scaffold (when clang/wasm-ld present) applies FlatBonus(+15): 250 -> 265.
    let xp = registry
        .dispatch_xp_gain_policy(&XpGainSnapshot {
            player_guid: ObjectGuid::create_player(1, 99),
            level: 30,
            base_xp: 200,
            source: XpGainSource::Quest,
        })
        .expect("dispatch xp policy");
    let expected_xp = if c_loaded { 265 } else { 250 };
    assert_eq!(xp.final_xp, expected_xp);

    let login = PlayerLoginSnapshot {
        guid: ObjectGuid::create_player(1, 99),
        name: "ScaffoldTester".to_owned(),
        race: 1,
        class: 1,
        level: 30,
        map_id: 0,
        first_login: true,
    };
    let batch = registry.dispatch_player_login(&login).expect("login");
    let messages: Vec<&str> = batch
        .iter()
        .map(|(_, eff)| match eff {
            NotificationEffect::SendSystemMessageSelf { text } => text.as_str(),
        })
        .collect();
    if c_loaded {
        assert_eq!(
            messages,
            vec![
                "Scaffold Rust active (Rust Wasm)!",
                "Scaffold C active (C Wasm)!",
            ]
        );
    } else {
        assert_eq!(messages, vec!["Scaffold Rust active (Rust Wasm)!"]);
    }

    assert_eq!(
        registry.runtime().get_state(
            &ModuleId::new("mod.a_scaffold_rust").unwrap(),
            &StateScope::Character(99),
            &StateKey::new("login.count").unwrap(),
        ),
        Ok(Some(StateValue::U64(1)))
    );
    if c_loaded {
        assert_eq!(
            registry.runtime().get_state(
                &ModuleId::new("mod.b_scaffold_c").unwrap(),
                &StateScope::Character(99),
                &StateKey::new("login.count").unwrap(),
            ),
            Ok(Some(StateValue::U64(1)))
        );
    }

    let _ = std::fs::remove_dir_all(&temp_root);
}
