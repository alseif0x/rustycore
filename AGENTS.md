# AGENTS.md

Shared operating guide for agents working in RustyCore. Start here for repository instructions.
Use current code to establish implementation state and versioned C++/capture evidence
to establish required base-server behavior. Neither old documentation nor existing Rust
is correctness proof. This guide does not override explicit user scope or approval gates.

## Project and sources of truth

- Repository: /home/server/rustycore; remote: https://github.com/alseif0x/rustycore.git.
- Target-version reference: /home/server/woltk-trinity-legacy (3.4.3).
- Complementary gameplay reference: /home/server/azerothcore-wotlk-reference (3.3.5a).
  The pinned source checkout and its coverage are recorded in docs/README.md.
- Target: full functional parity with the TrinityCore-derived WoW 3.4.3 server, not a
  smaller compatible subset. A bounded milestone never silently reduces the full port.
- Target `3.4.3` explicitly for work on this client version. GitHub's default branch is
  `forever`, which has its own development and CI configuration. One implementation macro-issue, one feature branch,
  one PR into 3.4.3. Main is only an optional stable release pointer; releases are tags.
  Follow-ups explicitly continuing the closed #1241 distribution programme inherit its phase rules below.
- Toolchain is declared in rust-toolchain.toml / Cargo.toml (currently Rust 1.98, edition 2024).
- Development host is aarch64; hosted runners are x86_64. Label machine-dependent evidence.
- Local protoc: /home/ubuntu/.local/protoc/bin/protoc. Set PROTOC for protobuf-dependent builds.
- Write documentation, checkpoints, and new or updated explanatory code comments in English.

Start each session with:

~~~bash
cd /home/server/rustycore
git status --short --branch
git log --oneline --decorate -8
sed -n '1,80p' docs/migration/STATE.md
~~~

Read the active issue/checkpoint and relevant changes before relying on them. Review
code-bearing changes against exact C++ paths for affected behavior; documentation-only
changes do not require a new whole-port audit or create a new parity base.

Documentation entry point: [docs/README.md](docs/README.md). Current authorities:

- [STATE.md](docs/migration/STATE.md): dated state and evidence boundaries, not an undated guarantee.
- [PORT_PLAN.md](docs/migration/PORT_PLAN.md) and GitHub #49: execution order, including the
  architecture track; issue numbers themselves are not execution order.
- [EXISTING-CODE-DEFECTS.md](docs/migration/EXISTING-CODE-DEFECTS.md): reported defects,
  each requiring current reproduction/contrast before being treated as still open.
- [Session checkpoint](docs/architecture/session-578-checkpoint.md): #578 acceptance and remaining work.
- [Modularity/ECS plan](docs/architecture/modularity-and-ecs-plan.md): current design and proof gates.
- [Ownership boundaries](docs/architecture/ownership-and-boundaries.md) and
  [module design](docs/architecture/module-design-guidelines.md): semantic/physical policy.
- Runtime ADRs and [clock trace](docs/architecture/runtime-clock-phase-trace.md): relevant
  decisions and dated evidence; verify current spawn/call paths before changing runtime owners.

The historical subsystem index and inventories preserve evidence from their recorded revisions.
Read them for a specific historical question, not as a mandatory session preflight.
Update the owning current document instead of creating another competing plan or status log.

## Scope, autonomy and completion

- Review-only requests mean inspect/report without mutations. An explicit request to review
  and fix documentation authorizes those document changes, not gameplay implementation.
- Continue authorized work through its acceptance criteria; a helper, commit or passing test
  is not an automatic stopping point. Small validated slices belong inside the approved
  macrodeliverable, not automatic micro-issues, micro-PRs or requests to "continue".
- Resolve routine uncertainty through inspection and tests. Ask only for material missing
  information that evidence cannot settle, new authority, or a material scope/design choice.
- Reuse explicit approval for its task, targets and conditions. Do not request it again unless
  those materially change or approval is withdrawn. Preserve explicit new-design review gates.
- "Test environment" is not blanket permission for destructive actions, publication or deployment.
- A stop condition pauses the affected mutation, not safe investigation. Resume when evidence
  resolves it within scope; do not force changes through unresolved behavior or overlapping work.
