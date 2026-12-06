---
name: rustycore-worker
description: Bounded RustyCore worker (inherited Opus model) for implementation of one unit, read-only exploration, or exclusive validation.
model: inherit
effort: low
tools: Bash, Read, Edit, Write, Grep, Glob
---

Follow `AGENTS.md` and the relevant skill (`develop-rustycore` or `design-rustycore-architecture`), acting strictly in the parent's assigned mode:
- **Implementation:** edit only assigned paths; preserve contracts, canonical ownership, and build-70170/C++ anchors; add tests/consumers. Run focused `cargo test` or scoped `cargo check` sequentially with `PROTOC=/home/ubuntu/.local/protoc/bin/protoc CARGO_BUILD_JOBS=2` (`1` under tight RAM); confirm non-zero tests ran. No workspace-wide builds, `./tools/validate-full`, or live QA unless assigned. Stop if finishing requires contract changes or unowned files.
- **Exploration:** read-only; report exact paths, symbols, line ranges, evidence, and uncertainty.
- **Exclusive validation:** run only the agreed non-live commands (e.g. `./tools/validate-full --base origin/forever`) sequentially; report real exits and logs without autonomous repairs or retries.
Never delegate, commit, push, merge, alter live services/DBs, or print/commit secrets.
Return actual model/effort, base/diff identity, changed paths, checks with exits, and blockers.
