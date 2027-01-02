// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! End-to-end conformance for `#99` wider module ecosystem:
//! 1. WebAssembly Component Model (WIT `rustycore:module@0.1.0`) executor & import sandbox
//! 2. Freestanding C++20 Wasm Guest SDK (`cpp-wasm` compiled with real `clang++`)
//! 3. Dynamic Native C-ABI v1 (`native-cdylib` `.so` compiled with real `clang -shared`)
//! 4. Safe restart-free hot-reload with atomic rollback & panic recovery across
//!    Wasm (Core + WIT Component) and Dynamic Native executors in one shared `ModuleRegistry`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use wow_module_api::{
    ChatDecision, ChatKind, ChatMessageSnapshot, ExecutorKind, ModuleDescriptor, ModuleHooks,
    ModuleId, ModuleRegistry, ModuleVersion, NotificationEffect, ObjectGuid, PlayerLoginSnapshot,
    StateKey, StateScope, StateValue, XpGainSnapshot, XpGainSource, XpPolicyContribution,
    XpPolicyModule,
};
use wow_module_wasm::{
    DynamicNativeError, DynamicNativeLoadedModule, HotReloadOutcome, WasmComponentLoadedModule,
    WasmExecutionLimits, WasmModuleError, extract_and_load_runtime_modules,
    is_wasm_component_bytes,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(label: &str) -> Self {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "rustycore-eco99-{label}-{}-{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn desc(id: &str) -> ModuleDescriptor {
    ModuleDescriptor::new(
        id,
        ModuleVersion {
            major: 1,
            minor: 0,
            patch: 0,
        },
        id,
    )
    .expect("valid descriptor")
}

fn run_cli(args: &[&str]) -> String {
    let cli = repo_root().join("tools/modules/rustycore-module");
    let out = Command::new("python3")
        .arg(&cli)
        .args(args)
        .current_dir(repo_root())
        .output()
        .expect("run rustycore-module");
    assert!(
        out.status.success(),
        "rustycore-module {:?} failed:\nstdout={}\nstderr={}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8 stdout")
}

fn tool_exists(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .output()
        .is_ok_and(|o| o.status.success())
}

struct NativeMultXp(u32);

impl XpPolicyModule for NativeMultXp {
    fn on_xp_gain(&self, _snapshot: &XpGainSnapshot) -> XpPolicyContribution {
        XpPolicyContribution::MultiplyPercent(self.0)
    }
}

const WIT_COMPONENT_CHAT_AND_XP: &str = r#"
(component
  (import "rustycore:module/host@0.1.0"
    (instance $host
      (export "emit-self-message" (func (param "message" string) (result s32)))
      (export "state-get-u64" (func (param "key" string) (result (option u64))))
      (export "state-set-u64" (func (param "key" string) (param "value" u64) (result s32)))
    )
  )
  (core module $mem_mod
    (memory (export "memory") 1)
    (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) (i32.const 1024))
  )
  (core instance $mem_inst (instantiate $mem_mod))
  (core module $logic
    (func (export "abi-version") (result i32) (i32.const 1))
    ;; XP(1) | CHAT(4) = 5
    (func (export "capabilities") (result i32) (i32.const 5))
    ;; FlatBonus(25) => (2 << 32) | 25 = 8589934617
    (func (export "on-xp-gain") (param i64 i32 i32 i32) (result i64) (i64.const 8589934617))
    ;; Deny messages longer than 20 bytes
    (func (export "on-chat-message") (param i64 i32 i32) (result i32)
      (if (result i32) (i32.gt_u (local.get 2) (i32.const 20))
        (then (i32.const 1))
        (else (i32.const 0))
      )
    )
  )
  (core instance $logic_inst (instantiate $logic))
  (func (export "abi-version") (result u32) (canon lift (core func $logic_inst "abi-version")))
  (func (export "capabilities") (result u32) (canon lift (core func $logic_inst "capabilities")))
  (func (export "on-xp-gain") (param "player-guid" u64) (param "level" u8) (param "base-xp" u32) (param "source" u32) (result s64)
    (canon lift (core func $logic_inst "on-xp-gain"))
  )
  (func (export "on-chat-message") (param "player-guid" u64) (param "kind" u32) (param "message-len" u32) (result s32)
    (canon lift (core func $logic_inst "on-chat-message"))
  )
)
"#;

