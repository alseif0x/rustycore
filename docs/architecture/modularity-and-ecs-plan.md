# Native/Wasm modules, shared hooks and selective `hecs` — architecture plan

**Current status (2026-12-27):** `#133`, `#578`, `#585`–`#589`, `#716`, `#718`, `#722`, `#735`, `#737`, `#743`, `#1241`, `#1263`, legacy creature retirement (`#1355`/`#1356`), first-wave domain hooks & guarded SQL (`#1444`), and the full architecture delivery chain **`#584` (core & C4 physical closure) → `#583` (stateful native + operator-optional Core Wasm ABI v1 product) → `#153` (independent terminal audit, `0` workspace/external exceptions)** are all **integrated and closed** on `3.4.3` (see [modules.md](modules.md) and [audit-153-terminal-report.md](audit-153-terminal-report.md)).

`PORT_PLAN.md` and `#49` own overall port execution; this document preserves the technical specification and contracts ratified by `#584`/`#583`/`#153`, plus the deferred wider-ecosystem horizon under `#99`. Historical September 2026 lab runs and per-PR delivery logs are preserved in Git history.

## 1. Outcome and current boundaries

RustyCore targets a **modular monolith with capability-specific contracts** supporting external gameplay extensions without forking core code. Zero optional modules never disables required first-party C++ base scripts.

| Boundary | Delivered on `3.4.3` | Deferred wider ecosystem (`#99`) |
| --- | --- | --- |
| Canonical `Player`/`Map` authority | Canonical `Player`/`Map`/group/raid/pet/transport/vehicle ownership, single canonical creature runtime (`#1355`/`#1356`), split `wow-world-*` crates, C4 physical closure (`#584`, closed) | None — audited in `#153` (`0` dependency exceptions, `0` legacy physical ceilings) |
| External source/build modules | `#228`–`#231` API/compositor/CLI/typed config; `#1444` source API 2 hooks, `example.milestones`, guarded SQL; `#583` host-managed stateful modules, `XpPolicy`, `EncounterHost`, durable InnoDB receipts, git v1->v2 lifecycle; `#99` multi-template scaffolding (`native`, `native-v2`, `rust-wasm`, `c-wasm`) & `build-wasm` | Dynamic native ABI, restart-free hot reload |
| Private entity storage | Production private `HashMap` entity records behind canonical `Map` ownership; finite `hecs` V2 lab conformance passed | Selective `hecs` remains reserved only if future profiling warrants it |
| Schema migration | `rustycore-db` immutable checksummed core & module migrations with tombstones/purge, state-format portability & executor-switch rejection (`#583`) | None |
| Wasm execution | Operator-optional Wasmtime Core Wasm ABI v1 (`crates/wow-module-wasm`, `include/rustycore_module_abi.h`, ADR-002 reconciled), Rust & Clang C guests, `--wasm-module` CLI loader, live 3-executor QA (`#583`, closed) | Component Model / WIT, additional guest languages beyond Rust/C, restart-free Wasm hot reload |

## 2. Authorities and execution adapters

Internal organization follows [module-design-guidelines.md](module-design-guidelines.md) and [ownership-and-boundaries.md](ownership-and-boundaries.md).

| Responsibility | Canonical authority | Extension access |
| --- | --- | --- |
| Identity, incarnation, residence, transfer | `Player` lifetime coordinated with `Map` admission | Scoped handles/queries; never storage IDs or a second mirror |
| Inventory, money, combat, progression | Cohesive domain owner per operation | Validated decisions/actions; host enforces integrity & publication |
| Map simulation & creature/encounter lifecycle | Admitted `Map` phase and canonical entity/domain owners | Bounded synchronous behavior capabilities |
| Group, account, LFG state | Dedicated domain owners outside Map/ECS | Domain commands/results |
| Custom rules & module state | Module defines rules/schema; host controls admission & lifetime | Namespaced state and declared capabilities |
| Durable I/O, transport, composition | Persistence adapters, connection owner, composition root | Owned inputs/results; no SQL pool, packet writer, or resource bag |

