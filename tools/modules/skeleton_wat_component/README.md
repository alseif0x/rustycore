# __MODULE_DISPLAY__ (Wasm Component Model / WIT)

A standalone RustyCore **WebAssembly Component Model (WIT)** guest implementing
`rustycore:module/gameplay-module@0.1.0` (`wit/rustycore-module.wit`).
It requires zero external compilers and runs inside Wasmtime's Component Model sandbox
with strict import allowlisting (`rustycore:module/host@0.1.0` only), bounded fuel and
memory, shared `ModuleRuntimeHost` state, and optional restart-free hot-reload.

## Validate & Stage

```bash
python3 tools/modules/rustycore-module build-wasm __MODULE_DIR__
```

## Load (with optional restart-free hot-reload)

```bash
PROTOC=/home/ubuntu/.local/protoc/bin/protoc cargo build -p world-modules --features wasm-modules
./target/debug/world-modules \
  --wasm-module __MODULE_ID__=modules/__MODULE_DIR__/dist/__MODULE_CRATE__.wat \
  --module-hot-reload-secs 5 \
  --config-dir /path/to/etc
```
