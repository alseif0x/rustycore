# Forever QA Probes & Test Bot (`tools/wow-test-bot`)

This directory hosts the active **WoW Forever `1.60.1.70170`** Python, C#, and
C++ verification probes alongside the inherited (unported) Rust `wow-test-bot`
crate.

For operational setup, isolated Docker databases (`auth_forever_70170`),
`target/forever-login` paths, and acceptance gates, see:

- [Forever `1.60.1.70170` runbook](../../docs/operations/forever-login.md)
- [Development & validation guide](../../docs/operations/development-and-validation.md)

## Active Forever `1.60.1.70170` Python Probes

All probes below are stdlib-only and target isolated local Forever fixtures
(`127.0.0.1:18081` REST, `127.0.0.1:1119` BNet TLS, `127.0.0.1:18085` World).
They never print secrets or mutate production state:

| Script | Responsibility |
| --- | --- |
| `forever_bnet_smoke.py` | Local Forever BNet REST + RPC TLS smoke (`forever_bnet_wire.py` holds bounded wire helpers). |
| `forever_bnet_join.py` | Bounded build-70170 `RealmList::JoinRealm` / ticket assertions (BNet layer only). |
| `forever_database_bootstrap.py` | Creates isolated Forever databases in the disposable auth container from pinned upstream SQL (never resets existing DBs). |
| `forever_client_metadata.py` | Read-only descriptor/schema inspection of a verified build-70170 client binary (never executes the client). |
| `forever_world_probe.py` | One-shot loopback V2 world-connection preamble and optional `AuthSession` shape probe (not a world server). |
| `forever_name_availability_probe.py` | Read-only wire-layout inspection of private build-70170 name-availability requests and optional `FNS1` envelopes. |
| `forever_character_create_probe.py` | Read-only wire-layout inspection of private build-70170 character-creation requests. |

## Hermetic Python Test Suites

Seven hermetic `unittest` suites cover the Python probes with no Docker,
database, network, or client binaries required:

```bash
PYTHONPATH=tools/wow-test-bot python3 -m unittest \
  tools/wow-test-bot/test_forever_bnet_join.py \
  tools/wow-test-bot/test_forever_bnet_smoke.py \
  tools/wow-test-bot/test_forever_character_create_probe.py \
  tools/wow-test-bot/test_forever_client_metadata.py \
  tools/wow-test-bot/test_forever_database_bootstrap.py \
  tools/wow-test-bot/test_forever_name_availability_probe.py \
  tools/wow-test-bot/test_forever_world_probe.py
```

### Opt-in Non-Live Source Oracle Drivers

Two additional drivers compare Rust candidates against pinned target C++ Git
objects in a disposable temporary directory (no DB, client assets, or network):

- `test_forever_spell_traversal_oracle.py` — synthetic container traversal
  oracle (`SkillRaceClassInfoContainer`, `SkillStatusMap`, and spell-container
  iteration). Requires the [working spell-container build prerequisite](../../docs/operations/forever-login.md#working-spell-container-build-prerequisite).
- `test_forever_spell_random_oracle.py` — synthetic seeded SFMT/`frand`
  numerical oracle checking exact float bits and ABI.

Run these only during explicit completed-delivery acceptance, not as routine
per-edit checks.

## Native C# and C++ Probes

- **`client-build-key-probe/`** — hash-pinned Windows C# operator diagnostic
  for build-70170 certificate and character-input inspection (not an ordinary
  CI step or client patcher; never commit its ignored outputs or certificate
  inputs). Its CLI test (`test_character_input_cli.py`) requires a built
  executable via `FOREVER_CHARACTER_INPUT_EXE`.
- **`client-data-probe/`** — operator-only Linux C++ CascLib extractor for
  local build-70170 `.db2` files and validation catalogs under the gitignored
  `target/forever-login/` directory. See
  [client-data-probe/README.md](client-data-probe/README.md) for build,
  extraction, and binary-gated `test_*.py` commands (`FOREVER_CLIENT_DATA_PROBE_BIN`
  / `FOREVER_INITIAL_GT_ORACLE_BIN`).

## Unported Rust `wow-test-bot` Crate

The standalone Rust crate in this directory (`Cargo.toml`, `Cargo.lock`,
`src/`, `config.example.json`, `cast-lifecycle-plan.example.json`) is an
inherited WotLK `3.4.3` headless test client retained outside the main
workspace (`exclude = ["tools/wow-test-bot"]`).

Its `3.4.3` world wire protocol is **not** a Forever `1.60.1.70170` acceptance
tool. For build-70170 world authentication and encryption checks, use the
isolated probes above and the Rust `forever_world_fixture` example documented
in [forever-login.md](../../docs/operations/forever-login.md#strict-build-70170-world-authentication-contract).

Even in login-only mode, running the legacy Rust bot touches live
authentication/player state and may write database rows; run it only within
an explicitly approved disposable fixture.
