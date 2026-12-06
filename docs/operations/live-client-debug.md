# Live client debug notes

Operational notes for testing RustyCore against the WotLK Classic `3.4.3.54261` client and the persistent local `qa_*` sandbox. These notes are diagnostic references, not parity completion claims. For current verified state see [STATE.md](../migration/STATE.md).

## Persistent `qa_*` sandbox and native packet captures

Always run development captures and bot scenarios against the isolated loopback `qa_*` sandbox rather than live services (`1119`/`8081`/`8085`/`8086`, live `auth`/`characters`/`world`/`hotfixes`, or `target/deploy/live/*`).

- Configs: `/home/server/trinity-legacy-install/etc/qa-bnetserver.conf` and `qa-worldserver.conf`
- Sandbox ports: `16819` (BNet RPC), `16881` (BNet REST), `16885` (World), `16886` (Instance)
- Lifecycle helper: `tools/qa/sandbox.py` (`reset`, `start`, `status`, `run-bot`, `stop`) and `tools/qa/reset_qa_sandbox.sh`

### Collecting native Rust captures

Start the sandbox `world-server` with `--dump-dir` (which sets `RUSTYCORE_PACKET_DUMP_DIR`) to capture native `.bin`/`.meta` packet frames:

```bash
./tools/qa/sandbox.py reset
./tools/qa/sandbox.py start \
  --bnet-exec "$PWD/target/debug/bnet-server" \
  --world-exec "$PWD/target/debug/world-server" \
  --dump-dir /tmp/rustycore-capture-<run-id>
```

Keep raw captures in private temporary directories (mode `0700`); never commit secrets, session keys, or raw config text. Use `tools/qa/qa_lib/capture.py` or `crates/capture-diff` to inspect Rust `.bin`/`.meta` files alongside TrinityCore `.pkt` (v3.1) captures and verify Realm (`0`) vs Instance (`1`) connection routing.

### Reference C++ server

For paired C++ captures against the local 3.4.3 reference checkout (`/home/server/woltk-trinity-legacy`, `a5f8da2ebf5424bf0450ca4e08843ecbf72577bd`), configure `PacketLogFile` in a dedicated sandbox copy of `qa-worldserver.conf` (feeding `PacketLog::Initialize` / `PacketLog::LogPacket` in `src/server/game/Server/Protocol/PacketLog.cpp`) and point it exclusively at the `qa_*` schemas and sandbox ports. Always record the server binary path/SHA-256, source revision, and sandbox config digest with any capture summary committed under `docs/architecture/captures/`.

## What to check when position does not persist

1. Confirm the running `world-server` binary was rebuilt from the current commit. A stale binary hides source-level fixes.
2. Watch the world log for:
   - `Saving player on disconnect`
   - `Player::SaveToDB represented save committed in one CharacterDatabase transaction`
   - `Finished disconnect save`
3. `Finished disconnect save` marks routine completion, not a committed transaction. Check for `Failed to commit Player::SaveToDB represented transaction` or `Player::SaveToDB represented transaction COMMIT outcome is unknown` (keyed by character GUID). Preserve the unknown-outcome fence; never retry SQL or reset dirty state blindly.
4. If `Skipping Player::SaveToDB represented save because no coherent player snapshot is available` appears, inspect the movement/login path before adding duplicate save code.

Log anchors live in `crates/wow-world/src/session/lifecycle/{logout,persistence}.rs`. Source inspection and logs alone do not prove durability—verify position persistence through a fresh relogin.

## What to check when mounts cannot be used

1. Confirm the game account is linked to a Battle.net account (`auth.account.battlenet_account`). Rust warns when account mount loading is skipped due to a missing link.
2. Confirm `auth.battlenet_account_mounts` has rows for that Battle.net account.
3. Confirm `Mount.db2` contains the source spell (Rust filters invalid account mount rows via DB2 lookup, matching C++ `CollectionMgr::LoadAccountMounts`).
4. Confirm the character has sufficient Riding skill and a valid `MountCapability` row for the current map/area/water state.
5. Watch the world log for `Rejecting represented mount cast` (logs spell ID, mount type, Riding skill, map/area, water state, and reject reason).

## C++ references

- `CollectionMgr::LoadAccountMounts`: loads mounts by Battle.net account ID and filters through `sDB2Manager.GetMount`.
- `CollectionMgr::AddMount`: learns the mount source spell before evaluating player conditions.
- `Player::SaveToDB`: writes the full character save including position (`Entities/Player/Player.cpp:19312`); `Server/WorldSession.cpp:633,670` saves before removing the `Player` from `Map`. `SavePositionInDB` is a separate helper, not the full logout-save call chain.
