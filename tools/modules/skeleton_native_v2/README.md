# __MODULE_DISPLAY__

A RustyCore **Source API 2** trusted linked module (`player.login`, `player.level_changed`, and `xp.policy`).

## Compose and build

From the RustyCore repository root (after adding `modules/__MODULE_DIR__` to `[workspace].members` in `Cargo.toml`):

```bash
python3 tools/modules/rustycore-module sync
python3 tools/modules/rustycore-module check
PROTOC=/home/ubuntu/.local/protoc/bin/protoc python3 tools/modules/rustycore-module test
PROTOC=/home/ubuntu/.local/protoc/bin/protoc python3 tools/modules/rustycore-module build
```

## Layout

- `src/lib.rs` — Source API 2 hooks and `register` entrypoint.
- `tests/hook.rs` — focused login, XP policy, level-up, and config-validation tests.
- `module.toml` — module metadata and default configuration (`source_api = "2"`).
- `conf/__MODULE_ID__.toml.example` — operator override example (`conf/modules/__MODULE_ID__.toml`).
- `data/sql/{characters,world}/` — optional guarded module migrations (`data/sql/manifest.toml`).

## Trust

This is trusted in-process Rust code compiled into `world-modules` with full privileges.
Changing it requires sync, rebuild, and restart. For sandboxed operator-optional execution
without rebuilding the server, scaffold a Core Wasm ABI v1 guest with `--template rust-wasm`
or `--template c-wasm` (see `docs/architecture/modules.md`).
