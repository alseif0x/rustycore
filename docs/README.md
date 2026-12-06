# Documentation map (`forever`)

Use this page to find the maintained source for a question. On `forever` (WoW Forever `1.60.1.70170` Beta x64), base-server behavior is established by build-70170 captures and versioned C++ references—never by stale documentation, checkboxes, or old percentages.

Start here for Forever work: [Forever setup & extractor layout](../README.md#required-checkout-layout), [Forever runbook](operations/forever-login.md), [Current state](migration/STATE.md), [Development and validation](operations/development-and-validation.md), and [SFMT license notice](licenses/SFMT.txt).

## Status, planning, and defects

| Question | Maintained source |
| --- | --- |
| What is working, locally accepted, or open on `forever`? | [STATE.md](migration/STATE.md) |
| What are the build-70170 protocol contracts, isolated fixtures, and blockers? | [forever-login.md](operations/forever-login.md) |
| What is the inherited Part 1 / Part 2 port coverage map? | [PORT_PLAN.md](migration/PORT_PLAN.md) and [GitHub #49](https://github.com/alseif0x/rustycore/issues/49) |
| What open defects or discrepancies exist in shipped code? | [EXISTING-CODE-DEFECTS.md](migration/EXISTING-CODE-DEFECTS.md) |
| What is the frozen `Player` lifecycle persistence contract? | [player-lifecycle-persistence-contract.md](migration/player-lifecycle-persistence-contract.md) |
| What is the recoverable battle-pet trainer purchase contract? | [battlepets.md](migration/battlepets.md) |

## Architecture and modules

On `forever`, `#133`, `#578`, `#585`–`#589`, `#1241`, `#1263`, `#1355`/`#1356`, and `#584:C4` physical splits (`2cce27564`) are closed in their bounded scopes. The active technical gate is **`#584` (remaining logical core) → `#583` (native/Wasm module product) → `#153` (independent audit)**.

| Question | Maintained source |
| --- | --- |
| What are the workspace layers, naming, and code-placement conventions? | [structure-and-conventions.md](architecture/structure-and-conventions.md) |
| What are the dependency allowlists, guardrails, and baseline owners? | [ownership-and-boundaries.md](architecture/ownership-and-boundaries.md) |
| What are the physical file-size budgets and exception rules? | [module-design-guidelines.md](architecture/module-design-guidelines.md) |
| What remains in `#584 → #583 → #153`? | [refactor-completion-plan.md](architecture/refactor-completion-plan.md) |
| What is the `#584:C4` physical split closeout & shim-retirement status? | [c4-physical-split-plan.md](architecture/c4-physical-split-plan.md) |
| What is the approved selective-`hecs` and native/Wasm module spec? | [modularity-and-ecs-plan.md](architecture/modularity-and-ecs-plan.md) |
| How do I author, compose, and migrate trusted linked modules? | [modules.md](architecture/modules.md) |
| What are the traced production clocks and map-guard delivery invariants? | [runtime-clock-phase-trace.md](architecture/runtime-clock-phase-trace.md) |
| What must a quest reward make durable, and when? | [quest-reward-operation-contract.md](architecture/quest-reward-operation-contract.md) |

## Operations, validation, and QA

| Question | Maintained source |
| --- | --- |
| How do I run `./tools/validate-full`, LLD linking, and Forever fixtures? | [development-and-validation.md](operations/development-and-validation.md) |
| How do I provision build-70170 BNet auth and world probes? | [forever-login.md](operations/forever-login.md) |
| How do I bootstrap inherited MariaDB schemas and `rustycore-db` migrations? | [db-bootstrap.md](operations/db-bootstrap.md) |
| How do I collect native captures and debug live client issues? | [live-client-debug.md](operations/live-client-debug.md) |
| How do I run `wow-test-bot` smoke checks and plans? | [tools/wow-test-bot/README.md](../tools/wow-test-bot/README.md) |
| What are the agent operating rules and skills? | [AGENTS.md](../AGENTS.md), [develop-rustycore](../.agents/skills/develop-rustycore/SKILL.md), [design-rustycore-architecture](../.agents/skills/design-rustycore-architecture/SKILL.md) |
| How is the VitePress public site built (maintained on `3.4.3`)? | [wiki/README.md](wiki/README.md) |

## Captures, licenses, and pinned inventories

- **Third-party notice (`docs/licenses/`):** [SFMT.txt](licenses/SFMT.txt) (BSD-3-Clause notice for Forever's SFMT-19937/SSE2 bridge).
- **Paired architecture captures (`docs/architecture/captures/`):** [1263-post-r3-2026-10-08.md](architecture/captures/1263-post-r3-2026-10-08.md) and [1263-r6-paired-2026-10-10.md](architecture/captures/1263-r6-paired-2026-10-10.md).
- **Machine-pinned C++ inventories (`docs/migration/inventory/`):** `cpp-world-config-registry.tsv` (consumed by `wow-config`), `cpp-client-handlers.tsv` (consumed by `wow-world` dispatch tests), and `cpp-server-opcodes.tsv`.

## Versioned behavioral references

| Reference | Local checkout and observed SHA | Use and limits |
| --- | --- | --- |
| Classic 3.4.3 fork (inherited) | `/home/server/woltk-trinity-legacy`, `a5f8da2ebf5424bf0450ca4e08843ecbf72577bd` | Inherited WotLK gameplay reference; validate wire/schema/gameplay contracts against build `70170` before adopting on `forever`. |
| [AzerothCore WotLK](https://github.com/azerothcore/azerothcore-wotlk) (complementary) | `/home/server/azerothcore-wotlk-reference`, `a5e0e6b8f2bf878cb45cb1dc2251eb1448b9bbc3` | Detached shallow 3.3.5a reference for missing/suspect gameplay; resolve all build-70170 differences before adapting. |

## Keeping documentation lean

- Update the owning canonical doc rather than creating competing status logs or per-PR diaries (detailed command logs and timings belong on PRs/issues).
- Name the audited commit, scope, client build, and evidence kind for status claims.
- Run `python3 tools/ci/check_doc_links.py` (or `./tools/validate-full --quick --base origin/forever`) whenever adding, moving, or removing docs.