- Keep development agile and lean: work in the primary checkout (`/home/server/rustycore`)
  on feature branches with one warm `target/` cache instead of creating extra worktrees unless
  strictly needed for parallel work.
- Reuse the persistent local QA sandbox (`qa_auth`, `qa_characters`, `qa_world`, `qa_hotfixes`
  with `/home/server/trinity-legacy-install/etc/qa-{bnetserver,worldserver}.conf` and
  `tools/qa/reset_qa_sandbox.sh`) instead of dumping/cloning 4 databases per run; reuse an
  already-running loopback QA server across consecutive checks when practical.
- Never touch live services (`/home/server/rustycore/target/deploy/live/*`, ports
  1119/8081/8085/8086) or live schemas (`auth`, `characters`, `world`, `hotfixes`) without
  explicit operator authorization.
- Distinguish local completion from publication. No push without explicit authorization;
  push/PR creation does not authorize merge, deployment, restart or destructive database work.
- Keep documentation proportional: put detailed per-PR evidence on the PR/issue and update
  `docs/migration/STATE.md` only for real milestones or integration checkpoints, not long essays
  for every small fix.
- Do not claim an issue complete from a partial slice, or manual-test-ready without actually
  installing/restarting the target build and exercising the required client/runtime scenario.
- Follow real dependencies. Safe inspection and explicitly allowed isolated experiments may
  proceed before a production prerequisite, but do not enable production paths ahead of their gate.

## Fidelity and implementation

For protocol, gameplay, database, lifetime, persistence and runtime behavior:

1. Identify the complete in-scope operation and current callers/owners.
2. Locate exact C++ classes/functions before changing or approving the behavior. Use a real
   client/server capture when C++ is incomplete or ambiguous; do not silently invent parity.
3. Freeze relevant packet metadata/bytes/connection/order, admission/phase, state authority,
   transactions, rollback/unknown-COMMIT, cancellation, recovery and publication semantics.
4. Implement the smallest coherent faithful change with positive/negative and relevant
   integration/failure tests. Separate structural movement from intentional behavior changes.
5. Update the owning checkpoint/acceptance with exact source anchors, code targets, command,
   SHA, result and remaining boundary. Existing inventory gaps may be closed only with real
   implementation evidence; no new #NEXT row or percentage calculation for every helper.
6. Keep coherent changes and local checkpoints; under level 1 they may be explicitly
   unvalidated. Validate proportionally during the explicit completed-delivery acceptance
   and commit coherent validated changes on the issue branch before publication or issue
   completion. Continue remaining authorized work; publication retains its own gate.

Audit behavior against the relevant versioned C++ paths and appropriate real captures.
The user approved AzerothCore as a complementary source for missing or suspect gameplay in
the Classic fork; neither core is complete or infallible, and shared ancestry is not independent
proof. Compare the complete operation, scripts and effective data before adapting its logic.
Keep 3.4.3 packet layouts, IDs/data schemas, admission and lifecycle contracts explicit: 3.3.5
wire formats or SQL are not drop-in replacements. Resolve version differences using target-build
evidence and an explicit behavior contract; record source SHA/functions and retained uncertainty.
A #1241 move-only step is exempt from a new C++ re-audit (see the programme note below).
Use secondary references selectively for the active responsibility, not as a new whole-port audit.
If an affected comment/test relies on an unsupported earlier analysis,
locate the C++ equivalent and correct the evidence before approving the behavior. Pause an
unresolved mutation while continuing safe inspection; resume from evidence within scope, or ask
for a material choice/new authority that evidence cannot settle. An intentional departure requires
an explicit contract. A legacy bug repair must not be hidden inside a behavior-preserving refactor.

Do not bulk-close inventory rows or report planning/test-debt work as gameplay progress.
Use implemented, production-integrated and parity-proven as distinct evidence levels.

## Architecture and skills

Use [orchestrate-rustycore](.agents/skills/orchestrate-rustycore/SKILL.md) for development
coordination. The integrator can carry a bounded correction through its callers and tests
directly. Delegate a coherent operation when the integrator can advance independent work.
The skill owns the exact routes:

