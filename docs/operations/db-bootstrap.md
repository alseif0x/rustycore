# RustyCore DB Bootstrap & Environment Setup Runbook

> Scope: WotLK Classic **3.4.3** RustyCore using the same four MariaDB/MySQL databases as
> TrinityCore (`auth`, `characters`, `world`, `hotfixes`), with **no TrinityCore build or
> source checkout required**.

This is the single canonical setup guide for preparing a fresh or existing MariaDB/MySQL
environment for RustyCore, verifying cached baseline artifacts, diagnosing database and
endpoint compatibility, and applying schema migrations.

This is an operator runbook, not an instruction to mutate a live realm during a code or
documentation task. Service stops, destructive replacement (`--replace-existing`), SQL
migrations, and live smoke checks require explicit operator authorization for the target
environment. Always take a recoverable backup before mutating a live database, and keep
credentials, private keys, and local configs out of Git and logs.

---

## 1. Platform Prerequisites (Linux & Windows)

### Shared requirements

- **Database server:** MariaDB 10.6+ or MySQL 8.x (InnoDB, `utf8mb4` / `utf8mb4_unicode_ci`).
- **Rust toolchain & `protoc`:** pinned in `rust-toolchain.toml` and `.protoc-version`.
- **Archive extractor:** `7z` / `7zz` (for extracting the pinned `.7z` TDB archive).
- **Client map/vmap/mmap/DBC/DB2 assets:** extracted locally from your own 3.4.3 client
  installation into `DataDir`. Client assets are **never** redistributed by RustyCore.

### Linux (Debian / Ubuntu)

```bash
sudo apt-get install -y mariadb-server mariadb-client p7zip-full pkg-config libssl-dev
export PROTOC=/path/to/protoc   # matching .protoc-version
```

### Windows (PowerShell)

