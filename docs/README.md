# Documentation map

Use this page to find the maintained source for a question. Base-server behavior is established by versioned C++ references and target-build (`3.4.3.54261`) captures, never by stale documentation or old percentages.

## Status, planning, and defects

| Question | Maintained source |
| --- | --- |
| What is integrated, verified, or open on `3.4.3`? | [STATE.md](migration/STATE.md) |
| What is the execution order and Part 1 / Part 2 coverage map? | [PORT_PLAN.md](migration/PORT_PLAN.md), [part2-inventory.md](migration/part2-inventory.md), and [GitHub #49](https://github.com/alseif0x/rustycore/issues/49) |
| What open defects or discrepancies exist in shipped code? | [EXISTING-CODE-DEFECTS.md](migration/EXISTING-CODE-DEFECTS.md) |
| What is the frozen `Player` lifecycle persistence contract? | [player-lifecycle-persistence-contract.md](migration/player-lifecycle-persistence-contract.md) |
| What is the recoverable battle-pet trainer purchase contract? | [battlepets.md](migration/battlepets.md) |

## Architecture and modules

On the architecture track, `#133`, `#578`, `#584`, `#583`, `#153`, `#585`–`#589`, `#1241`, `#1263`, and `#1355`/`#1356` are closed. See [audit-153-terminal-report.md](architecture/audit-153-terminal-report.md) for the `#153` terminal audit disposition.

| Question | Maintained source |
| --- | --- |
| What are the workspace layers, naming, and code-placement conventions? | [structure-and-conventions.md](architecture/structure-and-conventions.md) |
| What are the dependency allowlists, guardrails, and baseline owners? | [ownership-and-boundaries.md](architecture/ownership-and-boundaries.md) |
| What are the physical file-size budgets and exception rules? | [module-design-guidelines.md](architecture/module-design-guidelines.md) |
| What was audited and accepted at `#153` terminal closure? | [audit-153-terminal-report.md](architecture/audit-153-terminal-report.md) and [refactor-completion-plan.md](architecture/refactor-completion-plan.md) |
| Which oversized files still owe a `#584:C4` physical split? | [c4-physical-split-plan.md](architecture/c4-physical-split-plan.md) |
| What is the approved selective-`hecs` and native/Wasm module spec? | [modularity-and-ecs-plan.md](architecture/modularity-and-ecs-plan.md) |
| How do I author, compose, and migrate trusted linked modules? | [modules.md](architecture/modules.md) |
| What are the traced production clocks and map-guard delivery invariants? | [runtime-clock-phase-trace.md](architecture/runtime-clock-phase-trace.md) |
| What must a quest reward make durable, and when? | [quest-reward-operation-contract.md](architecture/quest-reward-operation-contract.md) |

## Operations, validation, and QA

| Question | Maintained source |
| --- | --- |
| How do I run `./tools/validate-full`, LLD linking, and the `qa_*` sandbox? | [development-and-validation.md](operations/development-and-validation.md) |
| How do I bootstrap MariaDB schemas and run `rustycore-db` migrations? | [db-bootstrap.md](operations/db-bootstrap.md) |
| How do I collect native captures and debug live client issues? | [live-client-debug.md](operations/live-client-debug.md) |
| How do I run `wow-test-bot` JSON plans against the `qa_*` sandbox? | [tools/wow-test-bot/README.md](../tools/wow-test-bot/README.md) |
| What are the agent operating rules and skills? | [AGENTS.md](../AGENTS.md), [develop-rustycore](../.agents/skills/develop-rustycore/SKILL.md), [design-rustycore-architecture](../.agents/skills/design-rustycore-architecture/SKILL.md) |
| How is the VitePress public site built? | [wiki/README.md](wiki/README.md) |

## Wire audits, captures, and pinned inventories

- **54261 packet audits:** [auction-packets-54261.md](audits/auction-packets-54261.md), [inspect-result-54261.md](audits/inspect-result-54261.md).
- **Verified QA captures (`docs/architecture/captures/`):** paired movement (`46-paired-movement-54261.tsv`), query-player-names (`486-paired-query-player-names-54261.tsv`), creature relocation (`1354-creature-relocation-54261.md`), graphical melee/far-transfer/phase captures (`1342-real-client-2026-11-24.md`, `1342-phase-recalculation-2026-11-25.md`), and loot-money restart QA (`46-qa-54261-2026-11-22.md`).
- **Machine-pinned C++ inventories (`docs/migration/inventory/`):** `cpp-world-config-registry.tsv` (consumed by `wow-config`), `cpp-client-handlers.tsv` (consumed by `wow-world` dispatch tests), and `cpp-server-opcodes.tsv`.

## Versioned behavioral references

| Reference | Local checkout and observed SHA | Use and limits |
| --- | --- | --- |
| Classic 3.4.3 fork (primary) | `/home/server/woltk-trinity-legacy`, `a5f8da2ebf5424bf0450ca4e08843ecbf72577bd` | Target-version C++ oracle. |
| [AzerothCore WotLK](https://github.com/azerothcore/azerothcore-wotlk) (complementary) | `/home/server/azerothcore-wotlk-reference`, `a5e0e6b8f2bf878cb45cb1dc2251eb1448b9bbc3` | Detached shallow 3.3.5a reference for missing/suspect gameplay; resolve all 3.4.3 packet/SQL/schema differences before adapting. |

## Keeping documentation lean

- Update the owning canonical doc rather than creating competing status logs or per-PR diaries (detailed command logs and timings belong on PRs/issues).
- Name the audited commit, scope, and evidence kind for status claims.
- Run `python3 tools/ci/check_doc_links.py` (or `./tools/validate-full --quick`) whenever adding, moving, or removing docs.
