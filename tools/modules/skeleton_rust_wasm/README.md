# __MODULE_DISPLAY__ (Rust Core Wasm ABI v1)

A standalone RustyCore **Core Wasm ABI v1** guest written in `#![no_std]` Rust.
It runs inside Wasmtime with strict import allowlisting (no ambient WASI, filesystem,
network, or SQL access), bounded fuel and memory, and shared `ModuleRuntimeHost` state.

## Build

Requires the Rust `wasm32-unknown-unknown` target (`rustup target add wasm32-unknown-unknown`):

```bash
python3 tools/modules/rustycore-module build-wasm __MODULE_DIR__
```

Or compile directly:

```bash
rustc --edition=2024 --target=wasm32-unknown-unknown --crate-type=cdylib -O \
  src/lib.rs -o dist/__MODULE_CRATE__.wasm
```

## Load into `world-modules`

Build the Wasm-enabled server binary once, then load or upgrade this `.wasm` artifact
across restarts without rebuilding core:

```bash
PROTOC=/home/ubuntu/.local/protoc/bin/protoc cargo build -p world-modules --features wasm-modules
./target/debug/world-modules \
  --wasm-module __MODULE_ID__=modules/__MODULE_DIR__/dist/__MODULE_CRATE__.wasm \
  --config-dir /path/to/etc
```
