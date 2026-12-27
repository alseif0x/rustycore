# __MODULE_DISPLAY__ (C++20 Core Wasm ABI v1 SDK)

A standalone RustyCore **Core Wasm ABI v1** guest written in freestanding **C++20**
using `include/rustycore_module_sdk.hpp`. It runs inside Wasmtime with strict import
allowlisting (no ambient WASI, filesystem, network, or SQL access), bounded fuel and
memory, shared `ModuleRuntimeHost` state, and optional restart-free hot-reload.

## Build

Requires `clang++` and `wasm-ld` (`lld`) with `wasm32-unknown-unknown` support:

```bash
python3 tools/modules/rustycore-module build-wasm __MODULE_DIR__
```

## Load (with optional restart-free hot-reload)

```bash
PROTOC=/home/ubuntu/.local/protoc/bin/protoc cargo build -p world-modules --features wasm-modules
./target/debug/world-modules \
  --wasm-module __MODULE_ID__=modules/__MODULE_DIR__/dist/__MODULE_CRATE__.wasm \
  --module-hot-reload-secs 5 \
  --config-dir /path/to/etc
```
