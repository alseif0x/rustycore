# capture-diff — C++ (PKT) vs Rust Packet Capture Diff Harness

`capture-diff` parses C++ **PKT 3.1** captures (`src/pkt.rs`) and RustyCore
packet dump directories (`src/rustdump.rs`), normalizes both into a common
packet model (`src/model.rs`), and compares them opcode-by-opcode with
optional semantic comparators (`src/semantic/`) and provenance/lineage
verification (`src/lineage/`).

## CLI Usage

```bash
# List committed flows in crates/capture-diff/flows/:
cargo run -p capture-diff -- list

# Diff a committed flow (golden C++ capture vs reference Rust capture):
cargo run -p capture-diff -- diff login

# Diff a committed flow against a freshly recorded Rust dump directory:
cargo run -p capture-diff -- diff login --rust target/captures/login/rust

# Ad-hoc diff without a flow directory:
cargo run -p capture-diff -- diff --cpp some.pkt --rust some/dump/dir

# Fail with non-zero exit if the diff drifts from the accepted baseline:
cargo run -p capture-diff -- diff login --strict

# Enforce a ready required-flow contract (exact shape, lineage, empty baseline):
cargo run -p capture-diff -- verify-required loot-single-item-claim
cargo run -p capture-diff -- verify-required creature-spell-casting

# Inspect packet sequence of a single PKT file or Rust dump directory:
cargo run -p capture-diff -- show <PKT|DUMPDIR>
```

Additional subcommands:

- `import <flow> --cpp <PKT> --rust <DIR> [--from-opcode ...] [--until-opcode ...] [--ignore-opcode ...] [--direction s2c|c2s|both] [--strict]` — trims a raw C++/Rust pair, validates its raw capture manifests, hashes inputs/outputs into `capture-lineage.json`, and installs the derived flow artifacts.
- `update-baseline <flow> [--rust <DIR>]` — rewrites a flow's `baseline.json` from the current diff.

## Recording a Rust Packet Dump

Set `RUSTYCORE_PACKET_DUMP_DIR=<dir>` when starting the world server to write
framed per-packet dump files and metadata compatible with `capture-diff`:

```bash
RUSTYCORE_PACKET_DUMP_DIR=target/captures/my-flow/rust <world-server-binary>
```

On the C++ side, enable `PacketLogFile` + `LogsDir` in the reference
worldserver configuration to emit a standard PKT 3.1 `.pkt` file.

## Forever `1.60.1.70170` Scope & Inherited `3.4.3` Baselines

The committed scenarios under `crates/capture-diff/flows/` (such as `login`,
`stand-state`, `rested-xp-kill`, `loot-single-item-claim`,
`creature-spell-casting`, `detour-chase-around-obstacle`,
`vendor-extended-cost-purchase`, `cuf-login-order`, `equipment-set-save`, and
`void-storage-query`) and the semantic decoders tested under `tests/*.rs` are
**inherited `3.4.3` baselines**. They are preserved as self-contained unit
and golden regression coverage for the `capture-diff` crate itself, not as
build-70170 protocol proof.

All active **WoW Forever `1.60.1.70170`** authentication, BNet, client-data,
and wire-capture workflows live under:

- [Forever `1.60.1.70170` runbook](../../docs/operations/forever-login.md)
- [Forever QA probes](../../tools/wow-test-bot/README.md)

## Testing the Crate

```bash
cargo test -p capture-diff
```

The crate's integration tests (`tests/*.rs`) verify the diff engine, lineage
validation, semantic comparators, and committed flow goldens without needing
a live server or database.