| Runtime | Route file | Client defaults |
|---|---|---|
| Claude Code / `ocx claude` (default) | `routes/claude.md` (Opus parent, Opus `rustycore-worker`) | `.claude/settings.json`, `.claude/agents/` |
| OpenCode Go | `routes/go-mix.md` (DeepSeek orchestrator, Luna builder) | `opencode.json`, `.opencode/` |
| DSH Web `go-mix` (only if the user chooses it) | `routes/go-mix.md` | preset `go-mix` in `~/.dsh` |
| Codex | `routes/codex.md` (Sol parent, Luna worker) | `.codex/config.toml`, `.codex/agents/` |

A session applies only its own runtime's route. Client defaults do not override runtime
permissions; inspect effective runtime evidence before claiming which route ran.

The orchestration skill also owns the **decision authority** rule: substantive technical
decisions (parity and behaviour contracts, intentional departures from the reference, slice
scope and cut points, ownership boundaries and design) are made by the reviewer tier at high
effort and are **not parked on the human operator**. Only runtime/database/destructive
operations and material changes to the objective's scope are reserved to the human; a
decision that needs one of those is recorded as a bounded hold — decision taken, the exact
capture that closes it, and what is forbidden meanwhile — while the rest of the work
continues.

Use the existing architecture skill for boundary/design questions and the safe-refactor skill
for approved behavior-preserving restructuring. They apply the maintained project documents;
they are not separate frozen architecture snapshots.
Day-to-day structure guide for any code change: [develop-rustycore](.agents/skills/develop-rustycore/SKILL.md).

- Require both correct semantic ownership and manageable production/test/fixture files.
  The module-design guide owns the numeric budgets and bounded exception policy.
- Prefer private modules/submodules before crates. No crate/trait per helper, universal
  context, second mutable mirror, extra lock or public field merely to relocate code.
- Keep one canonical authority and execution owner per transition; trace readers, writers,
  lifetime, persistence and publication together. A detached Player is not automatically missing.
- Preserve C++ phase order and established persistence fences. No synchronous map/entity guard
  across await, I/O or packet delivery under a map lock. Intentional async operation gates need
  explicit lock order, cancellation/recovery and blocking-scope contracts.
- Read the current runtime composition and relevant trace; do not infer clock count or
  scheduling ownership from a stale summary, registration enum or an ECS dependency.
- PacketHandlerEntry is the single opcode registration and call source. Inspect
  crates/wow-world/src/session/registry.rs and actual registrations for the current thunk
  signature; do not copy an outdated snippet or reintroduce a dispatcher opcode match.
  Keep exact-set metadata/registration tests for changes to that boundary.
- #133 was closed on 2026-09-09. #578/#585/#587/#588/#589/#716/#718/#722/#737 are
  integrated and closed in their bounded scopes. The current architecture plan and
  STATE.md own the selected delivery and its evidence; do not infer current status
  from older dated checkpoints or wait for #133 to close again.
  The technical gate remains required core #584 → native/Wasm product #583 → independent
  audit #153. #584 tracks outstanding core and acceptance work after the C0 retirement.
  #583 owns the preserved M0–M4
  native/Wasm product and does not block an unrelated gameplay macro, while its
  production integration waits for the required core work. The Rust/Wasm/C mixed
  product remains mandatory even though its operator activation is optional.
  Select the next prepared responsibility from the current STATE.md and refactor
  completion plan; this operating guide does not keep a second dated next-issue list.
  Analyze each responsibility before defining its macro,
  include cross-crate consumers and preserve scoped regression/live acceptance. These
  evidence reviews do not add routine approvals or authorize merge/runtime operations.
- After playable M6.2/#47, perform the fresh whole-port planning pass before decomposing
  Part 2/#48. Do not prematurely create its child issue tree.

## Validation

