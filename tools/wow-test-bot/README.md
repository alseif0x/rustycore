# WoW Test Bot (`wow-test-bot`)

Headless Rust 3.4.3 (build `54261`) client harness for RustyCore E2E and
capture-parity QA. Performs full BNet SRP6 REST/RPC login, World AES-GCM
authentication, Realm + Instance split sockets (`SMSG_CONNECT_TO`), and
scripted JSON gameplay plans (`--cast-lifecycle-plan`).

> **Safety rule:** Always target the persistent local `qa_*` sandbox
> (`127.0.0.1`, ports `16819`/`16881`/`16885`/`16886`, schemas
> `qa_auth`/`qa_characters`/`qa_world`/`qa_hotfixes`). Never point the bot at
> live ports (`1119`/`8081`/`8085`/`8086`), live schemas, or `target/deploy/live/*`.

## Build

```bash
CARGO_BUILD_JOBS=2 cargo build --manifest-path tools/wow-test-bot/Cargo.toml
```

Or reuse the shared workspace `CARGO_TARGET_DIR`:

```bash
CARGO_TARGET_DIR="$PWD/target" CARGO_BUILD_JOBS=2 \
  cargo build --manifest-path tools/wow-test-bot/Cargo.toml
```

## Persistent `qa_*` Sandbox Quickstart

Use [`tools/qa/sandbox.py`](../qa/sandbox.py) to manage the local sandbox
(`/home/server/trinity-legacy-install/etc/qa-{bnetserver,worldserver}.conf`,
PID/state dir `/tmp/rustycore-qa-sandbox/`):

```bash
# 1. Reset test-bot character/account state in qa_auth + qa_characters (<0.1s).
#    Refuses to run while a sandbox world-server is listening on 16885/16886.
tools/qa/sandbox.py reset

# 2. Start sandbox bnet-server (16819/16881) + world-server (16885/16886).
#    Optional: --dump-dir <dir> (RUSTYCORE_PACKET_DUMP_DIR), --declined-names.
tools/qa/sandbox.py start \
  --world-exec target/debug/world-server \
  --dump-dir /tmp/qa-capture

# 3. Check whether an existing sandbox server is already ready to reuse:
tools/qa/sandbox.py status

# 4. Run a JSON plan against the sandbox (auto-sets ports 16881/16885/16886
#    and WOW_BOT_DB_CONF=.../qa-worldserver.conf, loads .env.local secrets):
tools/qa/sandbox.py run-bot \
  --account TESTBOT1@bot.local \
  --plan /tmp/my-plan.json \
  --report /tmp/my-report.json

# 5. Stop tracked sandbox daemons when finished:
tools/qa/sandbox.py stop
```

## Credentials & Config

- Account list: `tools/wow-test-bot/config.json` (gitignored; see
  [`config.example.json`](config.example.json) for the 5 disposable accounts
  `TESTBOT1@bot.local`..`TESTBOT5@bot.local`, character GUIDs `14`..`18`).
- Passwords: stored in gitignored `tools/wow-test-bot/.env.local` as
  `WOW_BOT_PASSWORD` or `WOW_BOT_PASSWORD_TESTBOT<N>_BOT_LOCAL`. Never print
  passwords, `.env.local` contents, or database URLs in logs or reports.
- Direct invocation environment variables (set automatically by `sandbox.py run-bot`):
  - `BNET_HOST=127.0.0.1`, `BNET_PORT=16881`
  - `WORLD_HOST=127.0.0.1`, `WORLD_PORT=16885`, `INSTANCE_PORT=16886`, `REALM_ID=1`
  - `WOW_BOT_DB_CONF=/home/server/trinity-legacy-install/etc/qa-worldserver.conf`

## Scripted JSON Plans (`--cast-lifecycle-plan`)

Standardize all new QA scenarios on generic JSON plans rather than adding new
hardcoded CLI smoke flags.