### One module product, two execution adapters (`#583`)

- **Native Rust (default):** Source-built independent crates, deterministic composition, explicit rebuild/restart (no dynamic Rust ABI, sandbox, panic containment, or hot reload).
- **Wasm (mandatory product, operator-optional activation):** Wasmtime host with a versioned Core Wasm ABI and Rust + C reference guests proving multi-language support. No ambient filesystem/network/DB access; bound guest memory, execution fuel across nested calls, callback depth, host actions, and payload sizes.
- **Single executor per module ID:** Native and Wasm modules coexist and compose in one host, but startup rejects duplicate module IDs, incompatible API/state versions, unavailable capabilities, and conflicting exclusive policies before callbacks run.
- **Shared semantic contracts:** Native and Wasm share typed inputs/results, error categories, state versions, and capabilities without exposing backend IDs, query guards, or `&mut Player`/`Map`/`hecs::World`.
- **State portability:** Switching native ↔ Wasm with existing durable state requires an executor-independent format or explicit validated conversion; unsupported switches fail closed at startup while retaining data/history.

## 3. Three extension contracts and reentry rules

| Contract | Timing | Required semantics |
| --- | --- | --- |
| **Pre-decision policy** | Named decision point (e.g., XP/progression, chat) | Typed validated contribution; deterministic ordering/conflicts/provenance; core retains final integrity checks |
| **Scoped behavior** | Inside an admitted owner phase (NPC/encounter) | Bounded queries, actions, and immediate read-after-action results; explicit reentry and partial-effect rules |
| **Confirmed notification** | Documented completion boundary | Cannot retroactively veto a committed operation; owned payload with explicit delivery/idempotency semantics |

### Synchronous behavior, reentry, and locks

- C++ encounter hooks (e.g., `boss_anomalus.cpp` phase/cast/summon, `JustSummoned`, evade → `Reset`) perform synchronous actions and read resulting state immediately; failure of a later action does not roll back earlier applied effects.
- Release short host-managed state borrows before reentrant callbacks; reject stale outer snapshots after nested mutations via incarnation/revision checks.
- **Hard lock invariant:** No synchronous map/entity guard crosses `.await`, blocking I/O, or packet/command delivery. Intentional async operation gates (e.g., exclusive money fences) require explicit lock order, cancellation, and recovery contracts.

## 4. State, identity, and durability

- Separate **protocol GUID**, **private incarnation-checked runtime handle**, and **durable module scope/key** (never persist an ECS entity ID).
- Declare each state field's scope (incarnation, encounter, map instance, character, account) and disposal/transfer rules on reset, despawn, transfer, logout, and shutdown.
- Keep completion rewards and receipts coherent (single transaction in one DB, or idempotent operation token + recovery protocol across DBs; unknown `COMMIT`, retry, and schema upgrade must never duplicate rewards).
- `rustycore-db` remains the sole schema migration authority (`mod_<id>_*` tables only). Keep **disable execution**, **remove code retaining data/history (tombstone)**, and **explicit purge** distinct operator actions.

## 5. Selective private `hecs` decision

- **Selected:** Private, selective `hecs` behind canonical `Map` ownership for composable map-local entity/behavior state, retaining cohesive `Player`/`Unit`/domain aggregates for invariants. No global ECS, scheduler replacement, or public ECS queries.
- **Status:** The finite V2 conformance proof (frozen host, third-crate independent state, native + Rust-Wasm + C-Wasm mixed execution, stale-write rejection) passed within lab limits. Production Wasmtime Core Wasm ABI v1 integration shipped under `#583` (closed); private `hecs` storage remains reserved as an optional internal optimization if future profiling demands it.
- **Reopen rule:** Reopen only for a demonstrated `hecs`-specific obstacle (unavoidable duplicate authority, contract failure, or unacceptable cost after bounded repair); fallback is cohesive aggregate + generic state registry.

