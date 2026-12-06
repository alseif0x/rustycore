---
name: develop-rustycore
description: "Day-to-day placement, conventions, and safe behavior-preserving refactoring for any RustyCore Forever change in wow-world, world-server, world-modules, or wow-world-* domain crates: WorldSession/HubRef/HubMut placement, thunk rule, visibility, drop order, locks, COMMIT fences, include_str! and .gitignore traps, and validation."
---

# Develop and Refactor in RustyCore

Concrete placement rules, structural traps, and safe-refactoring guardrails for `crates/wow-world`,
`world-server`, `world-modules`, and `wow-world-*` domain crates on `forever` (build `1.60.1.70170`).
Project-wide scope, build-70170 fidelity, safety, and Git gates live in [AGENTS.md](../../../AGENTS.md);
layers and file budgets live in
[structure-and-conventions.md](../../../docs/architecture/structure-and-conventions.md); build-70170
protocol/fixture evidence lives in [forever-login.md](../../../docs/operations/forever-login.md).
For unresolved ownership, dependency direction, or new top-level state, use
[design-rustycore-architecture](../design-rustycore-architecture/SKILL.md) first.

## Current layout and measurement

Never rely on memorized counts — inspect `crates/wow-world/src/session/state.rs` directly and run
`python3 tools/architecture/check_architecture.py check` for current physical/policy boundaries.

- `WorldSession` (`crates/wow-world/src/session/state.rs`) holds `core: SessionCore` plus one
  domain member per area (`lifecycle`, `loot`, `inventory`, `spell_state`, `instances`, …) whose
  sub-state structs live in `crates/wow-world/src/session/state/*.rs`.
- `HubRef`/`HubMut` (core, catalogs, config, plus test fixtures) and `hub_ref` / `hub_mut` /
  `split_<group>[_ref|_mut]` live in `session/state/hub.rs`, borrowing disjoint fields.
- Test-only state lives behind `#[cfg(test)] fixtures: SessionFixtures` (`session/state/fixtures.rs`).
- Unit tests live in `crates/wow-world/unit_tests/` mirroring `src/` and mounted via
  `#[cfg(test)] #[path = "../../unit_tests/<mirrored path>.rs"] mod x;`.
- Integration tests (public API, production composition) live in `crates/wow-world/tests/`.

## Where new code goes

- **State:** put domain state in the owning `<Domain>State`; hub data (identity, connection,
  map/registry handles) in `SessionCore`. Never add a top-level `WorldSession` field without an
  architecture decision, and never add a second mutable mirror.
- **Logic:** write `impl <Domain>State`, or `impl HubRef<'_>` / `impl HubMut<'_>` for hub-only
  logic. Pass the narrowest disjoint context (`&mut <Domain>State` + `HubRef<'_>` / `&mut HubMut<'_>`
  via `split_*`). Never pass `&mut WorldSession` into domain logic or add a universal context,
  trait, lock, clone, or `pub` field just to appease the borrow checker.
- **No new `impl WorldSession` fn** except a registered `PacketHandlerEntry` handler, a permanent
  API/hub accessor (e.g. `player_guid()`), or a temporary thunk while unmoved callers remain.
- **Thunk rule:** moved code calls the new owner directly, never a `WorldSession` thunk. The
  change that migrates the last caller deletes the temporary thunk.
- **Test placement & traps:**
  - Put test-only state in `fixtures.<group>` and new unit tests at the mirrored `unit_tests/` path.
  - `#[path]` nesting: a nested `mod x;` inside a `#[path]`-loaded file resolves next to that
    file, not inside a subdirectory named after it.
  - `.gitignore` trap: never introduce a path segment matched by `.gitignore` (use flat filenames
    where needed). Check with `python3 tools/architecture/ignored_sources.py check`.

## Structural invariants and traps

- **Visibility:** use the narrowest visibility that compiles (see `structure-and-conventions.md`).
  Inside internal `publish = false` `wow-world-*` crates, widen a moved member to `pub` only for
  an inspected cross-crate consumer; review re-exports and never expose internal storage or
  `WorldSession`/`<Domain>State` through `wow-module-api`.
