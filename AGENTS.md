# AGENTS.md

Shared operating guide for agents working in RustyCore (`/home/server/rustycore`).
Use current code for implementation state and build-70170/versioned C++ evidence for required
server behavior; neither old docs nor existing Rust is correctness proof. This guide does not
override explicit user scope or approval gates.

## Project and sources of truth

- **Target:** modern WoW Forever **`1.60.1.70170`** Beta x64; `forever` is the long-lived port
  and GitHub default branch (`--base origin/forever`; WotLK work goes to `3.4.3`). Use one
  feature branch per agreed Forever delivery targeting `forever` explicitly.
- **No 3.4.3 compatibility requirement:** operator-confirmed (2026-10-03). Inherited WotLK code,
  wire formats, and SQL are not 70170 proof — reuse only where target evidence supports it,
  replacing/retiring incompatible paths when integrating Forever owners (not unrelated bulk
  deletion). Experimental waiver limits stay explicit and never waive checks.
- **Required sibling checkout:** `../rustycore-extractors` pinned at
  `d8f4044f63f4d47fcb44d655d11cea90889ec8ea` (`forever-casc`/`forever-navigation` are
  non-optional deps of `wow-world`).
- **Evidence & C++ references:** [docs/operations/forever-login.md](docs/operations/forever-login.md)
  owns build-70170 protocol, login, fixture, and waiver authority; `/home/server/woltk-trinity-legacy`
  (3.4.3) and `/home/server/azerothcore-wotlk-reference` (3.3.5a) are inherited/complementary
  gameplay references only — verify layouts, IDs, schemas, admission, and lifecycle against 70170.
- **Toolchain & host:** pinned in `rust-toolchain.toml`, `Cargo.toml`, and `.protoc-version`
  (`PROTOC=/home/ubuntu/.local/protoc/bin/protoc`). Host is `aarch64`, CI is `x86_64` — label
  machine-dependent evidence. Write docs, checkpoints, and new/updated comments in English.
- **Canonical docs:** [docs/README.md](docs/README.md),
  [docs/migration/STATE.md](docs/migration/STATE.md),
  [docs/migration/PORT_PLAN.md](docs/migration/PORT_PLAN.md),
  [docs/migration/EXISTING-CODE-DEFECTS.md](docs/migration/EXISTING-CODE-DEFECTS.md),
  [docs/architecture/structure-and-conventions.md](docs/architecture/structure-and-conventions.md),
  and [docs/operations/development-and-validation.md](docs/operations/development-and-validation.md).
  Update the owning doc instead of creating competing trackers.
- **Skills:** [develop-rustycore](.agents/skills/develop-rustycore/SKILL.md) for day-to-day
  code placement, safe refactoring, and structural traps;
  [design-rustycore-architecture](.agents/skills/design-rustycore-architecture/SKILL.md) for
  ownership, runtime, dependency, or `#583` module boundary decisions.

## Target fidelity and implementation contract

1. Identify the complete in-scope operation, all callers/owners, and target build-70170
   evidence (plus exact C++ classes/functions for inherited gameplay) before changing or
   approving behavior.
2. When C++ or existing code is incomplete, ambiguous, or 3.4.3-specific, require a real
   build-70170 client/server capture; never invent parity.
3. Freeze affected packet bytes/metadata/connection/order, admission/phase, state authority,
   SQL transactions, rollback/unknown-COMMIT handling, cancellation, recovery, and publication.
4. Separate structural refactors from intentional behavior changes; never hide a legacy bug
   repair inside a behavior-preserving move. Any intentional departure requires an explicit
   recorded contract.
5. Distinguish `implemented`, `production-integrated`, and `parity-proven`. Add focused
   positive, negative, and relevant integration/failure tests; never claim unexecuted evidence.

## Architecture invariants

- **Single authority:** keep one canonical authority per mutable state and one execution owner
  per transition; trace readers, writers, lifetime, persistence, and publication together.
  No second mutable mirror; a detached `Player` is not automatically missing.
- **Locks and `.await`:** never hold a sync/std, map, or entity guard across `.await`, I/O, or
  packet delivery. Intentional async operation gates need explicit lock order, cancellation/
  recovery, and blocking-scope contracts.
- **Opcode dispatch:** `PacketHandlerEntry` (`crates/wow-world/src/session/registry.rs`) is the
  single opcode registration and call source. Keep exact-set registration/metadata tests on
  changes; never reintroduce a dispatcher opcode match.
