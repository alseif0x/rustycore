# RustyCore local review policy

Review only the changes in the selected diff. Read and follow `AGENTS.md`; do not report
pre-existing problems unless the patch makes them materially worse. Prefer actionable
correctness findings over style suggestions.

This branch targets WoW Forever **`1.60.1.70170`** Beta x64; compatibility with 3.4.3 is not a
Forever requirement. For protocol, login, data-schema, admission, and lifecycle behavior, treat
`docs/operations/forever-login.md` and real build-70170 captures as primary authority. For
inherited gameplay, database, map/runtime, and persistence behavior, contrast the change with the
exact C++ implementation under `/home/server/woltk-trinity-legacy` (3.4.3) and
`/home/server/azerothcore-wotlk-reference` (3.3.5a) where relevant. Existing Rust code, Rust
comments, historical notes, migration percentages, and passing tests are not correctness proof.
If target-build or legacy evidence is incomplete or ambiguous, require real build-70170 capture
evidence rather than guessing.

Check every relevant change for:

- missing target-build or C++ branches, early returns, side effects, ordering, cleanup, and failure paths;
- wrong units or clock domains, persistence timing, restart windows, retries, and idempotency;
- confusion between database spawn IDs, runtime GUIDs, entries, map IDs, instance IDs, and map
  kinds;
- concurrency, lock ordering, ownership, duplicate processing, and per-session versus global
  runtime state;
- packet field order, bit counts, opcodes, registration/dispatch metadata, and recipient fanout;
- fallbacks that override canonical empty/`None` state or make represented-only behavior appear
  live;
- tests that do not exercise both positive and negative behavior, silently run zero cases, rely
  on timing, or assert implementation details instead of observable behavior;
- documentation or migration claims that exceed what code, capture-diff, isolated fixture QA, or
  manual client evidence actually proves;
- unrelated changes, credentials, generated captures, local configs, binaries, or destructive
  automation entering the patch.

For build and workflow changes, also verify exact command equivalence between local and GitHub
execution, the `rust-toolchain.toml` compiler and locked dependency use, pinned `.protoc-version`
handling, shell quoting and exit-code propagation, shallow-checkout behavior, and that safe
default modes never start services or mutate databases. For PRs authored by exactly `alseif0x`
this review is optional local evidence; external PRs retain the configured GitHub reviewer
verdict.

Report each real defect with the narrowest useful file and line range and a P0-P3 priority. Do not
invent speculative findings. Treat the patch as correct only when there are no actionable
findings in its stated scope.