1. Install MariaDB 10.6+ (or MySQL 8.x) and ensure the MariaDB service is running.
2. Install [7-Zip](https://www.7-zip.org/) (`7z.exe` on `PATH`).
3. Install `protoc` matching `.protoc-version` and set `$env:PROTOC = "C:\path\to\protoc.exe"`.
4. Install Rust via `rustup` (it picks up `rust-toolchain.toml` automatically).

---

## 2. Secret-Free Configuration Examples

Start from the checked-in secret-free templates and copy them to an untracked local path
(never commit credentials or private keys):

- Legacy `.conf` templates:
  - [`configs/worldserver.conf.example`](../../configs/worldserver.conf.example)
  - [`configs/bnetserver.conf.example`](../../configs/bnetserver.conf.example)
- Typed JSON templates & offline schemas (see [json-configuration.md](json-configuration.md)):
  - [`configs/worldserver.example.json`](../../configs/worldserver.example.json)
  - [`configs/bnetserver.example.json`](../../configs/bnetserver.example.json)

Replace every `REPLACE_WITH_LOCAL_SECRET` placeholder with local credentials. Prefer
distinct credentials for administrative schema operations (`rustycore-db`) vs. runtime
daemons (`world-server`, `bnet-server`).

---

## 3. Pinned Baseline Manifest & Offline Cache

The supported fresh-install baseline is pinned in source control at
[`database/baseline-manifest.toml`](../../database/baseline-manifest.toml) with exact
immutable origin URL, byte size, verified SHA-256 digest, and provenance/license
(`TDB343.24081`, GPL-2.0). RustyCore **never** falls back to an unpinned `latest` URL.

Keep the artifact cache **outside Git** (for example `$HOME/.cache/rustycore/tdb` on Linux
or `%LOCALAPPDATA%\rustycore\tdb` on Windows).

### Inspect the pinned bootstrap plan (no network, no DB mutation)

```bash
cargo run -p rustycore-db -- bootstrap --plan --json
```

### Acquire into the external cache and verify strictly before import

Download the exact pinned URL listed in `database/baseline-manifest.toml` into your cache
directory (supports resuming partial downloads with `curl -C -`), then verify exact byte
size and SHA-256:

```bash
CACHE_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/rustycore/tdb"
mkdir -p "$CACHE_DIR"
# Download the exact pinned URL from database/baseline-manifest.toml into "$CACHE_DIR"
cargo run -p rustycore-db -- bootstrap --verify-cache --cache-dir "$CACHE_DIR" --json
```

Verification fails closed (exit code `3`) on missing files, byte-size mismatches, or
SHA-256 mismatches.

---

## 4. Non-Interactive Offline Bootstrap (Fresh Install or Safe Re-Run)

Once the offline cache passes `--verify-cache`, run the explicit offline bootstrap:

```bash
cargo run -p rustycore-db -- bootstrap --apply --offline \
  --cache-dir "$CACHE_DIR" \
  --config /path/to/worldserver.conf \
  --json
```

Safety guarantees:

- **Fresh install:** creates the target databases (`utf8mb4_unicode_ci`), imports the
  verified baseline SQL (extracting `.7z` archives with `7z`/`7zz` when applicable), and
  runs `wow_database::migration::migrate_database` (the single migration authority).
- **Safe re-run on a compatible installation:** detects all four databases are already
  compatible and reuses them without mutating (`mutated: false`, exit code `0`).
- **Refuses silent overwrite:** if any existing database is incompatible or has an
  incomplete migration, `bootstrap --apply` aborts without mutation (exit code `3`).
  Destructive replacement is an explicit separate operator action requiring
  `--replace-existing` after taking a backup.
- **No runtime/routine network fetches:** normal `world-server`/`bnet-server` startup and
  routine `rustycore-db status|validate|migrate` **never** contact HTTP/GitHub and never
  download the baseline.

---

## 5. Environment Diagnostics (`rustycore-db doctor`)

Diagnose connectivity, logical database existence, baseline version, pending or
incomplete migrations, optional offline cache verification, and `auth.realmlist`
endpoints in one read-only, secret-free command:

```bash
cargo run -p rustycore-db -- doctor \
  --config /path/to/worldserver.conf \
  --cache-dir "$CACHE_DIR" \
  --json
```

`doctor` classifies each database as:

| State | Meaning |
|---|---|
| `compatible` | Schema exists, baseline matches, and all manifest migrations are applied. |
| `missing_database` | Logical schema does not exist yet (run `bootstrap --apply --offline`). |
| `wrong_baseline` | Schema exists but baseline sentinel/tables do not match `TDB343.24081`. |
| `incomplete_migration` | Baseline matches, but core/module migrations are pending, drifted, or incomplete. |
| `connectivity_error` | Could not reach MariaDB/MySQL or authenticate (no password is ever echoed). |

If any configured `*DatabaseInfo` targets a non-loopback host, `doctor` emits an explicit
`remote_import_notice` explaining the ~85 MB compressed (~500+ MB SQL) baseline transfer
cost without exposing credentials.

### Stable Exit Codes

| Code | Meaning |
|---:|---|
| `0` | Compatible / success |
| `2` | Invalid command line |
| `3` | Schema incompatible, cache verification failed, or migrations pending |
| `4` | Operational / connectivity / lock / migration failure |

---

## 6. Routine Migrations & Validation (Existing Realms)

Normal server startup has no schema-write authority. For routine schema upgrades on an
already-bootstrapped realm, back up first and use the single migration authority directly:

```bash
cargo run -p rustycore-db -- status --config /path/to/worldserver.conf
cargo run -p rustycore-db -- migrate --dry-run --config /path/to/worldserver.conf
cargo run -p rustycore-db -- migrate --config /path/to/worldserver.conf
cargo run -p rustycore-db -- validate --config /path/to/worldserver.conf
```

`status`, `validate`, and `migrate --dry-run` are read-only; only explicit `migrate`
writes schema changes. `migrate` uses only local checked-in SQL under `database/migrations/`
and never downloads external baseline archives.

Expected `world.version` sentinel for the current 3.4.3 branch:

```sql
SELECT db_version, cache_id FROM world.version LIMIT 1;
-- Expected: TDB 343.24081 | 24081
```

---

## 7. Verify Realm Endpoints & Start RustyCore

Before booting `bnet-server` and `world-server`, validate realm endpoints without exposing
credentials (see [realm-endpoints.md](realm-endpoints.md)):

```bash
cargo run -p rustycore-db -- endpoints --config /path/to/worldserver.conf --json
```

Then build and start the daemons with your untracked local configs (stop any competing C++
`bnetserver`/`worldserver` using ports `1119`/`8081`/`8085`/`8086` first):

```bash
CARGO_BUILD_JOBS=2 PROTOC=/path/to/protoc \
  cargo build --locked -p bnet-server -p world-server --release
# Terminal A:
./target/release/bnet-server --config /absolute/path/to/bnetserver.conf
# Terminal B:
./target/release/world-server --config /absolute/path/to/worldserver.conf
```

Minimum smoke gate (with valid credentials and disposable test identities):

```bash
WOW_BOT_GENERATE_LOCAL_PASSWORD=0 WOW_BOT_ENSURE_TEST_ACCOUNTS=0 \
  tools/wow-test-bot/run_rustycore_login_smoke.sh
```

---

## 8. Failure Checks

| Symptom | Check |
|---|---|
| `doctor` reports `missing_database` | Verify offline cache (`bootstrap --verify-cache`) and run `bootstrap --apply --offline`. |
| `doctor` reports `wrong_baseline` | Check `SELECT db_version, cache_id FROM world.version LIMIT 1`; verify against `database/baseline-manifest.toml`. |
| `doctor` reports `incomplete_migration` | Run `rustycore-db status --json`, inspect pending/checksum/incomplete rows, back up, then run `migrate` (or repair deliberately if a DDL row is `incomplete` — automatic rollback/retry is forbidden). |
| `bootstrap --verify-cache` fails | Re-download the exact pinned artifact URL in `database/baseline-manifest.toml`; check byte size and SHA-256. |
| `bootstrap --apply` refuses overwrite | Existing incompatible DB detected; inspect via `doctor`, back up, and only pass `--replace-existing` if destructive reset is explicitly intended. |
| Realm appears disconnected | Run `rustycore-db endpoints --config ... --json` and check `auth.realmlist` and listener ports. |

---

## 9. Baseline Releases and Squashes (Maintainers)

A baseline release is a maintainer operation, not an in-place upgrade:

1. Start from the pinned published TDB/content baseline and apply every active core
   migration with `rustycore-db migrate`.
2. Produce deterministic fresh-install dumps, update `database/baseline-manifest.toml`
   with the exact immutable URL, byte size, and SHA-256, and update baseline metadata in
   `database/migrations/manifest.toml`.
3. Mark migrations represented by that new dump `archived` in
   `database/migrations/manifest.toml`; keep their files and checksums immutable so
   existing installations still validate their applied history.
4. Add a new active migration for every later change. Never edit an already published
   migration and never require an existing realm to reimport a squash.

---

## 10. Docker & Docker Compose Deployment

Following the same source-first convention as TrinityCore and AzerothCore, RustyCore does
**not** publish precompiled server binaries or repacks in GitHub Releases. Operators who
prefer containerized builds can use the multi-stage [`Dockerfile`](../../Dockerfile) and
[`docker-compose.yml`](../../docker-compose.yml) at the repository root.

1. Create an untracked `.env` file at the repository root (gitignored) with your MariaDB
   root password (`RUSTYCORE_DB_ROOT_PASSWORD=...`).
2. Copy [`configs/bnetserver.conf.example`](../../configs/bnetserver.conf.example) and
   [`configs/worldserver.conf.example`](../../configs/worldserver.conf.example) into the
   gitignored `./docker/etc/` directory, point `*DatabaseInfo` hosts to `mariadb`, set
   `DataDir = "/data"`, and place your local TLS cert/key alongside them.
3. Place your own extracted 3.4.3 client assets (`maps`, `vmaps`, `mmaps`, `dbc`/`db2`) in
   `./docker/data/` and the verified pinned TDB archive in `./docker/tdb-cache/`.
4. Start MariaDB and explicitly run offline bootstrap (or routine migrations) through the
   `rustycore-db` service — normal container startup runs read-only `validate` only:

```bash
docker compose up -d mariadb
docker compose run --rm rustycore-db bootstrap --apply --offline \
  --cache-dir /cache --config /etc/rustycore/worldserver.conf --json
docker compose up -d
```

For Wasm / Dynamic Native module support (`world-modules --features wasm-modules`), opt in
with `--profile modules` (`docker compose --profile modules up -d world-modules`).

---

## 11. Local QA Sandbox (`qa_*`)

For development and automated QA, **never** mutate the live `auth`, `characters`, `world`,
or `hotfixes` schemas. Use the persistent loopback QA sandbox (`qa_auth`, `qa_characters`,
`qa_world`, `qa_hotfixes`) configured in
`/home/server/trinity-legacy-install/etc/qa-{bnetserver,worldserver}.conf` (ports
`16819`/`16881`/`16885`/`16886`) and managed via `tools/qa/sandbox.py` and
`tools/qa/reset_qa_sandbox.sh`. See
[development-and-validation.md](development-and-validation.md#persistent-local-qa-sandbox-qa_).
