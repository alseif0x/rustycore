# __MODULE_DISPLAY__ (Dynamic Native C-ABI v1 `.so` Plugin)

A standalone RustyCore **Dynamic Native C-ABI v1** shared library (`cdylib` / `.so`).

> **Trust model:** Dynamic native libraries execute **in-process with full server
> privileges (NOT sandboxed)**. They provide a versioned C-ABI (`include/rustycore_native_abi.h`)
> and restart-free loading/hot-reload without recompiling `world-server`. For sandboxed
> untrusted extensions, use Core Wasm ABI v1 or Wasm Component Model (WIT).

## Build

Requires `clang` (or `cc`):

```bash
python3 tools/modules/rustycore-module build-native __MODULE_DIR__
```

## Load (with optional restart-free hot-reload)

```bash
PROTOC=/home/ubuntu/.local/protoc/bin/protoc cargo build -p world-modules --features wasm-modules
./target/debug/world-modules \
  --native-module __MODULE_ID__=modules/__MODULE_DIR__/dist/lib__MODULE_CRATE__.so \
  --module-hot-reload-secs 5 \
  --config-dir /path/to/etc
```