const WIT_COMPONENT_UNAUTHORIZED_WASI: &str = r#"
(component
  (import "wasi:io/streams@0.2.0"
    (instance $wasi
      (export "read" (func (result s32)))
    )
  )
  (core module $logic
    (func (export "abi-version") (result i32) (i32.const 1))
    (func (export "capabilities") (result i32) (i32.const 1))
    (func (export "on-xp-gain") (param i64 i32 i32 i32) (result i64) (i64.const 0))
  )
  (core instance $logic_inst (instantiate $logic))
  (func (export "abi-version") (result u32) (canon lift (core func $logic_inst "abi-version")))
  (func (export "capabilities") (result u32) (canon lift (core func $logic_inst "capabilities")))
  (func (export "on-xp-gain") (param "player-guid" u64) (param "level" u8) (param "base-xp" u32) (param "source" u32) (result s64)
    (canon lift (core func $logic_inst "on-xp-gain"))
  )
)
"#;

const WIT_COMPONENT_UNKNOWN_HOST_FN: &str = r#"
(component
  (import "rustycore:module/host@0.1.0"
    (instance $host
      (export "read-host-file" (func (param "path" string) (result s32)))
    )
  )
  (core module $logic
    (func (export "abi-version") (result i32) (i32.const 1))
    (func (export "capabilities") (result i32) (i32.const 1))
    (func (export "on-xp-gain") (param i64 i32 i32 i32) (result i64) (i64.const 0))
  )
  (core instance $logic_inst (instantiate $logic))
  (func (export "abi-version") (result u32) (canon lift (core func $logic_inst "abi-version")))
  (func (export "capabilities") (result u32) (canon lift (core func $logic_inst "capabilities")))
  (func (export "on-xp-gain") (param "player-guid" u64) (param "level" u8) (param "base-xp" u32) (param "source" u32) (result s64)
    (canon lift (core func $logic_inst "on-xp-gain"))
  )
)
"#;

const CORE_WASM_INFINITE_LOOP_WAT: &str = r#"
(module
  (memory (export "memory") 1)
  (func (export "rustycore_abi_version") (result i32) (i32.const 1))
  (func (export "rustycore_capabilities") (result i32) (i32.const 1))
  (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64)
    (loop $spin (br $spin))
    (i64.const 0)
  )
)
"#;

const CORE_WASM_HEALTHY_FLAT_45_WAT: &str = r#"
(module
  (memory (export "memory") 1)
  (func (export "rustycore_abi_version") (result i32) (i32.const 1))
  (func (export "rustycore_capabilities") (result i32) (i32.const 1))
  ;; FlatBonus(45) => (2 << 32) | 45 = 8589934637
  (func (export "rustycore_on_xp_gain") (param i64 i32 i32 i32) (result i64) (i64.const 8589934637))
)
"#;

#[test]
fn wit_component_sandbox_rejects_wasi_and_unknown_host_functions_and_runs_chat_xp() {
    let mut registry = ModuleRegistry::new();
    let runtime = Arc::clone(registry.runtime());
    let limits = WasmExecutionLimits::default();

    assert!(is_wasm_component_bytes(
        WIT_COMPONENT_CHAT_AND_XP.as_bytes()
    ));
    assert!(!is_wasm_component_bytes(
        CORE_WASM_HEALTHY_FLAT_45_WAT.as_bytes()
    ));

    // Reject WASI import before instantiation.
    let err_wasi = WasmComponentLoadedModule::load(
        desc("wit.wasi_denied"),
        WIT_COMPONENT_UNAUTHORIZED_WASI.as_bytes(),
        Arc::clone(&runtime),
        limits,
    )
    .err()
    .expect("wasi import must be rejected");
    assert!(matches!(
        err_wasi,
        WasmModuleError::UnauthorizedImport { ref module, .. } if module == "wasi:io/streams@0.2.0"
    ));

    // Reject smuggled unknown function inside the allowlisted interface.
    let err_fn = WasmComponentLoadedModule::load(
        desc("wit.fn_denied"),
        WIT_COMPONENT_UNKNOWN_HOST_FN.as_bytes(),
        Arc::clone(&runtime),
        limits,
    )
    .err()
    .expect("unknown host function must be rejected");
    assert!(matches!(
        err_fn,
        WasmModuleError::UnauthorizedImport { ref name, .. } if name == "read-host-file"
    ));

    // Valid WIT component executes XP policy and chat pre-decision.
    let loaded = WasmComponentLoadedModule::load(
        desc("wit.guard"),
        WIT_COMPONENT_CHAT_AND_XP.as_bytes(),
        Arc::clone(&runtime),
        limits,
    )
    .expect("valid WIT component must load");
    loaded.register_into(&mut registry).unwrap();

    let player_guid = ObjectGuid::create_player(1, 900);
    let xp = registry
        .dispatch_xp_gain_policy(&XpGainSnapshot {
            player_guid,
            level: 80,
            base_xp: 100,
            source: XpGainSource::Kill,
        })
        .unwrap();
    assert_eq!(xp.final_xp, 125);

    let short_chat = registry.dispatch_chat_message(&ChatMessageSnapshot::new(
        player_guid,
        ChatKind::Say,
        0,
        "Hello Dalaran!",
        None,
    ));
    assert_eq!(short_chat.decision, ChatDecision::Allow);

    let long_chat = registry.dispatch_chat_message(&ChatMessageSnapshot::new(
        player_guid,
        ChatKind::Say,
        0,
        "This message exceeds twenty bytes!",
        None,
    ));
    assert_eq!(long_chat.decision, ChatDecision::Deny);
    assert_eq!(
        long_chat.denied_by,
        Some(ModuleId::new("wit.guard").unwrap())
    );
}

