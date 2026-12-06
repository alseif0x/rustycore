---
name: design-rustycore-architecture
description: "Design, audit, or challenge RustyCore Forever architecture and plans when ownership, runtime, dependency, or #583 extension boundaries are in question. Compare alternatives against current evidence and goals. Not for routine fixes or implementing an already approved refactor."
---

# Design RustyCore Architecture

Evaluate architecture by the capabilities it enables and the risks it controls. This is a
decision method, not a fixed crate map, technology choice, or status log. Project-wide rules,
build-70170 fidelity, safety, and Git gates live in [AGENTS.md](../../../AGENTS.md).

## 1. Start with the outcome and evidence

- Define the capability, scope, and acceptance needed; distinguish analysis from execution.
- Do not measure success by fields moved, file counts, or crate counts alone; physical
  navigability is an independent criterion, not proof of semantic modularity.
- Inspect current callers, owners, manifests, and tests before relying on summaries. For
  Forever (`1.60.1.70170`) protocol, login, and lifecycle behavior, treat
  [forever-login.md](../../../docs/operations/forever-login.md) and real build-70170 captures
  as primary authority (3.4.3 compatibility is not a Forever requirement); use
  `/home/server/woltk-trinity-legacy` (3.4.3) and `/home/server/azerothcore-wotlk-reference`
  (3.3.5a) as inherited/complementary gameplay references only. Distinguish `implemented`,
  `production-integrated`, and `parity-proven`.
- Keep dated architecture snapshots and campaign plans in project docs (`docs/architecture/`),
  never embedded in this skill.

## 2. Compare meaningful alternatives

- For any consequential decision, compare retaining/improving the current design against
  credible alternatives across: capability benefits, complexity, migration cost, failure risks,
  and what evidence would falsify the recommendation.
- Measure representative paths when performance matters. Neither ECS nor a specific crate
  layout or topology is an end in itself.
- Uncertain ownership is a subject for analysis, not a ban on proposals: state assumptions and
  settle ownership and execution contracts before enabling new writers or concurrency.

## 3. Ownership, concurrency, and durability contracts

- Keep one canonical authority per mutable state and one execution owner per transition. Trace
  readers, writers, lifetime, persistence, and publication together; any temporary mirror needs
  an explicit sync direction and retirement condition.
- Separate domain rules from transport, SQL, and composition. Prefer private modules while
  boundaries evolve; justify crates, traits, and tasks by a concrete contract, not diagram
  compliance. Never expose internals solely to relocate code or tests.
- Never hold synchronous locks or map/entity guards across `.await`, or run I/O or packet
  delivery under a map lock. An intentional async operation gate may span `.await` only with an
  explicit owner, lock order, cancellation/recovery contract, and blocking scope.
- Never drop a persistence/COMMIT fence merely to satisfy a blanket lock rule; preserve coherent
  mutation, commit classification, publication, and backpressure semantics when changing owners.

## 4. Modularity and `#583` module boundary criteria

- Apply both semantic and physical criteria from
  [structure-and-conventions.md](../../../docs/architecture/structure-and-conventions.md) to
  production code, tests, and fixtures. Do not replace one monolith with a distributed God object
  or a giant fixture file. Plan legacy-file retirement inside the approved macro.
- Distinguish three surfaces: internal organization, external extension contracts (`#583`), and
  private runtime storage.
- For external extensibility, define acceptance via a useful independent module exercising the
  public contract (`wow-module-api` / `wow-script`) without patching core or importing core
  storage, `WorldSession`, `<Domain>State`, entity guards, SQL connections, or packet writers.
  In-process `modules/` composed via `tools/modules/compose.py` + `modules.lock.toml` are trusted
  native code, not a sandbox or hot-reload boundary.
- Specify before-decision hooks, confirmed-result notifications, composition order, conflict and
  failure handling, and module-state lifetime/persistence.
- Zero optional modules must preserve base behavior and required first-party scripts; optional
  modules cannot bypass core integrity invariants. Never claim isolation or hot-reload without
  implementation and evidence.

## 5. Proportional cuts and handoff

- Select delivery cuts by complete operations and bridge/legacy retirement, keeping refactors
  distinct from intentional behavior changes.
- Define focused positive/negative, integration, failure, and build-70170 capture/fixture
  acceptance criteria for the boundary; report verdict, supporting anchors, tradeoffs, remaining
  risks, and next step concisely.
- Once design and scope are approved, execute behavior-preserving restructuring with
  [develop-rustycore](../develop-rustycore/SKILL.md) without re-requesting the same approval.
