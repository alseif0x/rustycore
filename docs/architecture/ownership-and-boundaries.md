# RustyCore ownership and dependency boundaries

**Current status (2026-12-06, `forever`):** `#133`, `#578`, `#585`–`#589`, `#716`, `#718`, `#722`, `#735`, `#737`, `#743`, `#1233`, `#1241`, `#1263`, `#1355`/`#1356` (legacy creature owner retirement), and `#584:C4` physical splits (`2cce27564`) are integrated and closed in their bounded scopes. The active architecture gate is **remaining `#584` logical core → `#583` native/Wasm module product → `#153` independent terminal audit**. Branch status lives in [STATE.md](../migration/STATE.md), build-70170 protocol contracts in [forever-login.md](../operations/forever-login.md), inherited port scope in [PORT_PLAN.md](../migration/PORT_PLAN.md) / `#49`, and remaining core deliverables in [refactor-completion-plan.md](refactor-completion-plan.md).

Machine-readable rules live in `tools/architecture/dependency-policy.json` and `tools/architecture/architecture-issue-ledger.json`, enforced by `python3 tools/architecture/check_architecture.py check` and `./tools/validate-full`.

## Decision

RustyCore remains a **modular monolith** grounded in versioned C++ and build-70170 capture evidence for behavior, state ownership, and update order while using Rust-native physical boundaries:

1. Preserve **one canonical mutable owner** per gameplay concept (no second state mirror, extra `Arc<Mutex<_>>`, or wider public API just to move code).
2. Prefer private modules/submodules inside an owning crate before introducing a new crate.
3. Freeze packet metadata/bytes, phase order, admission, persistence, and capture contracts before moving a responsibility; separate structural moves from behavior fixes.
4. Keep no synchronous map/entity guard across `.await`, blocking I/O, or packet/command delivery.
5. Apply both semantic ownership and physical navigability budgets ([module-design-guidelines.md](module-design-guidelines.md) and [c4-physical-split-plan.md](c4-physical-split-plan.md)).
6. Use private, selective `hecs` behind canonical map ownership while retaining cohesive domain aggregates ([modularity-and-ecs-plan.md](modularity-and-ecs-plan.md)); `#583` delivers the mandatory native/Wasm (Rust + C guest) module product with operator-optional Wasm activation.

### Session-kernel boundary (`wow-session` vs `wow-world`)

`wow-session` owns only the logical realm/instance connection routing and cross-socket ordering (`#297`). The remaining session application families stay in `wow-world` / `wow-world-*` so `wow-session` never acquires gameplay, map, or persistence dependencies:

| Family | Why it stays in application (`wow-world` / `wow-world-*`) | Owner / gate |
| --- | --- | --- |
| `dispatch` + `registry` | `PacketHandlerEntry` is the sole opcode registration/call source (`wow-handler` supplies shared vocabulary; concrete `WorldSession` thunks stay in `wow-world`). | `#584` / `#153` |
| `admission` | Packet-rate accounting and spoof-ban application over SQLx-free `PacketSpoofBanPersistencePortLikeCpp`. | `#584` |
| `lifecycle` | Character claims, active/detached `Player` lifetime, loot fences, and `PlayerLifecyclePortLikeCpp` orchestration. | `#584` |
| `driver` | Session world/map phase execution coordinated with `world-server`'s canonical map update loop ([runtime-clock-phase-trace.md](runtime-clock-phase-trace.md)). | `#584` / `#153` |
| `mailbox` | Typed gameplay `SessionCommand` delivery and durable backpressure rails. | `#584` / `#153` |
| `directory` | Presence/addressability, generation fences, and delivery handles (canonical gameplay reads resolve from `Player`/`Map`). | `#584` / `#153` |

## Dependency direction

Every workspace crate belongs to one category in `tools/architecture/dependency-policy.json`:

| Category | Allowed workspace dependencies |
| --- | --- |
| `foundation` | `foundation` only |
| `domain-runtime` | `foundation`, `domain-runtime` |
| `application` | `foundation`, `domain-runtime`, `application` |
| `adapter-platform` | inward layers and other adapters |
| `composition` | all production layers; owns process wiring |
| `tooling` | may consume production layers; production must not consume tooling |

- **Strict exact allowlists:** `wow-network`, `wow-packet`, `wow-data`, and `wow-session` carry exact direct-dependency allowlists so transport/wire/catalog boundaries cannot silently drift back toward gameplay or SQL.
- **External dependency ratchet:** Inward `foundation`, `domain-runtime`, and `application` crates (plus `wow-network`, `wow-packet`, `wow-data`) allowlist direct third-party `normal`/`build` dependencies by exact package + canonical crates.io registry source.
- **Internal `wow-world-*` crates:** Restricted by `restricted_packages` in `dependency-policy.json` so domain crates remain acyclic and never reach `wow-world` or `wow-world-application`.
- **Reserved empty crates:** Tracked in `reserved_packages` against their owning issues (`wow-combat` `#29`, `wow-spell` `#30`, `wow-pvp`/`wow-achievement` `#48`).
- **Exception ratchet:** Every workspace or external exception must name an open `tracking_issue` in `architecture-issue-ledger.json` and becomes an error immediately once the underlying edge disappears.

