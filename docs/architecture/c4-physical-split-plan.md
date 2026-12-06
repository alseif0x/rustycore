# `#584:C4` physical-file split plan (`forever` — CLOSED)

**Status on `forever`:** **`584:C4` is CLOSED** (`2cce27564`, 2026-11-20). All 13 oversized handwritten source files (`C4-1` through `C4-8`) were split under `TERMINAL_LIMIT = 2000`, `584:C4` was added to `completed_checkpoints` in [`tools/architecture/physical-file-policy.json`](../../tools/architecture/physical-file-policy.json), and `python3 tools/architecture/check_architecture.py physical-files --terminal` passed.

## Enforced policy (`tools/architecture/physical_files.py`)

- **Scope & budget:** Every tracked or untracked-unignored source file (`SOURCE_SUFFIXES` or `#!` shebang; excludes SQL, docs, and data) has a `TERMINAL_LIMIT = 2000` line ceiling (`REVIEW_LIMIT = 1000` feeds the cohesion-review counter).
- **Vendored sources:** Exact `vendored` entries record path, upstream URL, and SHA-256 (`crates/wow-recastdetour/vendor/Detour/Source/DetourNavMeshQuery.cpp`). Matching content stays outside handwritten size budgets even in `--terminal` mode; any content drift fails closed until reviewed and rehashed.
- **Checkpoint expiry:** Adding `584:C4` to `completed_checkpoints` causes any remaining `584:C4` row to fail immediately as expired.
- **Test shims:** `tools/architecture/session_method_index.py` (`shim_row_errors`) requires every `crates/wow-world/src/handlers/*_test_shims.rs` file to carry an exact `legacy` ceiling row so shims cannot silently grow.

## Current policy state on `forever`

| Policy category (`physical-file-policy.json`) | Count | Status |
| --- | ---: | --- |
| `completed_checkpoints` | 1 | `["584:C4"]` — closed at `2cce27564` |
| `legacy` rows (`584:C4`) | 0 | All C4-1..C4-8 splits landed and retired |
| `legacy` rows (`1363:shim-retirement`) | 44 | Preserved `handlers/*_test_shims.rs` ratchets (all under 2,000 lines; passes `--terminal`) |
| `vendored` | 1 | `crates/wow-recastdetour/vendor/Detour/Source/DetourNavMeshQuery.cpp` |
| `exceptions` | 0 | No open handwritten exceptions |

## Remaining non-C4 obligations

- **Shim retirement (`1363:shim-retirement`):** Convert scenario call sites in the 44 `handlers/*_test_shims.rs` files to direct free-function calls and retire their rows as test suites move or simplify; no growth above recorded ceilings is permitted.
- **Cohesion follow-ups (`>1000` lines, passing terminal budget):** Files between 1,000 and 2,000 lines remain in the cohesion-review counter (see [module-design-guidelines.md](module-design-guidelines.md)).
- **Logical core obligations (`#584`):** Closing physical C4 does not close `#584`'s remaining logical ownership, persistence, or selective-`hecs` core obligations; see [refactor-completion-plan.md](refactor-completion-plan.md).

The per-slice `C4-1`..`C4-8` split logs and closeout manifests are archived in Git history at [`2cce27564`](https://github.com/alseif0x/rustycore/commit/2cce27564) and [`9aa023b2f`](https://github.com/alseif0x/rustycore/blob/9aa023b2f/docs/architecture/c4-physical-split-plan.md).
