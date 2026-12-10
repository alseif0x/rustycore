# Typed JSON Configuration and JSON Schema Foundation

RustyCore supports an opt-in typed JSON configuration foundation (`crates/wow-config`) alongside legacy `.conf` files (`#260`).

## Design & Compatibility

- **Canonical model:** Typed Rust structs in `crates/wow-config/src/json_config.rs` (`WorldServerJsonConfig`, `BnetServerJsonConfig`, sharing `ServerBindConfig`).
- **Offline JSON Schema validation:** Source-controlled Draft 2020-12 schemas live in:
  - [`schemas/worldserver.schema.json`](../../schemas/worldserver.schema.json)
  - [`schemas/bnetserver.schema.json`](../../schemas/bnetserver.schema.json)
  Validation uses `jsonschema` with `default-features = false` (no HTTP or arbitrary file reference resolution).
- **Local editor association:** Secret-free examples in [`configs/worldserver.example.json`](../../configs/worldserver.example.json) and [`configs/bnetserver.example.json`](../../configs/bnetserver.example.json) bind `"$schema"` to the local relative schema file for IDE completion and hover descriptions.
- **Legacy `.conf` compatibility:** Existing `worldserver.conf` / `bnetserver.conf` files and `*.conf` overlays remain fully operational and are the default format. Passing `--config path/to/worldserver.json` or `--config path/to/bnetserver.json` transparently routes through `wow_config::load_config_with_fallbacks`, validating the merged JSON document before publishing keys into `ConfigMgr`.

## Precedence

Both `.json` and legacy `.conf` preserve the same deterministic startup order:

1. Immutable Rust struct defaults (`Default::default()`).
2. Primary configuration file.
3. Deterministic sorted directory overlays (`*.json` inside `--config-dir`).
4. `TC_*` environment variable overrides (e.g., `TC_BIND_IP`, `TC_WORLD_SERVER_PORT`, `TC_INSTANCE_SERVER_PORT`, `TC_REALM_ID`, `TC_PLAYER_LIMIT`, `TC_PLAYER_SAVE_INTERVAL`, `TC_MAP_UPDATE_THREADS`, `TC_BATTLENET_PORT`, `TC_LOGIN_REST_PORT`, `TC_REALMS_STATE_UPDATE_DELAY`).

Unknown fields, wrong types, out-of-range values, and malformed `TC_*` overrides fail closed with secret-free RFC 6901 JSON Pointer paths before configuration publication or listener startup.

## Non-Interactive Validation & Schema-Drift CLI

```bash
# Validate a world-server JSON config (human or machine-readable JSON output)
cargo run --locked -p wow-config --bin wow-config-validate -- \
  --kind world --config configs/worldserver.example.json --format json

# Validate a bnet-server JSON config with a directory of overlays
cargo run --locked -p wow-config --bin wow-config-validate -- \
  --kind bnet --config configs/bnetserver.example.json --config-dir /path/to/bnetserver.conf.d

# Verify source-controlled schemas have zero drift from Rust structs
cargo run --locked -p wow-config --bin wow-config-validate -- \
  --check-schemas schemas
```

## Migrated Vertical vs Remaining Sections

- **Migrated non-secret vertical:** `world-server` `network` (`BindIP`, `WorldServerPort`, `InstanceServerPort`, `RealmID`) + `runtime` (`PlayerLimit`, `PlayerSaveInterval`, `MapUpdate.Threads`), and `bnet-server` `network` (`BindIP`, `BattlenetPort`, `LoginREST.Port`, `RealmsStateUpdateDelay`).
- **Remaining sections (still loaded from `.conf` / `TC_*`):** database connection strings and credentials, TLS certificates/keys, gameplay rates and timers, logging appenders/filters, anticheat/warden/soap/ra policies, and module configuration (managed separately via `tools/modules/`). Future sections should be migrated in coherent operational groups when justified; live reload and secret managers are explicitly out of scope.
