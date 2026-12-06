# capture-diff — C++ (PKT 3.1) vs Rust packet capture diff harness

Compares decrypted, uncompressed C++ TrinityCore captures (`.pkt` 3.1) against
RustyCore packet dumps (`RUSTYCORE_PACKET_DUMP_DIR` `.bin`/`.meta` pairs) on a
normalized `(direction, connection_id, opcode, body)` model.

## Common commands

```bash
# Diff the committed login flow (golden C++ capture vs reference Rust capture):
cargo run -p capture-diff -- diff login

# Diff against a fresh Rust capture directory:
cargo run -p capture-diff -- diff login --rust target/captures/login/rust

# Ad-hoc comparison without a registered flow:
cargo run -p capture-diff -- diff --cpp some.pkt --rust some/dump/dir

# Regression gate (exit non-zero if the diff drifts from expected-divergences.json):
cargo run -p capture-diff -- diff login --strict

# Strict milestone gate (ready status, empty baseline, pinned shape & lineage):
cargo run -p capture-diff -- verify-required loot-single-item-claim
cargo run -p capture-diff -- verify-required creature-spell-casting

# Inspect or re-pin flows:
cargo run -p capture-diff -- list
cargo run -p capture-diff -- show <PKT|DUMPDIR>
cargo run -p capture-diff -- update-baseline <flow>
```

Run the crate's committed golden and semantic comparator tests with:

```bash
cargo test -p capture-diff
```

## What it reports

The diff engine aligns captures per direction using LCS on opcodes and classifies
four divergence types:

- **MISS / EXTRA** — packet present only on C++ (`MISS`) or only on Rust (`EXTRA`).
- **ORDER** — moved packet drops out of the common subsequence (`MISS` + `EXTRA`).
- **VALUE** — aligned packet whose body bytes differ (reports first offset + hex preview).
- **ROUTE** — aligned packet sent on the wrong socket (`0` = Realm, `1` = Instance).

## Capture formats

| Side | Mechanism | On disk |
|------|-----------|---------|
| C++  | `PacketLogFile` in `worldserver.conf` | one **PKT 3.1** binary (`PacketLog.cpp`) |
| Rust | `RUSTYCORE_PACKET_DUMP_DIR` env var | flat `.bin` + `.meta` pairs (`world_socket.rs`) |

Both sides log decrypted, uncompressed packets with their connection role
(`connection_id`: `0` Realm, `1` Instance).

## Recording Rust captures in the persistent `qa_*` sandbox

Keep raw capture artifacts out of git (e.g. under `target/captures/`, which is
gitignored). Use the sandbox CLI to run a candidate `world-server` with
`RUSTYCORE_PACKET_DUMP_DIR` enabled without touching live services or schemas:

```bash
# 1. Reset qa_auth + qa_characters (refuses if sandbox world-server is running)
tools/qa/sandbox.py reset

# 2. Start sandbox bnet-server + world-server with packet dumping enabled
tools/qa/sandbox.py start \
  --world-exec target/debug/world-server \
  --dump-dir target/captures/<flow>/rust

# 3. Drive the scenario with wow-test-bot against sandbox ports 16881/16885/16886
tools/qa/sandbox.py run-bot \
  --account TESTBOT1@bot.local \
  --plan /path/to/plan.json \
  --report target/captures/<flow>/bot-report.json

# 4. Stop the sandbox when done (or reuse it across consecutive scenarios)
tools/qa/sandbox.py stop
```

## Committed flows and semantic comparators

Each committed flow under `flows/<name>/` contains:

```text
flows/<name>/cpp.pkt                    # C++ PKT 3.1 golden
flows/<name>/rust/                      # Reference Rust dump (.bin/.meta)
flows/<name>/expected-divergences.json  # Accepted-divergence baseline
flows/<name>/flow.json                  # Description + directions
flows/<name>/requirement.json           # Optional strict contract + attestation
flows/<name>/capture-lineage.json       # Optional RAW/import/output hashes
flows/<name>/capture-provenance/        # Optional retained RAW manifests
```

### Narrow fail-closed semantic comparators

Several committed flows use narrow, fail-closed comparators that normalize only
proven non-deterministic runtime values (never packet direction, socket routing,
malformed payloads, or unrelated fields):

- **`SMSG_LOG_XP_GAIN`** (`rested-xp-kill`) — normalizes only the lower 40-bit
  runtime GUID counter of a nonzero creature victim; all other fields stay exact.
- **`SMSG_SEND_KNOWN_SPELLS`** (`known-spells`) — validates canonical encoding
  and sorts `KnownSpells` / `FavoriteSpells` (unordered C++ `std::unordered_map`).
- **`SMSG_SPELL_START` + `SMSG_SPELL_GO`** (`creature-spell-casting`) — validates
  the complete 3.4.3 `SpellCastData`, correlates caster/CastID/target across
  START→GO, and normalizes only lower 40-bit creature/cast counters + GO timestamp.
- **`SMSG_BUY_SUCCEEDED`** (`vendor-purchase`) — normalizes only the vendor's
  nonzero lower 40-bit runtime counter; `SMSG_ITEM_PUSH_RESULT` stays byte-exact.
- **`SMSG_LOOT_REMOVED` + `SMSG_UPDATE_OBJECT`** (`loot-single-item-claim`) —
  normalizes only the pinned Doctor Maleficus lower 40-bit counter and C++'s
  empty accumulated `UnitData::Power` parent mask fragment (`08 00 10 00 00`).
- **`--ignore-opcode`** (during `import`) — fail-closed to the reviewed periodic
  allowlist (`s2c:0x2DD2`, `c2s:0x3A3D`, `s2c:0x2DD4`).

### Importing a flow

```bash
cargo run -p capture-diff -- import <name> \
  --cpp target/captures/<name>/cpp.pkt \
  --rust target/captures/<name>/rust \
  --from-opcode c2s:0xNNNN \
  --until-opcode c2s:0xMMMM \
  --direction both \
  --strict
```

`verify-required` rejects `awaiting-real-captures` flows, missing artifacts,
non-empty baselines, shape/order/socket mismatches, or lineage hash drift.
The legacy PM2 capture wrappers were retired; historical `ready` flows retain
their committed `capture-provenance/` manifests read-only for `verify-required`.