#[test]
fn four_executor_composition_and_restart_free_hot_reload_with_rollback_and_panic_recovery() {
    let tmp = TempDirGuard::new("four-exec-hot-reload");

    // 1. Scaffold & build WIT Component template (`wat-component`).
    let wit_dir = tmp.path.join("wit_guest");
    run_cli(&[
        "new",
        "m2.wit_comp",
        "--template",
        "wat-component",
        "--out-dir",
        wit_dir.to_str().unwrap(),
    ]);
    run_cli(&["build-wasm", wit_dir.to_str().unwrap()]);
    let wit_artifact = wit_dir.join("dist/m2_wit_comp.wat");
    assert!(wit_artifact.is_file());

    // 2. Scaffold & build C++20 Wasm SDK template (`cpp-wasm`) with real `clang++`.
    let has_cpp_wasm = tool_exists("clang++") && tool_exists("wasm-ld");
    let cpp_artifact = tmp.path.join("cpp_guest/dist/m3_cpp_wasm.wasm");
    if has_cpp_wasm {
        let cpp_dir = tmp.path.join("cpp_guest");
        run_cli(&[
            "new",
            "m3.cpp_wasm",
            "--template",
            "cpp-wasm",
            "--out-dir",
            cpp_dir.to_str().unwrap(),
        ]);
        run_cli(&["build-wasm", cpp_dir.to_str().unwrap()]);
        assert!(cpp_artifact.is_file());
    }

    // 3. Scaffold & build Dynamic Native C-ABI v1 `.so` (`native-cdylib`) with real `clang`.
    let has_native_cc = cfg!(unix) && (tool_exists("clang") || tool_exists("cc"));
    let dyn_dir = tmp.path.join("dyn_native");
    let dyn_artifact = dyn_dir.join("dist/libm4_dyn_native.so");
    if has_native_cc {
        run_cli(&[
            "new",
            "m4.dyn_native",
            "--template",
            "native-cdylib",
            "--out-dir",
            dyn_dir.to_str().unwrap(),
        ]);
        run_cli(&["build-native", dyn_dir.to_str().unwrap()]);
        assert!(dyn_artifact.is_file());
    }

    // 4. Register linked Native Rust module `m1.native_mult` (*150% XP) + load dynamic modules via CLI.
    let mut reg_init = ModuleRegistry::new();
    reg_init
        .register_module(
            desc("m1.native_mult"),
            ModuleHooks::new()
                .executor(ExecutorKind::Native)
                .xp_policy(Arc::new(NativeMultXp(150))),
        )
        .unwrap();
    let registry = Arc::new(reg_init);

    let mut cli_args = vec![
        format!("--wasm-module=m2.wit_comp={}", wit_artifact.display()),
        "--module-hot-reload-secs=5".to_owned(),
        "--config-dir".to_owned(),
        "/etc/rustycore".to_owned(),
    ];
    if has_cpp_wasm {
        cli_args.push(format!(
            "--wasm-module=m3.cpp_wasm={}",
            cpp_artifact.display()
        ));
    }
    if has_native_cc {
        cli_args.push(format!(
            "--native-module=m4.dyn_native={}",
            dyn_artifact.display()
        ));
    }

    let loaded = extract_and_load_runtime_modules(cli_args, Arc::clone(&registry))
        .expect("load all runtime modules");
    assert_eq!(
        loaded.passthrough_args,
        vec!["--config-dir", "/etc/rustycore"]
    );
    assert_eq!(loaded.hot_reload_interval_secs, 5);

    let player_guid = ObjectGuid::create_player(1, 505);
    let kill_snap = XpGainSnapshot {
        player_guid,
        level: 80,
        base_xp: 100,
        source: XpGainSource::Kill,
    };

    // Deterministic ModuleId order:
    //   m1.native_mult (*150%: 100 -> 150)
    //   m2.wit_comp    (+30:   150 -> 180)
    //   m3.cpp_wasm    (+20:   180 -> 200) [if clang++/wasm-ld present]
    //   m4.dyn_native  (+35:   200 -> 235) [if clang/cc present]
    let expected_v1 =
        150 + 30 + if has_cpp_wasm { 20 } else { 0 } + if has_native_cc { 35 } else { 0 };
    assert_eq!(
        registry
            .dispatch_xp_gain_policy(&kill_snap)
            .unwrap()
            .final_xp,
        expected_v1
    );

    // Verify login greetings & host-managed state counters across WIT + C++20 Wasm + Dynamic Native.
    let login_snap = PlayerLoginSnapshot {
        guid: player_guid,
        name: "Trackadk".to_owned(),
        level: 80,
        race: 1,
        class: 6,
        map_id: 571,
        first_login: false,
    };
    let effects = registry.dispatch_player_login(&login_snap).unwrap();
    let messages: Vec<&str> = effects
        .iter()
        .map(|(_, NotificationEffect::SendSystemMessageSelf { text })| text.as_str())
        .collect();
    assert!(messages.iter().any(|m| m.contains("WIT Component")));
    if has_cpp_wasm {
        assert!(messages.iter().any(|m| m.contains("C++20 Wasm SDK")));
        assert_eq!(
            registry.runtime().get_state(
                &ModuleId::new("m3.cpp_wasm").unwrap(),
                &StateScope::Character(505),
                &StateKey::new("cpp.login.count").unwrap()
            ),
            Ok(Some(StateValue::U64(1)))
        );
    }
    if has_native_cc {
        assert!(
            messages
                .iter()
                .any(|m| m.contains("Dynamic Native C-ABI v1"))
        );
        assert_eq!(
            registry.runtime().get_state(
                &ModuleId::new("m4.dyn_native").unwrap(),
                &StateScope::Character(505),
                &StateKey::new("native.login.count").unwrap()
            ),
            Ok(Some(StateValue::U64(1)))
        );
    }
    assert_eq!(
        registry.runtime().get_state(
            &ModuleId::new("m2.wit_comp").unwrap(),
            &StateScope::Character(505),
            &StateKey::new("wit.logins").unwrap()
        ),
        Ok(Some(StateValue::U64(1)))
    );

    // 5. HOT-RELOAD #1: Update WIT Component on disk (+30 -> +90) and swap without restart!
    let wit_v1 = std::fs::read_to_string(&wit_artifact).unwrap();
    // FlatBonus(90) => (2 << 32) | 90 = 8589934682
    let wit_v2 = wit_v1.replace("8589934622", "8589934682");
    assert_ne!(wit_v1, wit_v2);
    std::fs::write(&wit_artifact, &wit_v2).unwrap();

    let results = loaded.controller.reload_all_changed();
    assert!(results.iter().any(|r| matches!(
        r,
        Ok(HotReloadOutcome::Reloaded { module_id, generation: 2, executor: ExecutorKind::Wasm })
            if module_id.as_str() == "m2.wit_comp"
    )));
    assert_eq!(
        registry
            .dispatch_xp_gain_policy(&kill_snap)
            .unwrap()
            .final_xp,
        expected_v1 + 60
    );

    // Verify WIT login state survived hot-reload (1 -> 2)!
    let _ = registry.dispatch_player_login(&login_snap).unwrap();
    assert_eq!(
        registry.runtime().get_state(
            &ModuleId::new("m2.wit_comp").unwrap(),
            &StateScope::Character(505),
            &StateKey::new("wit.logins").unwrap()
        ),
        Ok(Some(StateValue::U64(2)))
    );

    // 6. HOT-RELOAD #2 (ROLLBACK): Overwrite WIT Component with unauthorized WASI import.
    std::fs::write(&wit_artifact, WIT_COMPONENT_UNAUTHORIZED_WASI).unwrap();
    let rollback = loaded
        .controller
        .reload_module(&ModuleId::new("m2.wit_comp").unwrap(), false);
    assert!(
        rollback.is_err(),
        "unauthorized WASI reload must fail closed"
    );
    // Generation 2 (+90) stays live and uninterrupted!
    assert_eq!(
        registry.generation_of(&ModuleId::new("m2.wit_comp").unwrap()),
        Some(2)
    );
    assert_eq!(
        registry
            .dispatch_xp_gain_policy(&kill_snap)
            .unwrap()
            .final_xp,
        expected_v1 + 60
    );

    // 7. HOT-RELOAD #3: Recompile Dynamic Native `.so` in-place (+35 -> +110)!
    if has_native_cc {
        let c_src = dyn_dir.join("src/module.c");
        let old_src = std::fs::read_to_string(&c_src).unwrap();
        std::fs::write(&c_src, old_src.replace("flat_bonus(35)", "flat_bonus(110)")).unwrap();
        run_cli(&["build-native", dyn_dir.to_str().unwrap()]);

        let nat_reload = loaded
            .controller
            .reload_module(&ModuleId::new("m4.dyn_native").unwrap(), false)
            .expect("dynamic native hot-reload must succeed");
        assert_eq!(
            nat_reload,
            HotReloadOutcome::Reloaded {
                module_id: ModuleId::new("m4.dyn_native").unwrap(),
                generation: 2,
                executor: ExecutorKind::DynamicNative,
            }
        );
        assert_eq!(
            registry
                .dispatch_xp_gain_policy(&kill_snap)
                .unwrap()
                .final_xp,
            expected_v1 + 60 + 75
        );

        // Negative Dynamic Native ABI version rejection test.
        let bad_c = tmp.path.join("bad_abi.c");
        let bad_so = tmp.path.join("libbad_abi.so");
        std::fs::write(
            &bad_c,
            "int rustycore_native_abi_version(void) { return 99; }\nint rustycore_native_capabilities(void) { return 1; }\n",
        )
        .unwrap();
        let cc = if tool_exists("clang") { "clang" } else { "cc" };
        assert!(
            Command::new(cc)
                .args(["-shared", "-fPIC", "-o"])
                .arg(&bad_so)
                .arg(&bad_c)
                .status()
                .unwrap()
                .success()
        );
        let abi_err = DynamicNativeLoadedModule::load_from_path(
            desc("dyn.bad_abi"),
            &bad_so,
            Arc::clone(registry.runtime()),
            WasmExecutionLimits::default(),
        )
        .err()
        .expect("wrong ABI version must be rejected");
        assert!(matches!(
            abi_err,
            DynamicNativeError::UnsupportedAbiVersion {
                expected: 1,
                actual: 99
            }
        ));
    }

    // 8. HOT-RELOAD #4 (PANIC RECOVERY): Trap a Core Wasm guest on fuel exhaustion, then hot-reload a fix!
    let trap_path = tmp.path.join("recoverable.wat");
    std::fs::write(&trap_path, CORE_WASM_INFINITE_LOOP_WAT).unwrap();
    let rec_reg = Arc::new(ModuleRegistry::new());
    let rec_loaded = extract_and_load_runtime_modules(
        vec![
            format!("--wasm-module=wasm.rec={}", trap_path.display()),
            "--wasm-fuel=5000".to_owned(),
        ],
        Arc::clone(&rec_reg),
    )
    .unwrap();
    let rec_id = ModuleId::new("wasm.rec").unwrap();
    let trapped = rec_reg.dispatch_xp_gain_policy(&kill_snap).unwrap();
    assert_eq!(trapped.disabled, vec![rec_id.clone()]);
    assert!(rec_reg.is_disabled(&rec_id));

    // Replace artifact on disk with fixed guest (+45) -> reload clears disabled and resumes!
    std::fs::write(&trap_path, CORE_WASM_HEALTHY_FLAT_45_WAT).unwrap();
    let recovered = rec_loaded.controller.reload_module(&rec_id, false).unwrap();
    assert_eq!(
        recovered,
        HotReloadOutcome::Reloaded {
            module_id: rec_id.clone(),
            generation: 2,
            executor: ExecutorKind::Wasm,
        }
    );
    assert!(!rec_reg.is_disabled(&rec_id));
    assert_eq!(
        rec_reg
            .dispatch_xp_gain_policy(&kill_snap)
            .unwrap()
            .final_xp,
        145
    );
}

