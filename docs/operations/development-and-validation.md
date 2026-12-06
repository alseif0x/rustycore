# Development and validation

RustyCore uses a single validator (`./tools/validate-full`) for both local development and GitHub CI, paired with a persistent local MariaDB `qa_*` sandbox for fast runtime testing without touching live services.

## Local-first policy and CI

First-party PRs targeting `3.4.3` authored by exact GitHub login `alseif0x` skip remote `Full validation` and `Codex reviewer verdict` runners so maintainer work is validated locally without runner queues. All other authors run the full hosted checks. Every push to `3.4.3` and the weekly schedule run the whole-workspace audit in [`.github/workflows/rust-ci.yml`](../../.github/workflows/rust-ci.yml).

- Keep the exact login allowlist (`alseif0x`); do not broaden it to `COLLABORATOR` or `MEMBER`.
- The validator is agent-agnostic: humans and agents invoke the same non-interactive command and observe the same exit status.
- Branch protection on `3.4.3` requires linear history, conversation resolution, `Full validation`, and `Codex reviewer verdict`.

## Validation modes (`./tools/validate-full`)

Run all checks from `/home/server/rustycore` with `PROTOC=/home/ubuntu/.local/protoc/bin/protoc`. Parallelism defaults to `CARGO_BUILD_JOBS=2` on the 4-vCPU / 23 GiB dev host (override via `CARGO_BUILD_JOBS=1` if RAM is tight; CI sets `$(nproc)`).

```bash
# Fast hygiene (seconds): git diff --check, trailing whitespace, changed .py/.sh/.json syntax,
# doc links on changed .md files, and cargo fmt --all --check.
./tools/validate-full --quick --base origin/3.4.3

# Fast local dev loop: --quick + scoped cargo check/test for changed crates
# (skips slow architecture/inventory scans).
./tools/validate-full --working --base origin/3.4.3

# Scoped PR acceptance (default): full policy/architecture checks, doc links across all
# tracked .md files, and cargo check/test across the affected reverse-dependency closure.
./tools/validate-full --base origin/3.4.3

# Full workspace audit (runs on push to 3.4.3 and weekly cron).
./tools/validate-full --workspace
```

### Working rules

- **Do not mask exit codes.** Never pipe validator or Cargo output through `| head` or `| grep` in a way that hides a non-zero status; redirect to a log file if needed and check the command's own exit code.
- **Keep one warm `target/` cache.** Work on feature branches in `/home/server/rustycore` and keep direct Cargo calls on `CARGO_TARGET_DIR="$PWD/target"`. Run Cargo commands sequentially—never launch parallel builds against the same host.
- **Focused checks while coding.** Run the specific target that owns your edit before running full acceptance:

```bash
CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=2 \
  PROTOC=/home/ubuntu/.local/protoc/bin/protoc \
  cargo test --locked -p wow-world --lib <test_filter>
```

- **Docs-only or QA-script-only follow-ups.** After code acceptance is green on a PR, a docs-only or QA-script-only follow-up needs `--quick` (and affected `tools/qa/` unit tests), not a repeat full Rust build. Cite both the validated code SHA and the follow-up SHA.
- **Architecture checks.** `./tools/validate-full` runs the architecture policy and `session-ownership-check --syntax-only` automatically when Rust or policy paths change. To run them directly:

```bash
python3 tools/architecture/check_architecture.py check
python3 tools/architecture/check_architecture.py self-test
PROTOC=/home/ubuntu/.local/protoc/bin/protoc CARGO_BUILD_JOBS=2 \
  CARGO_TARGET_DIR="$PWD/target/arch-tools" \
  cargo run --release --locked \
  --manifest-path tools/architecture/handler-contract-check/Cargo.toml \
  --bin session-ownership-check -- check --syntax-only
```

- **Local review.** `./tools/local-review.sh review origin/3.4.3` runs optional local Codex review of a committed diff (`review-uncommitted` for WIP).

## Native aarch64 debug linking

On the native aarch64 Linux dev host, wire GCC to the LLD bundled with Rust `1.98.0` for faster debug links while reusing Cargo incremental artifacts:

```bash
rust_lld="$(rustc --print target-libdir)/../bin/gcc-ld/ld.lld"
if [ -z "${COMPILER_PATH:-}" ] && [ -x "$rust_lld" ]; then
  linker_dir="$PWD/target/native-dev-linker"
  mkdir -p "$linker_dir" && ln -sfnT -- "$rust_lld" "$linker_dir/ld" &&
    export COMPILER_PATH="$linker_dir"
fi
```

Use a subshell `( ... )` to scope it to one command, and use a clean shell for cross-compilation or release builds.

## Persistent local QA sandbox (`qa_*`)

Runtime QA uses an isolated loopback sandbox backed by persistent `qa_auth`, `qa_characters`, `qa_world`, and `qa_hotfixes` schemas and `/home/server/trinity-legacy-install/etc/qa-{bnetserver,worldserver}.conf`.

| Sandbox service | Port | Live port (DO NOT TOUCH) |
| --- | ---: | ---: |
| Battle.net RPC TLS | `16819` | `1119` |
| Battle.net REST | `16881` | `8081` |
| World socket | `16885` | `8085` |
| Instance socket | `16886` | `8086` |

- **Strict isolation.** Never touch live binaries (`/home/server/rustycore/target/deploy/live/*`), live systemd services, live ports (`1119`/`8081`/`8085`/`8086`), or live schemas (`auth`, `characters`, `world`, `hotfixes`) without explicit operator authorization.
- **Fast reset (<0.1s).** `tools/qa/reset_qa_sandbox.sh` (or `tools/qa/sandbox.py reset`) resets test-bot rows in `qa_auth` and `qa_characters` without dumping/cloning `world`/`hotfixes`, and refuses to run if a server is listening on the sandbox world port or if a non-QA schema is passed.
- **Sandbox CLI (`tools/qa/sandbox.py`).** Manages the sandbox lifecycle and reuses an already-running loopback server across consecutive checks:

```bash
# Build debug candidate from the committed head (reserve --release for deployment)
CARGO_BUILD_JOBS=2 PROTOC=/home/ubuntu/.local/protoc/bin/protoc \
  cargo build --locked -p bnet-server -p world-server

# Reset QA state, start loopback sandbox, inspect status, run bot plan, stop
./tools/qa/sandbox.py status
./tools/qa/sandbox.py reset
./tools/qa/sandbox.py start \
  --bnet-exec "$PWD/target/debug/bnet-server" \
  --world-exec "$PWD/target/debug/world-server"
./tools/qa/sandbox.py run-bot \
  --account <qa-account> \
  --plan /path/to/plan.json \
  --report /tmp/qa-report.json
./tools/qa/sandbox.py stop
```

See [live-client-debug.md](live-client-debug.md) for packet capture collection and debugging, [db-bootstrap.md](db-bootstrap.md) for schema setup, and [tools/wow-test-bot/README.md](../../tools/wow-test-bot/README.md) for JSON bot plans.
