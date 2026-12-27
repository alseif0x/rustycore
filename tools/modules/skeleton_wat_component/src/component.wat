;; __MODULE_DISPLAY__ — RustyCore Wasm Component Model (WIT) guest (#99).
;; Implements `rustycore:module/gameplay-module@0.1.0` (`wit/rustycore-module.wit`).
;;
;; Build/validate with:
;;   python3 tools/modules/rustycore-module build-wasm __MODULE_DIR__
;;
;; Load in `world-modules --features wasm-modules` with:
;;   --wasm-module __MODULE_ID__=modules/__MODULE_DIR__/dist/__MODULE_CRATE__.wat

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
    ;; Offset 0: greeting string
    (data (i32.const 0) "__MODULE_DISPLAY__ active (WIT Component)!")
    ;; Offset 256: state key "wit.logins" (10 bytes)
    (data (i32.const 256) "wit.logins")
    ;; Offset 512: return area for canonical ABI option<u64> (16 bytes)
    (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
      (i32.const 1024)
    )
  )
  (core instance $mem_inst (instantiate $mem_mod))
  (alias core export $mem_inst "memory" (core memory $mem))
  (alias export $host "emit-self-message" (func $host_emit_fn))
  (alias export $host "state-get-u64" (func $host_get_fn))
  (alias export $host "state-set-u64" (func $host_set_fn))

  (core func $host_emit
    (canon lower (func $host_emit_fn)
      (memory $mem)
      string-encoding=utf8
    )
  )
  (core func $host_get
    (canon lower (func $host_get_fn)
      (memory $mem)
      string-encoding=utf8
    )
  )
  (core func $host_set
    (canon lower (func $host_set_fn)
      (memory $mem)
      string-encoding=utf8
    )
  )

  (core module $logic
    (import "env" "memory" (memory 1))
    (import "env" "emit" (func $emit (param i32 i32) (result i32)))
    (import "env" "get" (func $get (param i32 i32 i32)))
    (import "env" "set" (func $set (param i32 i32 i64) (result i32)))

    (func (export "abi-version") (result i32)
      (i32.const 1)
    )
    ;; CAP_XP_POLICY (1) | CAP_PLAYER_LOGIN (2) = 3
    (func (export "capabilities") (result i32)
      (i32.const 3)
    )
    ;; FlatBonus(+30) => (2 << 32) | 30 = 8589934622
    (func (export "on-xp-gain") (param i64 i32 i32 i32) (result i64)
      (i64.const 8589934622)
    )
    (func (export "on-player-login") (param i64 i32 i32 i32) (result i32)
      (local $next i64)
      ;; Read option<u64> for "wit.logins" into retptr 512: [tag:u8 @ 512, value:u64 @ 520]
      (call $get (i32.const 256) (i32.const 10) (i32.const 512))
      (if (i32.eqz (i32.load8_u (i32.const 512)))
        (then (local.set $next (i64.const 1)))
        (else (local.set $next (i64.add (i64.load (i32.const 520)) (i64.const 1))))
      )
      (drop (call $set (i32.const 256) (i32.const 10) (local.get $next)))
      ;; Compute NUL-free length of greeting at offset 0 (bounded to 200 bytes)
      (drop (call $emit (i32.const 0) (call $strlen0)))
      (i32.const 0)
    )
    (func $strlen0 (result i32)
      (local $i i32)
      (block $done
        (loop $lp
          (br_if $done (i32.ge_u (local.get $i) (i32.const 200)))
          (br_if $done (i32.eqz (i32.load8_u (local.get $i))))
          (local.set $i (i32.add (local.get $i) (i32.const 1)))
          (br $lp)
        )
      )
      (local.get $i)
    )
  )

  (core instance $logic_inst
    (instantiate $logic
      (with "env"
        (instance
          (export "memory" (memory $mem))
          (export "emit" (func $host_emit))
          (export "get" (func $host_get))
          (export "set" (func $host_set))
        )
      )
    )
  )

  (func (export "abi-version") (result u32)
    (canon lift (core func $logic_inst "abi-version"))
  )
  (func (export "capabilities") (result u32)
    (canon lift (core func $logic_inst "capabilities"))
  )
  (func (export "on-xp-gain")
    (param "player-guid" u64)
    (param "level" u8)
    (param "base-xp" u32)
    (param "source" u32)
    (result s64)
    (canon lift (core func $logic_inst "on-xp-gain"))
  )
  (func (export "on-player-login")
    (param "player-guid" u64)
    (param "level" u8)
    (param "map-id" u32)
    (param "first-login" bool)
    (result s32)
    (canon lift (core func $logic_inst "on-player-login"))
  )
)
