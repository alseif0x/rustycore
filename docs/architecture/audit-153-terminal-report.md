# Terminal Architecture Audit Report (`#153`)

**Date:** 2026-12-14 · **Audited integration SHA:** `4caa800a6` (closure applied in PR `#1724`) · **Host:** `aarch64` (4 vCPU / 23 GiB) · **Target:** WoW WotLK Classic `3.4.3.54261`.

This report records the independent terminal audit for [#153](https://github.com/alseif0x/rustycore/issues/153) after closing [#584](https://github.com/alseif0x/rustycore/issues/584) (required core architecture & C4 physical closure) and [#583](https://github.com/alseif0x/rustycore/issues/583) (stateful native & operator-optional Wasm module product). Closing `#153` certifies the modular architecture and its automated guardrails; it does **not** claim Part-2 gameplay parity (`#48`), historical C++ evidence closure (`#65`), action-specific capture `#1340`, or the wider `#99` module ecosystem.

## 1. Terminal verification commands and exact results (`4caa800a6`, `aarch64`)

| Gate / Command | Result | Exact measured output |
| --- | --- | --- |
| `python3 tools/architecture/check_architecture.py check --self-test` | **PASS** | `58` workspace packages (`wow-spell` retired `#1722`), `387` workspace edges, `0` workspace baseline exceptions, `0` external baseline exceptions, `0` reserved packages; `32` fixtures, `14` debt-ownership rejections, `9` runtime-ownership rejections, `6` handler-module-policy rejections. |
| `python3 tools/architecture/check_architecture.py physical-files --terminal` | **PASS** | `4,046` physical Rust files, `0` legacy ceilings (`140 -> 0`), `0` terminal physical exceptions, `16` vendored Detour files, `9` cohesion reviews (`123 -> 9`, `-92.7%`; 55/58 crates + 100% `tools/` at `0` files `> 1,000L`). |
| `handler-contract-check check` | **PASS** | `489` snapshot rows (`0` legacy-direct + `436` builder + `53` macro registrations), one dispatch mechanism (`PacketHandlerEntry`), `21` production packages / `2,332` sources clean, `58` workspace packages / `3,683` production sources checked, `697` `#[path]` modules verified. |
| `session-ownership-check check` (exhaustive) | **PASS** | `17` production + `1` test-fixture `WorldSession` fields; `117` impl owners / `1,121` exact associated items (`2,548 -> 1,121`, `0` inherent `#[cfg(test)]` methods); `8` `SessionResources` fields; `43` `SessionCommand` variants; `804` exact direct-registry rows; `9,922` production + `3,102` test-fixture reviewed-adapter persistence rows (`1,174` semantic groups, `0` gameplay/domain SQL accesses); `0` exact bridge rows. |
| `python3 tools/architecture/session_method_index.py check` | **PASS** | `staying 94 / 2957` (bound `94 / 2957`), `outside 0 / 0`, `crate 120 / 4221`. |
| `python3 tools/architecture/ignored_sources.py check` | **PASS** | Zero git-ignored source files under `crates/`. |
| `python3 tools/architecture/check_architecture.py refresh-issue-state --check` | **PASS** | Issue state mirror current (`#584`, `#583` closed). |
| Full Rust & tooling suites (`aarch64`) | **PASS** | `0` non-FFI Rust warnings across all `58` crates (`#1712`–`#1713`); `10,739+` unit tests, `276` non-DB integration tests, `5/5` disposable-MariaDB cross-process restart/quarantine suites, `161/161` Python tooling tests, `10/10` live `qa_*` bot flows, and real Windows x64 `3.4.3.54261` client sessions (`#1715`, `#1717`, `#1720`, `#1721`). |

## 2. Terminal disposition of audited dependency boundaries (`12 -> 0` exceptions)

Each remaining baseline exception was audited against real callers and `design-rustycore-architecture` (never inventing shadow DTOs, fake traits, or weaker persistence fences merely to erase an edge):

| Audited edge | Terminal disposition | Architectural rationale |
| --- | --- | --- |
| `wow-world` -> `wow-data`, `wow-handler`, `wow-network`, `wow-packet`, `wow-session` (5 edges) | Tightened into `restricted_packages["wow-world"]` exact direct allowlist | `wow-world` is the session-driver & protocol application crate (`SessionManager`, `SocketWriteFenceLikeCpp`, `SessionConnection`, `PacketHandlerEntry`, packet decode/encode, immutable static data). Moving `wow-world` under `restricted_packages` matches all 17 sibling `wow-world-*` crates and prevents any unreviewed future dependency. |
| `wow-packet` -> `wow-entities`, `wow-movement` (2 edges) | Declared in `restricted_packages["wow-packet"]` | Wire DTOs project `MovementInfo` and creature CREATE payloads directly without duplicating shadow structs; `wow-packet` remains strictly forbidden from `wow-database`, `wow-world`, `wow-network`, `wow-data`, and `wow-loot`. |
| `wow-data` -> `wow-entities` (1 edge) | Declared in `restricted_packages["wow-data"]` | Immutable static-data stores construct `VehicleTemplate`, `QuestObjective`, `PetAuraLikeCpp`, and `PlayerPowerIndexResolver`; `wow-data` remains strictly forbidden from `wow-database`, `wow-world`, `wow-packet`, and `wow-network`. |
| `wow-progression` -> `wow-data` (1 edge) | Tightened into `restricted_packages["wow-progression"]` (`wow-constants`, `wow-data`, `wow-entities`) | Reputation/currency rules consume immutable static-data tables directly while remaining strictly isolated from transport, packets, SQL, and `tokio`. |
| `wow-world`, `wow-world-core`, `wow-loot` -> `tokio` (3 external edges) | Declared in `external_dependencies.allowed` | Intentional async operation gates (`#169` money-mutation serial mutex, `#1339` durable loot reservation `watch`, battle-pet persistence drain gates, session timers/channels), matching sibling `wow-world-*` crates (`wow-world-entities`, `wow-world-inventory`, `wow-world-lifecycle`, `wow-world-loot`, `wow-world-loot-ops`, `wow-world-social`). |
| `wow-spell` reserved package (`#30`) | **Retired** (`#1722`) | Empty 1-byte placeholder crate removed after `#30`–`#35` landed in `wow-world-spell` and `wow-spell-acquisition`. |

## 3. Terminal disposition of physical files and test ownership

- **Oversized files (`> 2,000L`):** `0` handwritten files (`140 -> 0` legacy ceilings retired, `0` terminal exceptions).
- **Cohesion reviews (`1,001–2,000L`, `9` files remaining out of `123`):**
  - `crates/wow-database/src/statements/character/{identities.rs (1,815L), statement_def.rs (1,682L)}`: single C++ `CharacterDatabaseStatements` enum & statement match table.
  - `crates/world-server/src/{app.rs (1,567L), runtime/map.rs (1,354L), runtime/delivery.rs (1,311L), runtime/map/update_loop.rs (1,305L)}`: cohesive process composition root and canonical map/delivery tick loops (all `< 1,600L`, under `world-server/src/lib.rs` hotspot ratchet).
  - `crates/wow-database/src/player/{lifecycle_adapter.rs (1,298L), lifecycle_adapter/tests/save_order.rs (1,019L)}`: cohesive `PlayerLifecyclePortLikeCpp` MariaDB adapter and its transactional save-order test suite.
  - `crates/wow-world-application/src/continue_login/login.rs (1,117L)`: C++ `HandlePlayerLogin` continuation pinned by 18 `include_str!` order checks.
- **`wow-world/unit_tests` (`#1441`):** 414 domain unit tests migrated into owning crates (`wow-world-social`, `wow-world-lifecycle`, `wow-world-instances`, and session-free domain crates); `wow-world` retains its session-coupled integration-style unit tests (`3,867` tests, `0` files `> 1,000L`, `0` inherent `#[cfg(test)]` `WorldSession` methods).

## 4. Separate accounting of movement, encapsulation, ownership, integration, and parity

- **Movement vs. encapsulation:** Physical splits (`123 -> 9` cohesion reviews) and test-shim retirements (`2,548 -> 1,121` `WorldSession` items) preserved private visibility with zero ceiling raises and zero new public fields.
- **Ownership transfer:** Canonical creature runtime (`#1355`/`#1356`), `wow-game-events`/`world-static-data`/`wow-world-spawn` (`#1597`–`#1599`), single `PacketHandlerEntry` dispatch (`489` rows, `0` legacy-direct), SQL-free `wow-world` (`0` gameplay/domain persistence accesses, `0` bridge rows), and single `ModuleRuntimeHost` + `EncounterHost` authority on `ModuleRegistry` (`#1721`) are enforced by CI.
- **Implementation vs. production integration:** Both `world-server` (native-only, 100% Wasmtime-free) and `world-modules --features wasm-modules` (Native + Rust-Wasm + Clang C-Wasm) run the exact same production registry, runtime host, persistence adapters, and packet handlers; `5/5` cross-process MariaDB restart/quarantine suites and live `qa_*` sandbox runs verified real production binaries.
- **Parity & honest limits:** Real Windows x64 `3.4.3.54261` client sessions verified login, Northshire Valley 60 FPS, melee combat/wolf kill, Kill XP, 21-bit CUF round-trip (`#1715`), 3-executor module composition (`#1717`/`#1720`), and clean `/logout` persistence (`0` `CMSG_OBJECT_UPDATE_FAILED`). Remaining gameplay parity (`#48`), historical C++ audit items (`#65`), action-specific visibility capture (`#1340`), and wider module ecosystem features (`#99`) remain explicitly open under their owning issues.
