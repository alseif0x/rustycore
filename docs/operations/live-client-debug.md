# Live client debug notes

Operational diagnostics for native packet captures and runtime troubleshooting on RustyCore. These notes are diagnostic references, not parity completion claims.

- **Build-`70170` (`forever`) captures & login/world probes:** All WoW Forever `1.60.1.70170` isolated loopback fixture procedures (`target/forever-login`, disposable Docker `auth_forever_70170`, BNet auth, world `AuthSession`, and client probes) live in [forever-login.md](forever-login.md).
- **Current verified branch state:** See [STATE.md](../migration/STATE.md).

## Isolation and native packet captures

Never run development captures, bots, or experimental binaries against live services, live ports (`1119`/`8081`/`8085`/`8086`), or live databases (`auth`, `characters`, `world`, `hotfixes`) without explicit operator authorization.

- **Native Rust packet dumps:** Set `RUSTYCORE_PACKET_DUMP_DIR` on an isolated `world-server` run to record native `.bin`/`.meta` frames in a private temporary directory (`0700`). Never commit secrets, session keys, private configs, or raw client captures.
- **Capture comparison:** Use `crates/capture-diff` to inspect Rust `.bin`/`.meta` frames against versioned `.pkt` captures and verify Realm (`0`) vs Instance (`1`) connection routing.
- **Inherited 3.4.3 C++ reference:** When contrasting inherited gameplay behavior against `/home/server/woltk-trinity-legacy` (`a5f8da2ebf5424bf0450ca4e08843ecbf72577bd`), configure `PacketLogFile` (`PacketLog::Initialize` / `PacketLog::LogPacket` in `src/server/game/Server/Protocol/PacketLog.cpp`) only on isolated schemas/ports, and always record the server binary path/SHA-256, source revision, and build version with any committed capture summary.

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