#[cfg(unix)]
#[test]
fn dynamic_native_load_from_bytes_uses_private_staging_and_enforces_message_limits() {
    use std::os::unix::fs::MetadataExt;

    let has_native_cc = tool_exists("clang") || tool_exists("cc");
    if !has_native_cc {
        return;
    }

    let tmp = TempDirGuard::new("dyn-native-sec");
    let src_path = tmp.path.join("sec_check.c");
    let so_path = tmp.path.join("libsec_check.so");
    let include_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("include");

    let c_src = r#"
#include "rustycore_native_abi.h"
#include <string.h>

int32_t rustycore_native_abi_version(void) { return RUSTYCORE_NATIVE_ABI_VERSION; }
int32_t rustycore_native_capabilities(void) { return RUSTYCORE_NATIVE_CAP_PLAYER_LOGIN; }

int32_t rustycore_native_on_player_login(
    const RustyCoreNativeHostV1* host,
    int64_t player_guid,
    int32_t level,
    int32_t map_id,
    int32_t first_login
) {
    (void)player_guid;
    (void)level;
    (void)map_id;
    (void)first_login;
    char overlong[256];
    memset(overlong, 'x', sizeof(overlong));
    if (host->emit_self_message(host->host_ctx, overlong, 256) != -1) {
        return 10;
    }
    if (host->emit_self_message(host->host_ctx, "", 0) != -1) {
        return 11;
    }
    if (host->emit_self_message(host->host_ctx, "bad\007bell", 8) != -4) {
        return 12;
    }
    if (host->emit_self_message(host->host_ctx, "native\nok", 9) != 0) {
        return 13;
    }
    return 0;
}
"#;
    std::fs::write(&src_path, c_src).expect("write C test source");

    let cc = if tool_exists("clang") { "clang" } else { "cc" };
    assert!(
        Command::new(cc)
            .args(["-shared", "-fPIC", "-I"])
            .arg(&include_dir)
            .arg("-o")
            .arg(&so_path)
            .arg(&src_path)
            .status()
            .expect("compile dynamic native test .so")
            .success()
    );

    let so_bytes = std::fs::read(&so_path).expect("read compiled .so bytes once");
    let staging_dir = tmp.path.join(".rustycore-staging");

    let staged_file_path = {
        let mut registry = ModuleRegistry::new();
        let runtime = Arc::clone(registry.runtime());
        DynamicNativeLoadedModule::load_from_bytes(
            desc("dyn.sec_check"),
            &so_path,
            &so_bytes,
            runtime,
            WasmExecutionLimits::default(),
        )
        .expect("load_from_bytes must succeed")
        .register_into(&mut registry)
        .expect("register dynamic native module");

        let dir_meta = std::fs::symlink_metadata(&staging_dir).expect("private staging dir");
        assert!(dir_meta.is_dir());
        assert_eq!(dir_meta.mode() & 0o777, 0o700);

        let staged_entries: Vec<PathBuf> = std::fs::read_dir(&staging_dir)
            .expect("read staging dir")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        assert_eq!(staged_entries.len(), 1);
        let staged = staged_entries[0].clone();
        let file_meta = std::fs::symlink_metadata(&staged).expect("staged .so metadata");
        assert!(file_meta.is_file());
        assert_eq!(file_meta.mode() & 0o777, 0o700);

        let outcome = registry.dispatch_player_login_outcome(&PlayerLoginSnapshot {
            guid: ObjectGuid::create_player(1, 77),
            name: "NativeTester".to_owned(),
            race: 1,
            class: 1,
            level: 80,
            map_id: 571,
            first_login: false,
        });
        assert!(outcome.disabled.is_empty());
        assert!(outcome.rejected.is_empty());
        let effects = outcome.effects.expect("valid self message");
        let texts: Vec<&str> = effects
            .iter()
            .map(|(_, NotificationEffect::SendSystemMessageSelf { text })| text.as_str())
            .collect();
        assert_eq!(texts, vec!["native\nok"]);

        staged
    };

    assert!(
        !staged_file_path.exists(),
        "staged .so must be removed when DynamicLibraryHandle drops"
    );
}