## 6. Delivery sequence and `#583` acceptance

| Milestone | Scope and completion gate | Gate |
| --- | --- | --- |
| `#584` core | Remaining group/raid/pet/transport/vehicle ownership, selective `hecs` production integration, and C4 physical splits ([c4-physical-split-plan.md](c4-physical-split-plan.md)) | Precedes `#583` production integration |
| `#583` modules | Shared hooks/state/lifecycle, native + Wasmtime (Rust/C guests) mixed execution, durable reward/receipt, real Git operator lifecycle (`install → update → disable/remove → purge`) | Waits for `#584` core; does not block unrelated gameplay macros |
| `#153` audit | Independent terminal audit of completed `#584` core, `#583` product, physical/logical ratchets, and bounded exceptions | After `#584` and `#583` merge |

### `#583` acceptance proofs

1. **Independence:** External module repos using public API only; zero-module neutrality preserved.
2. **Execution portability:** Native-only and Wasm-enabled builds; equivalent Rust-native, Rust-Wasm, and C-Wasm scenarios; mixed composition, duplicate-executor rejection, ABI/capability/fuel limits.
3. **Stateful behavior & lifetime:** Action success/failure, read-after-action, synchronous reentry, timers/reset/despawn, multi-module composition/conflict, two-session/map transfer, stale incarnation, shutdown.
4. **Durability & operator lifecycle:** Real MariaDB restart/relogin, rollback, unknown `COMMIT`, cancellation, duplicate suppression; real Git `v1 → v2` upgrade, compatibility rejection, tombstone retention, and purge.
5. **Diagnostics:** Explainable policy contributions/order/conflicts and structured failure diagnostics without secrets.

### Reanalysis checkpoints — evidence before replication

| Checkpoint | Gate question |
| --- | --- |
| First production `#584` storage/operation vertical | Does one complete operation pass real admission, canonical lifetime/save, ordered publication, controlled I/O, and physical/logical budgets before scaling the pattern? |
| `#584` C4 closeout (before `#583` production integration) | Do all remaining owners, persistence classifications, and `physical-files --terminal` / bounded exceptions hold at validated HEAD? |
| `#583` first real external-module integration | Can independent modules exercise shared hooks, state, native/Wasm execution, and durable lifecycle without core patches? |
| `#153` terminal audit | Independently verify merged `#584` + `#583` against all contracts; known implementation work stays with `#584`/`#583`. |
| `#47` Part-1 exit → `#48` Part-2 | Refresh whole-port inventory at the playable exit before decomposing Part 2 (`#48`). |

### Deferred design TODO — safe hot reload

Deferred to post-`#583` `#99` work (excluded from `#584`/`#583` acceptance): separately evaluate reloadable data/config vs Wasm restart-free swap with drain safe-points, versioned state migration, and fail-safe retention of the previous usable module (native code continues to require rebuild/restart).

## 7. Validation and key anchors

- Run `./tools/validate-full --base origin/3.4.3` on clean committed candidates; require production-linked integration tests (not `cfg(test)` fixtures alone), paired captures for wire/order changes, and real MariaDB restart tests for durability claims.
- Core Rust anchors: `crates/wow-map/src/map/entity_world.rs`, `crates/wow-map/src/manager/player_owner.rs`, `crates/wow-module-api/src/`, `tools/modules/{compose.py,rustycore-module}`, `crates/wow-database/src/migration/`.
- Core C++ anchors (`/home/server/woltk-trinity-legacy/src/server/`): `Player.cpp:2189-2226` (XP hooks), `boss_anomalus.cpp:81-170,232-241` (reentrant encounter state), `TemporarySummon.cpp:249-264`, `CreatureAI.cpp:219-242`, `InstanceScript.cpp:374-473`, `Map.cpp:666-813`, `WorldSession.cpp:64-108`.