- **Drop order:** `WorldSession` declaration order in `session/state.rs` is its drop order. Read
  the header comment before adding or reordering fields; never reorder side-effecting members.
- **Locks & `.await`:** never hold a std, map, or entity guard across a self call, `.await`, I/O,
  or packet delivery.
- **Persistence & COMMIT fences:** preserve each operation's real sequence (`validate ->
  transaction -> commit classification -> canonical application -> publication` for
  commit-before-apply; deferred saves persist a projection and ack only saved incarnations).
  Borrow scopes may narrow, never widen; fence functions move byte-for-byte.
- **`include_str!` tests:** some unit tests pin call text directly in `src/`. Before editing a
  pinned call, find them with `rg -lU 'include_str!\(\s*"[^"]*src/' crates/wow-world/unit_tests`.
- **`wow-world-*` direction & `#583` modules:** `wow-module-api` and `wow-script` stay foundation
  crates — domain crates may depend on them, never the reverse. Hook call points move unchanged
  (same point, order, context); `world-server`/`world-modules` (composed with `modules/` via
  `tools/modules/compose.py` + `modules.lock.toml`) remain the only composition roots.
- **`PacketHandlerEntry` guard:** preserve every `(opcode, SessionStatus, PacketProcessing)` tuple,
  handler name, and uniqueness; keep exact-set registration tests covering moved handlers.

## Safe behavior-preserving refactoring

1. **Separate moves from behavior fixes.** Classify each coherent commit as (a) mechanical
   relocation, (b) boundary extraction, or (c) ownership migration. Fix regressions introduced by
   your slice, but never hide an intentional gameplay/protocol bug fix inside a refactor — land
   behavior repairs separately with build-70170 / C++ evidence.
2. **Map the full surface and freeze the contract first.** Search definitions, `impl` blocks,
   re-exports, callers, registration macros, `cfg`/feature gates, tests/fixtures, locks, queues,
   and SQL. Move one complete feature family, use case, or adapter seam at a time; delete
   superseded state/bridges immediately or document an explicit removal condition.
3. **Keep layers clean.** Keep `main` thin in `world-server`/`bnet-server` (`app` owns bootstrap
   and supervision). Keep protocol DTOs at adapters, SQL rows in repositories, and pure gameplay
   rules out of both. Promote a private module to a crate only after its API stabilizes and
   `cargo tree` confirms downward dependencies.
4. **Review baseline deltas.** Never blindly regenerate field/item baselines, physical rows,
   hotspot ratchets, or handler contracts. Review every semantic delta, tighten ceilings that
   shrank, and justify any raise in one sentence.
5. **Pause on unexpected findings.** If a move exposes a behavior discrepancy, unresolved owner,
   or new mutable mirror, pause that mutation, inspect build-70170 evidence / C++ references, and
   resolve the contract before resuming.

## Focused debugging and acceptance

- **Reproduce faithfully:** use effective build-70170 data, isolated loopback fixtures under
  `target/forever-login`, and real captures rather than stripped fixtures; assert the full action
  (wire payload, state transition, metadata, persistence).
- **Coding feedback:** run focused `cargo test` sequentially with
  `PROTOC=/home/ubuntu/.local/protoc/bin/protoc CARGO_BUILD_JOBS=2` (drop to `1` under tight RAM)
  against the owning package/target/filter; confirm non-zero tests ran. Ensure sibling
  `../rustycore-extractors` is checked out at the pinned revision before running Cargo.
- **Completed delivery:** run `./tools/validate-full --base origin/forever` once on the committed
  candidate (use `--working` while iterating, `--quick` for docs/QA-script-only follow-ups,
  `--workspace` for whole-workspace validation). Add required production integration, capture-diff,
  or authorized isolated fixture checks when affected.
- **Verify before accepting a move:** no logic, `cfg` branch, test, or opcode registration
  disappeared; moved tests still execute; all consumers point to the new owner; no unjustified
  `pub` widening, upward edge, lock order, or mirror appeared; unrelated dirty work is untouched.