## Guardrails and baseline ownership

Each checked-in architecture baseline has one authoritative enforcer. Never regenerate a baseline merely to make checks green; every baseline delta must be reviewed against C++/build-70170 anchors and tests.

| Baseline file (`tools/architecture/`) | Pins | Enforced by |
| --- | --- | --- |
| `dependency-policy.json` | Allowed workspace/external edges, restricted packages, exceptions | `check_architecture.py check` |
| `runtime-ownership-ledger.json` | Curated logical-owner hotspot ceilings and runtime ownership rows | `check_architecture.py check` / `hotspot-ratchet` |
| `physical-file-policy.json` | Completed `584:C4` checkpoint, 44 shim ceilings, vendored SHA-256 | `check_architecture.py physical-files` (`--terminal` at closeout) |
| `handler-module-policy.json` | Logical module ownership of `PacketHandlerEntry` and `dispatch_packet` | `check_architecture.py check` + `handler-contract-check` |
| `world-handler-contract.tsv` | Exact registered world opcode contract rows | `handler-contract-check` + production integration test |
| `session-ownership-policy.json` | `WorldSession` fields, impl owners, `SessionResources`, `SessionCommand`, direct-registry AST rows | `session-ownership-check check --syntax-only` |
| `persistence-access-snapshot.json` | Exhaustive production + test-fixture persistence accesses | `session-ownership-check check` (exhaustive audit) |
| `persistence-boundary-policy.json` | Persistence boundary classification derived from workflows | `session-ownership-check check` |
| `persistence-boundary-workflows.json` | Reviewed semantic workflow annotations (DB, affinity, order, failure) | `session-ownership-check check` |
| `runtime-clock-phase-trace.json` | Traced production clocks, `delivers_under_map_guard = false`, test anchors | `check_architecture.py check` |
| `architecture-issue-ledger.json` | Issue numbers, dependencies, and mirrored GitHub open/closed states | `check_architecture.py check` + `session-ownership-check` |

### Deliberate baseline updates and issue-state sync

1. Identify the semantic owner, cite C++ / target-build anchors, and add focused positive/negative tests before updating a baseline.
2. Remove obsolete exceptions or allowlist entries in the same commit that removes the edge.
3. Issue states in `architecture-issue-ledger.json` are derived via `python3 tools/architecture/check_architecture.py refresh-issue-state`; `check` stays offline and hermetic.
4. Run `./tools/validate-full --base origin/forever` on the clean committed candidate before publication.

## Refactor sequence

This deterministic topological sequence is checked offline against `tools/architecture/architecture-issue-ledger.json` (`validate_documented_sequence` in `tools/architecture/check_runtime.py`). Historical closed items are grouped by completed wave in exact ledger order; active open items remain `#584` (parent coordination), `#583`, and `#153`:

1. Guardrails, trainer/acquisition & battle-pet durability (closed): #131, #135, #143, #146, #148, #144, #156, #163, #164, #157, #158, #159, #160, #161, #142, #154, #134, #181, #185, #186.
2. Analyzer hardening, clock trace, composition split & initial persistence ports (closed): #204, #205, #206, #208, #210, #213, #214, #218, #220, #223, #188, #136, #187, #150, #151, #139, #152, #200, #286.
3. SQLx-free Player, admission, social, loot, group & saga persistence ports (closed): #384, #386, #388, #390, #392, #394, #396, #398, #400, #402, #404, #406, #408, #410, #412, #414, #416, #418, #420, #422, #424, #426, #428, #430, #432, #434, #436, #438, #440, #442, #444, #446, #448, #450, #452, #454, #456, #458, #460, #462, #464, #466, #468, #470, #472, #474, #476.
4. SQLx-free world/hotfix startup catalog ports & `wow-data -> wow-database` removal (closed): #478, #480, #482, #484, #487, #489, #491, #493, #495, #497, #499, #501, #503, #505, #507, #509, #511, #513, #515, #517, #519, #521, #523, #526, #528, #530, #532, #534, #536, #538, #540, #542, #544, #546, #548, #550, #552, #554, #556, #558, #562, #564, #566, #568, #570, #572, #574.
5. Registry encapsulation, directory/group/mailbox relocations & broadcast-mirror retirement (closed): #189, #192, #193, #194, #197, #198, #199, #195, #196, #138, #191, #137, #190, #140, #252.
6. Lifecycle/physical splits, initial module tooling & `wow-session` kernel boundary (closed): #182, #183, #184, #224, #225, #226, #227, #228, #229, #230, #231, #270, #359, #297, #378.
7. Canonical Player/Map foundation, operation contracts & `wow-world` domain split (closed): #578, #585, #588, #587, #589, #716, #718, #722, #737, #743, #735, #1233, #1263.
8. Active target product & terminal audit (open): #583 (stateful native/Wasm gameplay modules after required core), #153 (independent terminal architecture audit).
