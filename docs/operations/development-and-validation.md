# Development and validation (`forever`)

RustyCore `forever` (WoW Forever `1.60.1.70170` Beta x64) uses a single validator (`./tools/validate-full`) for local development and GitHub CI, paired with isolated loopback fixtures and a disposable Auth DB for build-70170 runtime testing without touching live services.

## Toolchain and required checkout layout

- **Rust toolchain:** pinned in `rust-toolchain.toml` (Rust `1.98.0`, edition `2024`).
- **Protobuf compiler:** `PROTOC=/home/ubuntu/.local/protoc/bin/protoc` (`protoc` 28.3).
- **Parallelism:** defaults to `CARGO_BUILD_JOBS=2` on the dev host (override with `CARGO_BUILD_JOBS=1` if RAM is tight; hosted CI uses `$(nproc)`).
- **Required sibling checkout:** the workspace resolves sibling path dependencies even with optional extractor features disabled. Keep `rustycore-extractors` beside `rustycore` at reviewed revision `d8f4044f63f4d47fcb44d655d11cea90889ec8ea` (see [README.md](../../README.md#required-checkout-layout)):

```bash
git clone https://github.com/alseif0x/rustycore-extractors.git ../rustycore-extractors
git -C ../rustycore-extractors checkout d8f4044f63f4d47fcb44d655d11cea90889ec8ea
```

- **Dev-profile optimization (`Cargo.toml` `[profile.dev]`):** `debug = 1`, `split-debuginfo = "unpacked"`, `[profile.dev.package."*"] opt-level = 2`, and `[profile.dev.build-override] opt-level = 1` keep debug link times low and prevent crypto, protobuf, SQLx, and data-crate decoding paths from running at unoptimized debug speed.

## Local-first policy and CI

First-party PRs targeting `forever` authored by exact GitHub login `alseif0x` validate locally and skip hosted PR build/review queues; external authors run the configured hosted checks. Every push to `forever` and scheduled audits run the workspace workflow in [`.github/workflows/rust-ci.yml`](../../.github/workflows/rust-ci.yml).

- Keep the exact login allowlist (`alseif0x`); never broaden trust to `COLLABORATOR` or `MEMBER`.
- Humans and agents run the exact same non-interactive `./tools/validate-full` command and check its real exit code.

## Validation modes (`./tools/validate-full`)

Run from `/home/server/rustycore` with `PROTOC=/home/ubuntu/.local/protoc/bin/protoc`:

```bash
# Fast hygiene (seconds): git diff --check, trailing whitespace, changed .py/.sh/.json
# syntax, doc links on changed .md files, and cargo fmt --all --check.
./tools/validate-full --quick --base origin/forever

# Fast local dev loop: --quick + scoped cargo check/test for changed crates
# (skips slower architecture/inventory scans).
./tools/validate-full --working --base origin/forever

# Scoped PR acceptance (default): full policy/architecture checks, doc links across all
# tracked .md files, and cargo check/test across the affected reverse-dependency closure.
./tools/validate-full --base origin/forever

# Full workspace audit (runs on push to forever and scheduled CI).
./tools/validate-full --workspace

# Inspect the selected execution plan without running checks, or run only policy checks.
./tools/validate-full --plan --base origin/forever
./tools/validate-full --part policy --base origin/forever
```

### Working rules

- **Do not mask exit codes.** Never pipe validator or Cargo output through `| head` or `| grep` in a way that hides a non-zero exit status; redirect to a log file if needed and verify the command's own exit code.
- **Keep one warm `target/` cache.** Work on feature branches in `/home/server/rustycore` with `CARGO_TARGET_DIR="$PWD/target"`. Run heavyweight Cargo builds and test campaigns sequentially—never launch parallel builds on the same host.
- **Focused checks while coding.** Run crate-scoped feedback before full PR acceptance:

```bash
CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=2 \
  PROTOC=/home/ubuntu/.local/protoc/bin/protoc \
  cargo test --locked -p wow-world --lib <test_filter>
```

- **Docs-only or script-only follow-ups.** After code acceptance is green on a branch, a docs-only follow-up needs `--quick` (plus any touched script unit tests), citing both the validated code SHA and the follow-up SHA.
- **Direct architecture checks.** `./tools/validate-full` invokes architecture checks automatically when Rust or policy paths change (exhaustive `session-ownership-check check` is under a recorded Forever bounded hold in [EXISTING-CODE-DEFECTS.md](../migration/EXISTING-CODE-DEFECTS.md); `--syntax-only` and snapshot-policy consistency remain enforced). To run them directly:

```bash
python3 tools/architecture/check_architecture.py check
python3 tools/architecture/check_architecture.py self-test
PROTOC=/home/ubuntu/.local/protoc/bin/protoc CARGO_BUILD_JOBS=2 \
  CARGO_TARGET_DIR="$PWD/target/arch-tools" \
  cargo run --release --locked \
  --manifest-path tools/architecture/handler-contract-check/Cargo.toml \
  --bin session-ownership-check -- check --syntax-only
```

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

Scope this to a subshell `( ... )` and use a clean shell for cross-compilation or release builds.

## Forever runtime and database isolation

Forever build-`70170` login, realm-list, and world-probe exercises run exclusively against isolated loopback fixtures under `target/forever-login` backed by a disposable Docker MariaDB Auth schema (`auth_forever_70170`).

- **Strict isolation.** Never touch live binaries, live systemd services, live ports (`1119`/`8081`/`8085`/`8086`), or live/shared databases (`auth`, `characters`, `world`, `hotfixes`) without explicit operator authorization.
- **No committed secrets or client data.** Keep generated TLS certificates, private configs, local passwords, raw packet dumps, and extracted client resources outside Git (under private runtime directories or `target/forever-login`).
- **Build-70170 runbook.** Follow [forever-login.md](forever-login.md) for provisioning the disposable `auth_forever_70170` container, loopback BNet fixture, `tools/wow-test-bot/forever_bnet_smoke.py`, and build-70170 world-probe contracts.

See [live-client-debug.md](live-client-debug.md) for capture/debugging notes, [db-bootstrap.md](db-bootstrap.md) for inherited four-schema MariaDB bootstrap, and [tools/wow-test-bot/README.md](../../tools/wow-test-bot/README.md) for bot harnesses.
