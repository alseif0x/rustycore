# AGENTS.md

Shared operating guide for agents working in RustyCore (`/home/server/rustycore`).
Use current code for implementation state and versioned C++/capture evidence for required
base-server behavior; neither old docs nor existing Rust is correctness proof. This guide
does not override explicit user scope or approval gates.

## Project and sources of truth

- **Target:** full functional parity with the TrinityCore-derived WoW **3.4.3** server, not a
  smaller subset. Target branch `3.4.3` (the GitHub default branch; `forever` stays in the
  background); use one macro-issue, one feature branch (`gh issue develop <N> --repo alseif0x/rustycore --base 3.4.3 --checkout`),
  and one PR into `3.4.3`. `main` is an optional stable pointer; releases are tags.
- **C++ references:** primary 3.4.3 reference at `/home/server/woltk-trinity-legacy`;
  complementary 3.3.5a gameplay reference at `/home/server/azerothcore-wotlk-reference`
  (never drop-in 3.3.5 wire formats or SQL; resolve version differences with 3.4.3 evidence
  and an explicit behavior contract).
- **Toolchain & host:** pinned in `rust-toolchain.toml`, `Cargo.toml`, and `.protoc-version`.
  Local `protoc` is `/home/ubuntu/.local/protoc/bin/protoc` (set `PROTOC` for protobuf builds).
  Development host is `aarch64` (4 vCPU / 23 GiB); hosted runners are `x86_64` — label
  machine-dependent evidence. Write docs, checkpoints, and new/updated code comments in English.
- **Canonical docs:** [docs/README.md](docs/README.md) (entry point),
  [docs/migration/STATE.md](docs/migration/STATE.md) (dated state & evidence boundaries),
  [docs/migration/PORT_PLAN.md](docs/migration/PORT_PLAN.md) (execution order),
  [docs/architecture/structure-and-conventions.md](docs/architecture/structure-and-conventions.md)
  (layers, ownership, budgets), and
  [docs/operations/development-and-validation.md](docs/operations/development-and-validation.md)
  (validation & QA workflow). Update the owning doc instead of creating competing trackers.
- **Skills:** [develop-rustycore](.agents/skills/develop-rustycore/SKILL.md) for day-to-day
  code placement, safe refactoring, and structural traps;
  [design-rustycore-architecture](.agents/skills/design-rustycore-architecture/SKILL.md) for
  ownership, runtime, dependency, or `#583` module boundary decisions.

## C++ parity and implementation contract

1. Identify the complete in-scope operation, all callers/owners, and exact C++ classes/functions
   before changing or approving behavior.
2. When C++ is incomplete or ambiguous, require a real target-build capture; never invent parity.
3. Freeze affected packet bytes/metadata/connection/order, admission/phase, state authority,
   SQL transactions, rollback/unknown-COMMIT handling, cancellation, recovery, and publication.
4. Separate structural refactors from intentional behavior changes; never hide a legacy bug
   repair inside a behavior-preserving move. Any intentional departure from reference behavior
   requires an explicit recorded contract.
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
- **Module boundaries:** prefer private modules/submodules before crates. No crate, trait,
  lock, clone, universal context, or `pub` field merely to relocate code.
- **Phase & durability fences:** preserve C++ update/phase order and established persistence /
  COMMIT fences.
- **Programme gates:** required core `#584` → native/Wasm module product `#583` → independent
  audit `#153`. After playable M6.2/`#47`, run the fresh whole-port planning pass before
  decomposing Part 2/`#48`.

## Development and validation loop

- Work in the primary checkout (`/home/server/rustycore`) on feature branches with one warm
  `target/` cache; avoid extra worktrees unless strictly required for parallel work.
- Run Cargo **sequentially** across invocations with `CARGO_BUILD_JOBS=2` (drop to `1` under
  RAM pressure) and `PROTOC=/home/ubuntu/.local/protoc/bin/protoc`.
- **Long-command heartbeat:** always configure a **180-second** heartbeat whenever running any
  long command, build, or test (`NotificationTimeoutSeconds: 180` on `run_command`; if the
  command is still running when notified, re-arm a 180s `schedule` timer conditioned on that
  task ID so it cancels on completion) to prevent the cache from going cold.
- **While coding:** run focused `cargo test` against the owning package, target (`--lib`,
  `--bin`, `--test`), features, and filter (confirm non-zero tests ran), or scoped `cargo check`.
- **Candidate acceptance:** run ONE `./tools/validate-full` on the committed candidate before
  publication:
  - `./tools/validate-full --working` for fast local iteration while editing;
  - `./tools/validate-full --quick` for docs-only or QA-script-only follow-up commits after
    code validation is already green (cite both validated code SHA and follow-up SHA);
  - `./tools/validate-full` (default) for full committed-candidate acceptance.
- Preserve real exit codes (never mask exits through pipes). Never blindly regenerate a
  baseline to hide drift — review semantic deltas and tighten ceilings after retirement.
- Add scope-dependent capture-diff, production integration, or authorized live QA/restart
  durability checks where library tests are insufficient.

## Safety, runtime, and Git gates

- **Live isolation:** NEVER touch live services (`/home/server/rustycore/target/deploy/live/*`,
  ports `1119`/`8081`/`8085`/`8086`) or live schemas (`auth`, `characters`, `world`, `hotfixes`)
  without explicit operator authorization.
- **QA sandbox:** reuse the persistent local `qa_*` sandbox (`qa_auth`, `qa_characters`,
  `qa_world`, `qa_hotfixes` with `/home/server/trinity-legacy-install/etc/qa-{bnetserver,worldserver}.conf`)
  via `tools/qa/sandbox.py` and `tools/qa/reset_qa_sandbox.sh`, reusing a running loopback
  debug `world-server` across sequential checks instead of cloning 4 databases per run.
- **Secrets:** never print, stage, or commit credentials, local configs (`worldserver.conf`,
  `bnetserver.conf`), certificates/keys, secret-bearing logs, DB URLs with secrets, or
  binaries. A file being gitignored does not make it safe to print.
- **Publication & PRs:** no push, merge, deployment, restart, or destructive DB action without
  explicit authorization; push/PR creation does not authorize merge. Use `Closes #<N>` only
  when all acceptance criteria are met (otherwise `Refs #<N>`). For `alseif0x`-authored PRs,
  local acceptance is the required gate; external PRs retain hosted `Full validation` and
  `Codex reviewer verdict`.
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