Implement the complete authorized delivery first, including its tests and consumers;
then run affected acceptance tests, applicable QA and publication validation when the
explicit acceptance campaign begins. During implementation use the default level-1
working mode: continue writing tests and coherent local checkpoints, but do not run
automatic validation at internal boundaries or at the end of local implementation.
During implementation, whoever owns the edit runs the first meaningful check against
the target that compiles the changed behaviour or test, including a consuming crate.
For a Rust regression use the correct package, target (`--lib`, `--bin` or `--test`),
features and filter. Confirm the case ran. Use a scoped compile when that answers the
question. A focused Cargo test already compiles its target. Skip the preliminary check of
that same target unless you need a separate compile-only result. Keep one incremental cache
for the development branch across edits and checkpoints. Keep Cargo commands sequential across
invocations and default to `CARGO_BUILD_JOBS=2` on this 4-vCPU / 23 GiB host (drop to `1` if
available RAM is tight). This is coding feedback.
Report implementation/unvalidated work separately from accepted evidence. At final
acceptance, fix findings and rerun affected evidence as needed. An explicit user
request for an earlier diagnostic run remains authoritative. Do not claim unexecuted
evidence as passing.

### #1241 wow-world split programme

The closed #1241 and #1263 programmes used the following phase-specific acceptance.
It applies to follow-ups that explicitly inherit it. See
[wow-world-distribution-plan.md](docs/architecture/wow-world-distribution-plan.md):

- It uses one PR per phase (F0, F1, ...) or per domain, merged continuously into 3.4.3,
  instead of one long-lived branch.
- A move-only step (R2: no semantic change, no rename, no new canonical path) keeps its
  C++ anchors unchanged and needs no new C++ re-audit or per-helper source comparison.
  Track behavior changes separately and attach parity evidence to the owning issue.