```bash
BNET_PORT=16881 WORLD_PORT=16885 INSTANCE_PORT=16886 \
WOW_BOT_DB_CONF=/home/server/trinity-legacy-install/etc/qa-worldserver.conf \
  target/debug/wow-test-bot \
  --config tools/wow-test-bot/config.json \
  --single TESTBOT1@bot.local \
  --cast-lifecycle \
  --cast-lifecycle-plan /tmp/plan.json \
  --report /tmp/report.json
```

After login and initial stream drain complete, the bot logs
`CAST_LIFECYCLE_READY` immediately before executing `actions` (useful for
synchronizing multi-client scenarios).

### Top-level fields

| Field | Required | Description |
|-------|----------|-------------|
| `character_guid` | optional | Override the selected account's character low GUID (1..40-bit) |
| `actions` | yes | Ordered list of typed client actions |
| `expect` | yes | Ordered/matched expectations verified before exit |
| `finish_policy` | optional | `"logout"` (default, clean `CMSG_LOGOUT_REQUEST`) or `"disconnect"` |
| `timeout_ms` | optional | Global plan deadline in milliseconds |

### Supported `actions`

- **Timing & sync:** `wait` (`milliseconds`), `wait_for_packet` (`connection`, `opcode`, `timeout_ms`), `wait_for_server_disconnect` (`timeout_ms`)
- **Movement:** `movement` (`kind`: `heartbeat` / `start_forward` / `stop` / `fall_land`, `x`, `y`, `z`, `orientation`, optional `time_ms`, `fall`)
- **Spells & combat:** `cast` (`spell_id`, `cast_id`, optional `target`), `cancel` (`phase`: `pending` / `active`, `cast_id`, `spell_id`), `attack_swing` (`target`), `attack_stop`
- **Death & resurrection:** `release_spirit` (`check_instance`), `reclaim_corpse` (`corpse`), `spirit_healer_activate` (`healer`), `resurrect_response` (`offerer`, `response`), `self_res` (`spell_id`)
- **Social, groups & instances:** `query_player_names` (`players`), `party_invite` (`name`, `target`), `party_invite_response` (`accept`), `leave_group`, `request_raid_info`, `reset_instances`, `instance_lock_response` (`accept`), `set_difficulty_id` (`difficulty_id`), `set_dungeon_difficulty` (`difficulty_id`)
- **Logout & loot recovery:** `logout_request` (`idle_logout`), `logout_cancel`, `open_loot_recovery_chest`, `claim_loot_recovery_money` (`expected_coins`), `release_loot_recovery_chest`

### Example plan

See [`cast-lifecycle-plan.example.json`](cast-lifecycle-plan.example.json) or a
minimal Realm query + logout plan:

```json
{
  "character_guid": 15,
  "actions": [
    { "action": "wait", "milliseconds": 1000 },
    { "action": "request_raid_info" },
    { "action": "wait", "milliseconds": 500 }
  ],
  "expect": [
    { "event": "packet", "connection": "realm", "opcode": 9780, "body_hex": "00000000" },
    { "event": "packet", "connection": "realm", "opcode": 9860, "body_hex": "" }
  ],
  "finish_policy": "logout",
  "timeout_ms": 30000
}
```

## Shared QA Verifiers & Libraries

Build scenario verifiers on [`tools/qa/qa_lib/`](../qa/qa_lib/__init__.py):

- `qa_lib.wire`: 3.4.3 packed `ObjectGuid` (`make_player_guid`, `pack_guid`, `unpack_guid`) + MSB-first `BitWriter`/`BitReader`.
- `qa_lib.capture`: Rust `.bin`/`.meta` loader, Realm/Instance routing validator, and TrinityCore `.pkt` 3.1 reader.
- `qa_lib.config`: Redacted `qa-{bnetserver,worldserver}.conf` and `.env.local` parsers with live-port/schema refusal guards.

Reference verifiers:
- [`tools/qa/verify_periodic_save_under_load.py`](../qa/verify_periodic_save_under_load.py)
- [`tools/qa/verify_query_player_names.py`](../qa/verify_query_player_names.py)

Run all QA Python tests:

```bash
python3 -m unittest discover -s tools/qa -p 'test_*.py' -v
```