- **Module boundaries & `modules/`:** prefer private modules/submodules before crates. No crate,
  trait, lock, clone, universal context, or `pub` field merely to relocate code. Trusted
  in-process Rust modules under `modules/` are composed via `tools/modules/compose.py` +
  `modules.lock.toml` (no sandboxing or hot-reload); `wow-module-api` and `wow-script` stay
  foundation crates.
- **Phase & durability fences:** preserve update/phase order and established persistence /
  COMMIT fences.
- **Programme gates:** required core `#584` → native/Wasm module product `#583` → independent
  audit `#153`.

## Development and validation loop

- Work in the primary checkout (`/home/server/rustycore`) beside `../rustycore-extractors` on
  feature branches with one warm `target/` cache; avoid extra worktrees unless strictly
  required for parallel work.
- Run Cargo **sequentially** across invocations with `CARGO_BUILD_JOBS=2` (drop to `1` under
  RAM pressure) and `PROTOC=/home/ubuntu/.local/protoc/bin/protoc`.
- **While coding:** run focused `cargo test` against the owning package, target (`--lib`,
  `--bin`, `--test`), features, and filter (confirm non-zero tests ran), or scoped `cargo check`.
- **Candidate acceptance:** run ONE `./tools/validate-full` on the committed candidate before
  publication:
  - `./tools/validate-full --working` for fast local iteration while editing;
  - `./tools/validate-full --quick` for docs-only or QA-script-only follow-up commits after
    code validation is already green (cite both validated code SHA and follow-up SHA);
  - `./tools/validate-full --base origin/forever` (default) for full committed-candidate
    acceptance, or `./tools/validate-full --workspace` for whole-workspace validation.
- Preserve real exit codes (never mask exits through pipes). Never blindly regenerate a
  baseline to hide drift — review semantic deltas and tighten ceilings after retirement.
- Add scope-dependent build-70170 capture-diff, production integration, or authorized isolated
  fixture/durability checks where library tests are insufficient.

## Safety, runtime, and Git gates

- **Live isolation:** NEVER touch live services (`target/deploy/live`, ports
  `1119`/`8081`/`8085`/`8086`) or live DBs (`auth`, `characters`, `world`, `hotfixes`) without
  explicit operator authorization.
- **Forever isolated fixtures:** run build-70170 auth/world probes under `target/forever-login`
  with a fresh disposable Docker Auth DB (`auth_forever_70170`) per
  [docs/operations/forever-login.md](docs/operations/forever-login.md); never point fixtures at
  shared live realm DBs.
- **Secrets:** never print, stage, or commit credentials, local configs (`worldserver.conf`,
  `bnetserver.conf`), certificates/keys, secret-bearing logs, DB URLs with secrets, or
  binaries. A file being gitignored does not make it safe to print.
- **Publication & PRs:** no push, merge, deployment, restart, or destructive DB action without
  explicit authorization; push/PR creation does not authorize merge. Target `forever`
  (`gh issue develop <N> --repo alseif0x/rustycore --base forever --checkout`); use
  `Closes #<N>` only when all acceptance criteria are met (otherwise `Refs #<N>`). For
  `alseif0x`-authored PRs, local acceptance is the required gate; external PRs retain hosted
  `Full validation` and `Codex reviewer verdict`.
- **Working tree & commits:** preserve unrelated dirty work and other agents' changes; stage
  exact validated paths only and never revert/delete unrelated work for a clean tree. Commit
  messages and PR bodies carry **no AI co-author trailer** and **no "Generated with" line**.

## Delegation and decision authority

- **Disjoint ownership:** parent and workers never edit overlapping files concurrently.
- **Parent owns Git and validation:** the parent integrator owns Git mutations, integration,
  and final acceptance (or assigns one exclusive validation executor); workers never commit,
  push, or spawn child workers.
- **Inspect the real diff:** the parent reviews the actual diff and its consumers, not just a
  worker's summary.
- **Sequential Cargo:** run heavyweight builds, tests, and live QA serially across the host;
  no worker launches a parallel validation campaign.
- **Decision authority:** substantive technical decisions (parity/behavior contracts,
  intentional departures, slice scope/cuts, ownership, design) are made at the reviewer tier
  (high effort) and **not parked on the human operator**. Only runtime/DB/destructive
  operations, publication/merge, and material objective/scope changes are reserved to the
  human; when a decision requires one, record a **bounded hold** (decision taken, exact
  capture/operation that closes it, what is forbidden meanwhile) and continue remaining work.
- **Autonomy:** continue authorized work through its acceptance criteria; reuse explicit
  approval within its stated scope, and treat review-only requests as strictly read-only.