- The level-1 deferral does not apply. Each #1241 PR must compile
  (`cargo check -p wow-world --all-targets` plus the moved domain's crate), pass the moved
  domain's tests (R3) and pass the R1 net-move check
  `python3 tools/architecture/net_move.py check --base origin/3.4.3`.
- In the approved F4 extraction, moved items/fields may become `pub` inside internal
  `publish = false` `wow-world-*` crates only where a concrete cross-crate consumer needs
  that access. Review each widening and re-export; keep narrower visibility for members
  used only inside their defining crate. Preserve one authority and invariant-bearing
  operations, without adding wrappers, clones or new mutable paths just to relocate code.
  `publish = false` is not isolation. External module APIs must not expose Session,
  domain storage or these internal states; #583's module contract remains separate.
- The maintained distribution plan §10 owns the single candidate-bound acceptance
  campaign. Workers do not run a duplicate campaign at internal handoffs. Across crate
  moves preserve the union of test identities, cfg/features and ignored state, rather
  than requiring the historical total to remain in the origin crate alone.

### Local development levels

The default working command is `./tools/validation-v2` with no profile. It selects
canonical profile `none` (numeric alias `1`), prints **NOT VALIDATED**, performs no
Git, Rust, `protoc`, metadata (including Cargo metadata), lock or check command, writes no acceptance
manifest, and exits `0` only as an acknowledgement. That exit is not validation.

Level `2` (`quick`) is the bounded hygiene pass: Git diff/whitespace checks, changed
shell/JSON/Python syntax, optional `actionlint`, and `cargo fmt` for routed workspace
or standalone tools. Cargo fmt may inspect manifests, but level 2 does not run
`cargo check`, `cargo test`, `cargo build`, `cargo run`, locked dependency metadata,
the protobuf probe, or self-test/architecture/contract suites.

Level `3` (`final`) preserves the current final acceptance. Required architecture,
production-integration, capture and live evidence remains scope-dependent and is not
silently replaced by the level alias. `audit` and `self-test` remain expert explicit
commands, not additional daily levels. When a consumer needs final evidence, use
`./tools/validation-v2 verify --manifest <path> --require-profile final` (or another
explicit canonical profile) so a level-2 manifest cannot be accepted as final.

The full required acceptance remains necessary before an authorized publication or
issue completion. Push, merge, runtime and hosted-CI authority are unchanged. No
validation level permits fabricating parity, ignoring source contracts or closing an
issue without its required evidence.

The user's ordinary local acceptance budget is ten minutes for the complete campaign,
including the required additional checks, on this host with the active warm cache.
Measure coding/error-repair time separately. Use `final --timings` to locate compilation
cost within that same run; record the full campaign start/end and any checks outside it.
Exceeding 600 seconds means the performance target is not met. Do not hide the overrun,
split it into nominally separate ten-minute checks, repeat a failed campaign unchanged,
or remove acceptance to claim success. Cold bootstrap and exhaustive/live acceptance
remain explicit separate costs and must not be passed off as the ordinary warm run.

Plan acceptance once for the completed delivery. The commands below are scope-dependent
examples, not a checklist to run before `quick` and again before `final`. `final` already
checks affected downstream test targets and runs the changed libraries' complete suites;
credit the focused cases actually executed by those suites. Add the required integration,
ownership, capture or live evidence they do not cover. Do not run a separate workspace
check or identical library suite just to warm up `final`. After a failure, fix the related
findings together and rerun the affected acceptance; new code still needs final evidence
at its committed candidate. Do not use repeated Cargo calls as a search/automatic-edit
loop for consumers that can be found by inspection. A zero-test filter proves nothing.

The parent owns validation scheduling, or assigns one exclusive validation executor.
Run heavyweight builds, tests, exhaustive scans and live QA sequentially, including
across worktrees; no worker starts its own parallel campaign. Check for active work
and available RAM/disk before launching. On this 4-vCPU / 23 GiB host default to two Cargo jobs
(`VALIDATION_V2_CARGO_JOBS=2` when RAM headroom is healthy; fall back to `1` under memory
pressure). Do not kill unrelated processes to obtain resources. Agent-count limits are not
resource locks.
Live runtime QA uses a debug `world-server` candidate built from the committed head against
the persistent `qa_*` sandbox (reusing the loopback server across sequential checks when
practical); release builds are reserved for deployment or a documented need for release speed.
Architecture checkers build in the checkout-local `target/arch-tools` and print a
scan-root banner naming the checkout.

Keep direct Cargo and runner commands on the same per-worktree target directory; the
runner defaults to `<checkout>/target` and respects explicit `CARGO_TARGET_DIR`. For
standalone manifests set it to the checkout's absolute `target` too. Do not share one
target across active worktrees. Follow the disk and long-running-command procedures in
`docs/operations/validation-v2.md`: preserve the active incremental cache, clean inspected
inactive build artifacts first, retain real exit codes, and track an existing background
task instead of launching a duplicate after its foreground wait expires.
For ordinary debug builds on the native aarch64 GNU development host, use the
[per-worktree LLD setup](docs/operations/local-first-development.md#native-aarch64-debug-linking)
with the stock compiler. Keep explicit linker choices.

Use [validation-v2](docs/operations/validation-v2.md) and
[local-first development](docs/operations/local-first-development.md) for the actual profiles.

~~~bash
./tools/validation-v2                              # level 1 / none: acknowledgement only
./tools/validation-v2 2 --base origin/3.4.3       # quick hygiene
./tools/validation-v2 3 --base origin/3.4.3       # final acceptance
~~~

At completed-delivery acceptance, select the real library/binary/integration target
and set `PROTOC`, `CARGO_BUILD_JOBS=2` (or `1` under tight RAM) and the checkout
`CARGO_TARGET_DIR` for any required direct Cargo checks or tests. Level 2 does not run those
Cargo checks; level 3/final and the issue-specific acceptance campaign do. Never re-run full
`final` for docs-only or QA-script-only follow-up commits after code `final` is already green;
run level 2 (`quick`) plus the affected script tests and cite both the validated code SHA and
the follow-up SHA.

Choose the real library/binary/integration target; do not assume every crate has a library.
Run affected production-linked integration targets explicitly when required; library tests
alone do not establish production composition. Record evidence at the actual tested SHA.

Ownership/module acceptance commands (select by affected scope, not per helper):

For an acceptance requiring architecture policy, its fixtures and syntax ownership, use
`./tools/validation-v2 final --base origin/3.4.3 --architecture --timings` to run their
combined checks inside the same timed manifest. This replaces the three separate commands
below and final's duplicate physical/hotspot scans; retain any required exhaustive inventory,
terminal, production-integration and live acceptance that the combined command does not cover.

~~~bash
PROTOC=/home/ubuntu/.local/protoc/bin/protoc cargo run --release --locked \
  --manifest-path tools/architecture/handler-contract-check/Cargo.toml \
  --bin session-ownership-check -- check --syntax-only
python3 tools/architecture/check_architecture.py check
python3 tools/architecture/check_architecture.py self-test
~~~

The Session check without --syntax-only recomputes the exhaustive persistence inventory.
Use it for an explicitly requested relevant audit, actual inventory changes or required
macro/terminal acceptance, not routine helpers. Metadata-only plan changes still require
the applicable preserved persistence-reference and snapshot-policy consistency checks.
Never blindly regenerate a baseline to hide drift; review the semantic delta and tighten
ceilings after validated retirement. Keep changed TSV schemas valid; the R8 ledger has nine
tab-separated columns. Do not pipe checks through a command that masks their exit status.

Before an authorized push, validate the committed publication candidate:

~~~bash
./tools/validation-v2 final --base origin/3.4.3
~~~

Use the publication-evidence rules in `docs/operations/validation-v2.md`: unrelated
untracked documents do not require a new worktree or recompilation when their lack
of build/test influence is verified. Preserve them and record the manifest's actual
dirty status. Reuse green evidence for unchanged code with a validated documentation-only
delta; never relabel an earlier run as having tested a later SHA.

For exactly alseif0x-authored PRs, local final plus focused evidence is the required gate;
configured hosted validation/reviewer jobs intentionally skip. External authors retain
`Full validation` on the proposed merge and `Codex reviewer verdict` on the PR head.
Never broaden trust to an author-association role.
Every push to `3.4.3` runs the whole-workspace audit in GitHub Actions. Local publication uses the final profile. Preserve explicit issue acceptance even when a profile is green.

Capture-diff applies to changed bytes, metadata, connection or observable order. Fresh
action-specific captures are distinct from regression goldens. Live lifecycle/runtime changes
need authorized runtime QA; real durability claims need real DB/restart/relogin evidence,
not only mocked futures. Missing runtime authority does not block remaining safe local work.

## Runtime and sensitive data

The integrated QA bot is tools/wow-test-bot, outside the root workspace. Read its README and
RUSTYCORE_SMOKE.md plus the relevant operation guide before use. Live modes can write auth,
session or character data; scope the target/accounts and obtain any required runtime authority.
Preserve useful QA improvements in the integrated tool, not only in /tmp; record structured
scenario results. Bot code existing does not establish live acceptance.

Use `worldserver.conf` and `bnetserver.conf`. The world service supports the legacy
`WorldServer.conf` fallback. For Battle.net, pass `--config` to select a mixed-case filename.
The services use the `auth`, `characters`, `world` and `hotfixes` MariaDB schemas. Read the
operation guide/current config safely before acting; documentation is not runtime authorization.

Never print, stage or commit credentials, local configs, certificates/keys, secret-bearing logs,
DB URLs with secrets, built binaries or private QA configuration. Use environment/local ignored
configuration for secrets. A file being ignored does not make it safe to print.

## Git and local work

Reuse the active issue branch. At first implementation branch creation use:

~~~bash
gh issue develop <N> --repo alseif0x/rustycore --base 3.4.3 --checkout
~~~

Target `3.4.3` explicitly. Use `Closes #<N>` only when all acceptance criteria are met.
For a partial delivery, use `Refs #<N>` and record the remaining work on the issue.
After an authorized push, create the PR if it
does not already exist; update the existing PR rather than duplicating it. Resolve or explicitly
defer actionable review findings and resolve conversations before an authorized merge.
Do not infer merge authority from a commit, push or PR request.

Use rg for search and apply_patch for manual edits. Preserve unrelated dirty work and other
agents' changes; inspect overlaps before relying on them. Stage exact validated paths only.
Do not revert, delete or overwrite unrelated work to obtain a clean tree.

AGENTS.md and the selected .agents/skills resources are tracked shared instructions.
Other local agent/workflow paths may be ignored; consult git ls-files and .gitignore rather than
assuming. Do not force-add private local context unless explicitly requested. Keep one source
for each rule; retire or redirect superseded guidance without discarding useful evidence.
