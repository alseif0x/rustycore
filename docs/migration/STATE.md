# RustyCore — Honest Current State (single source of truth)

## Integration status on 2026-11-22

At `dd0844474` on `3.4.3`, the death lifecycle (#43) and logout admission/countdown (#54)
are integrated through [#1484](https://github.com/alseif0x/rustycore/pull/1484) and
[#1485](https://github.com/alseif0x/rustycore/pull/1485).
Instance enter/leave and reconnect/logout integrity [#45](https://github.com/alseif0x/rustycore/issues/45)
closed after [#1512](https://github.com/alseif0x/rustycore/pull/1512) merged at
`ad58236ad` and the [branch audit](https://github.com/alseif0x/rustycore/actions/runs/45020876206) passed.
The two-client instance and four-client movement workloads below record the completed
stability runs under [#46](https://github.com/alseif0x/rustycore/issues/46) (closed after
[#1528](https://github.com/alseif0x/rustycore/pull/1528) and
[#1529](https://github.com/alseif0x/rustycore/pull/1529) merged at `326eb8377` and
[Rust CI #46521033794](https://github.com/alseif0x/rustycore/actions/runs/46521033794) passed;
related risk issues #1339, #1341, #1342 and #1354 are closed). Save and recovery under load
remain with [#47](https://github.com/alseif0x/rustycore/issues/47).
Use the [master index](https://github.com/alseif0x/rustycore/issues/49) for the remaining dependencies.

Subsequent merges cover character enumeration customizations and initial equipment (#1488, #1489),
quest-giver replies and the accept dialogue (#1491, #1493), inspect serialization (#1496) and
auction packet layouts and house selection (#1494). The [inspect](../audits/inspect-result-54261.md)
and [auction](../audits/auction-packets-54261.md) audits record the client build and limits of
those results. Auction transactions, the full quest lifecycle and real-client creature acceptance
have separate open issues (#39, #41, #1342).

## `CMSG_QUERY_PLAYER_NAMES` parity and paired 54261 capture (#486), 2026-12-01 / 2026-12-06

On branch `486-query-player-names-parity` (based on `3.4.3` at `bf026d625`), commit
`1842c0f9c` completed C++ `QueryHandler.cpp:36-55` / `QueryPackets.cpp:167-271` /
`CharacterCache.cpp:74-88` parity for `CMSG_QUERY_PLAYER_NAMES` (`0x3772`) and
`SMSG_QUERY_PLAYER_NAMES_RESPONSE` (`0x301B`):

- Login loads `CHAR_SEL_CHARACTER_DECLINEDNAMES` gated on `CONFIG_DECLINED_NAMES_USED`
  (`CharacterHandler.cpp:188-193`, `Player::_LoadDeclinedNames`), stores declined names on
  the canonical `Player`, and projects both `declined_names` and `Player::GetNativeGender`
  (`native_sex`, `QueryPackets.cpp:181`) into `PlayerRegistry`.
- `handle_query_player_names` overlays connected targets from `PlayerRegistry` while taking
  `IsDeleted` unconditionally from `CharacterCache` (`QueryPackets.cpp:202`), decodes
  nullable signed `BIGINT` `characters.deleteDate` in `MariaDbPlayerNameQueryPersistenceAdapterLikeCpp`,
  enforces C++ `Array<ObjectGuid, 50>` capacity (`QueryPackets.h:116`), and flushes the
  declined-name length bit block explicitly before declined strings.
- Commit `4e86d8c61` added the live-capture plan builder, Realm byte verifier, and offline
  unit tests in `tools/qa/verify_query_player_names.py` and
  `tools/qa/test_query_player_names.py` (6/6 passed in 0.004s).

On Linux aarch64, clean candidate `4e86d8c61` passed:

- `./tools/validation-v2 final --base origin/3.4.3 --architecture --timings --logs`
  (verified green manifest `20261205T225353.392362Z-3746151-final.json`, `dirty=false`):
  **6,873** library tests passed, 0 failed and 10 ignored across 8 library suites, plus
  `wow-test-bot` check/fmt, `check_architecture.py check --self-test`,
  `session-ownership-check --syntax-only`, `session_method_index`,
  `wow_world_test_census`, `net_move` (`NOT-APPLICABLE`, 0 duplicate bodies), and
  `cargo fmt --all --check`. Elapsed wall time was **1,339.76s / 22m20s**
  (`22:53:53Z` to `23:16:13Z` with `VALIDATION_V2_CARGO_JOBS=1`), exceeding the 600s
  ordinary warm target because foundational changes in `wow-entities`/`wow-packet`/
  `wow-persistence` triggered downstream checks across 20+ crates and standalone
  `wow-test-bot`.
- `cargo test --locked -p wow-world --test production_login_player_owner`: **49/49**
  production-linked tests passed in 0.48s, including cross-account connected target
  identity (`account=1, bnet=902` queried by `account=100, bnet=100`), `native_sex` vs
  display gender, `CONFIG_DECLINED_NAMES_USED` gating, and unconditional `IsDeleted`.

### Isolated paired Rust vs C++ 3.4.3 two-account live capture (#486), 2026-12-06

Two authenticated build-54261 clients (`TESTBOT1` `guid=14`, `account=8 != bnet=7`,
online target with 5 seeded `character_declinedname` rows; `TESTBOT2` `guid=15`,
`account=9, bnet=9`, querier) ran against isolated loopback ports (`16819`/`16881`/`16885`/`16886`
for Rust debug `world-server` `52fbbc129a3c38ad1a6101327ba572d716435394089db25c9eff134ead8bf452`
and `bnet-server` `e1857de5d940056dd007be0aa193e5f8fc7321544e8b25c70e675c33e3f392b6`,
then `17819`/`17881`/`17885`/`17886` for C++ `a5f8da2eb` `worldserver`
`80f143841b5a7b443022480500760ce336dc83052f05ddd7e3b7be6a6605b02a` and `bnetserver`
`c5e1d819ecc66448ef696a0c1eb990b4f543f61971a464a4ba2fd9f26114eefb`, `wow-test-bot`
`a51d4cf3843b8baf178ee771b012bcc50fa7672a009249ba16e5ddfb28f2da0b`) on four temporary
cloned schemas (`DeclinedNames = 1`; live services and schemas untouched, all temporary
processes, schemas and SQL user removed and verified absent on completion).

`TESTBOT2` queried `[14 (connected, acc=8 != bnet=7, declined), 17 (offline with DB
declined rows), 18 (deleted with recent BIGINT deleteDate), 99999 (missing)]` on the
Realm connection (`connection_id = 0`). Both servers returned all four entries in exact
request order on Realm (`VRA = 0x01010001`), with both bots completing confirmed Realm
logout (`SMSG_LOGOUT_COMPLETE`):

- Request (`0x3772`, Realm): **26/26 bytes identical** between Rust and C++.
- Response (`0x301B`, Realm): entries 0 (`Lfgtank` connected with `account=8`, `bnet=7`,
  and 5 declined names), 1 (`Lfglock` offline with empty declined names), and 2 (`Lfghunt`
  deleted with `IsDeleted=true`) matched **100% byte-for-byte** between Rust and C++.
- Entry 3 (`99999`, missing): both returned `Result = 1` for the same packed GUID. C++
  `QueryHandler.cpp:41-45` leaves `lookupData.Data.emplace()` un-reset (`HasData = 1` +
  29 zeroed bytes with `Sex = 2`, 233 bytes total), whereas Rust intentionally follows
  `QueryPackets.h:148` (`!= 0 - only guid`, `HasData = 0`, 204 bytes total).
- Paired payload record:
  [486-paired-query-player-names-54261.tsv](../architecture/captures/486-paired-query-player-names-54261.tsv);
  private report SHA-256 `d3740394e8cbb2eccdc06f40dcc47099afe1d25dafeb7e731e9f18d28d7eb258`.
- Retained scope boundary: cache invalidation for unrepresented admin paths (character
  undelete and barber customization) remains tied to those future implementations rather
  than blocking `#486` query parity.

## Periodic-save parity, concurrency and warning audit (#47), 2026-11-30 / 2026-12-01

On branch `47-periodic-save-under-load` (based on `3.4.3` at `326eb8377`), commit
`461e166b5` restored C++ `Player::LoadFromDB` first-save timer randomization
(`Player.cpp:17628-17630`, `m_nextSave = urand(m_nextSave / 2, m_nextSave * 3 / 2)`).
`SessionLifecycleState::randomize_first_player_save_timer_like_cpp` staggers initial
periodic saves across `[interval / 2, interval * 3 / 2]`, clears any stale
`pending_periodic_player_save_like_cpp` flag across character switches on the same
session, keeps `interval == 0` disabled, clamps `interval == 1` to `(1, 1)` so autosave
is not disabled, and avoids `u32` overflow on `interval * 3 / 2`. Subsequent saves
continue to reset to exact `CONFIG_INTERVAL_SAVE` (`Player.cpp:19326`).

Subsequent commits on the same branch expanded the disposable-MariaDB cross-process
load harness to 15 InnoDB tables (`b6f7f280b`), added a four-session staggered
periodic-save production regression sharing one `MapManager` and `PlayerRegistry`
(`8e5f4b9f2`), added the live periodic-save QA plan builder, log/DB/relogin verifier
and offline unit tests in `tools/qa/verify_periodic_save_under_load.py` and
`tools/qa/test_periodic_save_under_load.py` (`9ac287363`), cleaned safe compiler
warnings across foundational and `wow-world-*` crates (`7f49a2b13`, `48111ce07`,
`68a10572c`, `0b9845d63`, `f09fb1244`), and kept hotspot line counts below baseline
while retiring the two obsolete dead-import rows (`PlayerRegistry`, `GroupRegistry` in
`handlers/group.rs`) from `tools/architecture/session-ownership-policy.json`
(`21c705079`).

On Linux aarch64, clean code candidate `f09fb1244` passed:

- `./tools/validation-v2 final --base origin/3.4.3 --architecture --timings`
  (verified green manifest `20261201T010341.255774Z-3412562-final.json`): **9,126**
  library tests passed, 0 failed and 16 ignored across 25 executed library suites, plus
  `git diff --check`, `net_move.py check` (net growth `-162 <= 1040.8`, 0 duplicate
  bodies), `session_method_index.py check`, `ignored_sources.py check`,
  `wow_world_test_census.py check`, `cargo fmt --all --check`, `check_architecture.py
  check` + `self-test` (`session/mod.rs` shrank 181,765 → 181,730 lines;
  `handlers/character/mod.rs` shrank 21,205 → 21,201 lines), and
  `session-ownership-check check --syntax-only` (790 exact direct-registry rows).
  Elapsed wall time was **780.89s / 13m01s** (`01:03:41Z` to `01:16:42Z` with
  `VALIDATION_V2_CARGO_JOBS=1` and per-worktree LLD), exceeding the 600s ordinary warm
  budget because the workspace warning cleanup touched ten foundational crates
  (`wow-ai`, `wow-crypto`, `wow-data`, `wow-entities`, `wow-instances`, `wow-map`,
  `wow-movement`, `wow-packet`, `wow-recastdetour`, `wow-world-core`), expanding `final`
  to rebuild and run 25 library test suites sequentially. (The narrower `21c705079`
  candidate earlier completed `final --architecture --timings` in 357.861s / 5m58s.)
- `cargo test --locked -p wow-world --test production_login_player_owner`: all **47**
  production-linked tests passed in 0.43s (`wow-world` without `cfg(test)`), including
  all three `save::periodic` regressions exercising `MapManager::begin_tick_like_cpp`
  and `SessionPhaseRequestLikeCpp::PlayerRecovery`, first-save window bounds and exact
  post-save interval reset, four-session staggering with independent concurrent
  progression on one `MapManager`, in-flight canonical Player mutations with lock-free
  `MapManager::try_lock`, rollback retention and recovery commit.
- `RUSTYCORE_PERIODIC_SAVE_TEST_SOCKET=<disposable> cargo test --locked -p wow-database --test periodic_save_under_load -- --ignored --exact concurrent_periodic_saves_survive_process_restart --nocapture`:
  passed in 0.36s across two child OS processes against an isolated disposable MariaDB
  10.11.14 InnoDB socket (`save_waves` 0.26s, `restart_verify` 0.02s; shared QA MariaDB
  untouched) covering 15 InnoDB tables (`characters`, `character_inventory`,
  `item_instance`, `item_instance_gems`, `item_instance_transmog`,
  `character_queststatus`, `character_queststatus_objectives`,
  `character_equipmentsets`, `character_cuf_profiles`, `character_spell`,
  `character_spell_favorite`, `character_skills`, `character_reputation`,
  `character_currency`, `account_tutorial`). Eight parallel sessions ran three
  concurrent waves of `save_character_like_cpp`; a trigger rolled back character 8
  during wave 2 without leaking partial rows or affecting the other seven sessions;
  and the fresh restart process verified all eight characters' committed wave-3 state
  persisted with `online = 1` and no logout save.
- `python3 -m unittest discover -s tools/qa -p 'test_periodic_save_under_load.py' -v`:
  all 7 unit tests passed in 0.001s for the live QA plan builder and verifier.

### Isolated four-client live periodic-save and abrupt-restart QA (#47), 2026-12-01

Four authenticated build-54261 clients (`TESTBOT2..TESTBOT5`, GUIDs 15, 16, 17, 18) ran
in parallel against an isolated debug `world-server` built from `be4d6eeae` (code SHA
`f09fb1244`, executable SHA-256
`a077892cdbd104b46c8e472cc09b88c658f9391abdec8de3c8267d0d60a64155`), `bnet-server`
(`8930b2bcf985af69b6018455f6f7cf8ef49b24b0cd9a33531e12da72aff28079`) and `wow-test-bot`
(`b6fff265a8ae2ceedad3a407f9147182f12ea1f8f45711e30b92cf6591cdca2a`) on isolated ports
(`15880`/`15881`/`15885`/`15886`) against four temporary cloned and migrated schemas
(`rc47_{auth,characters,world,hotfixes}`, dropped on completion; live services and
schemas untouched), with `PlayerSaveInterval = 20000` ms (`[10s, 30s]` C++
`Player::LoadFromDB` first-save randomization window).

All four characters started at Northshire `(-8949.95, -132.493, 83.5312)` on map 0,
logged in (`08:53:17.935553Z`), moved to four distinct target coordinates
(`x = -8945.95`, `y = -132.493 / -129.993 / -127.493 / -124.993`, `z = 83.5312`), and
stayed online without logging out:

- Each character fired two online `Player::SaveToDB` periodic commits before restart
  (`{15: 2, 16: 2, 17: 2, 18: 2}`), with staggered first-save offsets inside
  `[10s, 30s]`: GUID 16 at `+19.179s`, GUID 15 at `+22.145s`, GUID 18 at `+26.011s`,
  and GUID 17 at `+27.468s` (8.289s spread, zero synchronized save storm).
- Pre-restart DB snapshot (`rc47_characters`, while all four bots remained connected):
  `online = 1` for all four characters, `totaltime` advanced for every character
  (`14412 → 14455`, `11584 → 11625`, `10369 → 10419`, `7696 → 7743`), and every row
  persisted its moved target coordinates.
- At `08:54:06.805829Z`, `world-server` #1 (PID 3470276, RSS `873,164 → 912,720 KiB`)
  was terminated abruptly with `SIGKILL` (zero graceful shutdown / zero logout save).
  After restarting `world-server` #2 (PID 3470490) against the same `rc47_characters`
  schema, all four clients logged back in and received `SMSG_LOGIN_VERIFY_WORLD` at
  their exact periodically-saved target coordinates (`0.0000` error across all 4 GUIDs),
  followed by confirmed realm logout.
- Both 30-second command-queue samples reported zero rejections (`command_full=0`,
  `command_disconnected=0`, `command_stale=0`, `retry_full=0`) and zero abandoned
  canonical map ticks (`abandoned_ticks = 0`). Verified by
  `tools/qa/verify_periodic_save_under_load.py` (`passed = true`); private report
  SHA-256 `f0cbde021c7fbd01cb7886301d5584c159d6f143d7168a74c8f4952eeb9529dc`.

A full workspace `--lib --bins` warning audit using
`tools/architecture/warning_units.py` measured **362** compiler warnings at `461e166b5`
(0 errors, 0 unattributed) and **155** compiler warnings at `f09fb1244` (net **−207**
warnings, −57.2%): `unused_imports` 178 → 76 (74 in `wow_world`, 2 in `world_server`),
`dead_code` 74 → 42 (31 in `world_server`, 7 in `bnet-server`, 2 in `wow_database`, 1
in `wow_world`, 1 in `wow_world_application`), `unused_variables` 48 → 0, `unused_mut`
16 → 1 (generated `world-modules/src/main.rs`), `unused_assignments` 4 → 0,
`unexpected_cfgs` 3 → 0, `unused_macros` 2 → 0, `unused_attributes` 1 → 0, and
`unsafe_code` 36 → 36 (35 in `wow_recastdetour` FFI, 1 in `wow_core`). Zero compiler
warnings remain in `wow-ai`, `wow-crypto`, `wow-data`, `wow-entities`, `wow-instances`,
`wow-map`, `wow-movement`, `wow-packet`, `wow-world-character`, `wow-world-core`,
`wow-world-creature`, `wow-world-entities`, `wow-world-instances`,
`wow-world-inventory`, `wow-world-lifecycle`, `wow-world-loot-ops`, `wow-world-quest`,
`wow-world-social`, and `wow-world-spell`, and the two `wow-database` warnings sit on
`persistence-boundary-policy.json`-indexed items and were kept untouched.
`warning_units.py compare` reported `base 362 head 155`, 215 warnings eliminated from
base and 8 head-only exposed pre-existing test-only import rows in
`wow-world/src/session/mod.rs` (left un-gated to preserve `session/mod.rs`'s
`test_lines` hotspot budget).

Remaining boundary for #47: remaining hotspot-gated / `world-server` / `bnet-server` /
`unsafe_code` warnings outside this slice, and the Part-1 end-to-end playable exit once
open Part-1 functional milestones and the #584 → #583 → #153 architecture chain
complete.

## Four-client movement and relogin stability (#46), 2026-11-27

Four authenticated build-54261 protocol clients ran on a single aarch64 debug
world process for 7,307.491 seconds. Each of 22 Northshire cycles logged in four
distinct characters, moved each between two positions, queried instance saves
and logged out. Native frames showed 704 movement heartbeats and 2,112 ordered
deliveries across all 12 actor/observer pairs. All 88 raid queries received
replies and all 88 logouts were confirmed. Each of the 84 subsequent logins
restored the position from that character’s previous logout. The 3.4.3
reference is `WorldSession::HandleMovementOpcodes` at `a5f8da2eb`, which
updates the mover and publishes `MoveUpdate` to the other observers.

The isolated realm used server commit `2ac2db608`, executable SHA-256
`4b278c6d3eb305d9ddc4a1c6f9a18aeada1a857dfa67dc349c1730d01ec840ce`, and
PID 2930069 throughout. The bot came from `f877725b1`, executable SHA-256
`96e1f8d41376ced25681df714c8d125c6e3884e3da3762221b7b002e4d4ba2bf`.
The [reproduction command](../../tools/wow-test-bot/RUSTYCORE_SMOKE.md#four-client-northshire-movement-and-relog-stability)
used `--northshire-origin -8949.95 -132.493 83.5312`. An earlier, separate
transfer on this server took character 18 from map 530 to map 0. The client
acknowledged `NewWorld` with `WorldPortResponse` and saved its destination.
The four-client cycles then exercised movement on map 0.

The original runner could read buffered queue counters at a wave boundary.
The retained server log contains 243 timestamped counter lines between the
baseline and campaign end. All four counters on the two instrumented command
paths were zero through 02:17:44.478 UTC. The last wave ended nine seconds
later, and the server stopped before emitting another sample. The queue
counters for those final nine seconds are unverified.

Across 489 process samples, RSS rose from 935,064 to 943,828 KiB, including
812 KiB in the last 30 minutes. Of 731 database
samples, 670 showed all four characters online. Each character’s stored
position changed 44 times between consecutive samples that showed it online.
Criterion 4093 remained 1,000,005 for the paid character and 9 for its control.
A final database read verified one chest source head, one binding and one
receipt. The isolated services stopped and the four cloned schemas were removed.
The private scenario report SHA-256 is
`7cdd85d69fd1a6d998bb2e6a689183d5e461a7f0c27e08469bba997fe43fe4b8`.

The first run stopped after 3,637.413 seconds in cycle 11. An ordinary bot
wait expired during an encrypted instance frame. A controlled split frame
reproduced the same failure on `d37dca1b1` and passed on the corrected
reader. The reader now finishes an admitted frame within the plan and transport
deadlines. Explicit packet waits still enforce their own deadline. The
successful workload started again from zero on the same server process.

Final acceptance at clean commit `e4d1bb46a` passed all 281 bot tests and
16 Python driver and verifier tests. Including the `validation-v2 final`
profile (17.606 seconds), these local checks took 55 seconds on aarch64.

### Repeat with fresh end-of-run queue counters

The [second four-client run](https://github.com/alseif0x/rustycore/issues/46#issuecomment-7224946192)
used the same server and bot executables, with the sampler from `e3638c3fa`.
All 20 rounds completed on one isolated world process in 7,261.503 seconds.
The 640 heartbeats reached all three peers in order (1,920 deliveries).
For each heartbeat, its three peer frames were byte-identical. The
movement payload matched the sender's bytes apart from the four-byte
movement time that `WorldSession::AdjustClientMovementTime` adjusts.
All 80 logouts completed and the next logins restored all 76 positions
available for comparison. MariaDB showed 40 position changes per character
between consecutive samples taken while that character was online.

All four registry counters were zero in every one of the 243 server emissions
from launch through the independent closing observation. The campaign's last
emission came 29.019 seconds after the final round summary. A separate reader
matched a new emission from the same process at 17:55:20.653888 UTC, 28.917
seconds after the runner exited. These counters measure failed command sends
and retries on the instrumented paths. Across 486 samples, server RSS peaked at
928,044 KiB and increased by 316 KiB in the final 30 minutes.

The server also logged 183,846 creature movement commands that passed the
recipient's visibility checks and reached packet dispatch. All four accounts
received such commands in every round. The visibility gate filtered another
564 commands because the creature was absent from that recipient's visible
set. The trace records the server's dispatch decision. The full server log
contained zero disconnect warnings for overflow of the separate durable
creature-command backlog. Peer movement delivery above was verified
separately from the captured packets. The repeat's
scenario report SHA-256 is
`e799628a29a9de8a7e8361931602d2f1b9b45ed5927e982aac6a215ffb9ab647`.

### Paired C++ movement capture, 2026-11-28

Two build-54261 protocol clients repeated the first two Northshire movements
of characters 15 and 16 from the first Rust round. The C++ world on aarch64
reported `a5f8da2ebf54+` (Release, executable SHA-256
`80f143841b5a7b443022480500760ce336dc83052f05ddd7e3b7be6a6605b02a`).
The reference checkout had local changes in DB2 loading, LFG and spells.
The movement handler, packet writer, session clock and packet logger matched
the pinned revision. The Rust server and client hashes appear above.

The [paired frames](../architecture/captures/46-paired-movement-54261.tsv)
record all four requests and their four peer updates from each backend.
Each client's two heartbeats (`0x3A10`) arrived on its instance connection.
The other client received exactly one update (`0x2DE0`) per heartbeat,
in sender order. The sender received no echo of its heartbeat. All 54 payload
bytes matched across backends for each request. For each update, all 50
bytes outside the movement clock matched. The four-byte little-endian clock
starts at payload offset 17 for these GUIDs. `WorldSession::HandleMovementOpcode`
calls `AdjustClientMovementTime` before broadcasting. The table retains each
observed clock value. The C++ inputs were four seconds apart and the Rust
inputs came from the longer soak. Clock synchronization was outside this comparison.

Frame indices are zero-based PKT records for C++ and native capture sequence
numbers for Rust. The opcode is separate from the hexadecimal payload.
Both C++ clients confirmed logout on the realm connection, and their saved
positions matched the second heartbeat. The two C++ processes exited, all
four loopback ports closed and the four copied schemas and temporary SQL
account were removed. The private C++ capture SHA-256 is
`638a54d415af8a94e687a4ff40e3263c0c20b435a839993967418f1f08f225a4`.

## Two-client instance stability (#46), 2026-11-22

On aarch64 the debug server from clean candidate `a7cf2210b` passed the
[instance workload](../../tools/wow-test-bot/RUSTYCORE_SMOKE.md#two-hour-instance-stability-workload-46).
The solo actor used Hearthstone, disconnected and re-entered the same save.
Qadeathcast and Qadeathfall then completed 31 group cycles in 7,247.159 seconds
on the same server process, with zero restarts. Both clients observed the
occupied reset. The leader reset the empty instance after the member left,
and MariaDB showed the group rows absent after the server processed the leave.
All 32 case reports matched their recorded hashes.

The four registry command counters each had a delta of zero across the
workload: ordinary sends rejected because the queue was full, the receiver
was disconnected or the registration was stale, and reliable sends retained
for retry on a full queue. These are attempt counts on the two instrumented
command paths. Across 498 process-memory samples, RSS rose from 909.2 MiB at
the first group sample to 951.6 MiB at the last. The last 30 minutes spanned
120 samples and a rise of 552 KiB. Longer-term memory growth and other queues
remain outside this measurement.

The run used `RUSTYCORE_DEATH_SCENARIO=instance-stability-soak` with
`tools/qa-death-runtime.sh` and `tools/qa/instance_scenario.py`. The outer
report verified the original binary, configuration and disposable fixture
were restored. The local report is
`/tmp/rustycore46-soak-a7cf2210b/death-runtime-report.json`
(SHA-256 `6b942b05f4baa8a73386422c230ecfe8831acf836d5e29cfc1dc9d83ef18a122`).
The candidate binary SHA-256 is
`4bba8849e993361d835f967244d1c30a99c68af2b6757d2d1de36fbaa86b5af1`.
The two-hour run repeats the #45 contracts against C++ `a5f8da2eb`,
including `WorldSession::HandleMoveWorldportAck`, `Group::ResetInstances`
and `InstanceMap::Reset`. The #45 section records the paired packet comparisons.

The local final at `c3fb81e04` ran 936 Rust tests (one additional test
ignored) and 266 runtime guard checks. It took 8m43s; the campaign including
the first attempt and its 13-line map-loop budget correction took 20m58s.
The first live attempt restored the fixture after journalctl returned an
INFO message as bytes before any bot logged in. The runner correction at
`a7cf2210b` passed 45 Python instance tests, a replay of that actual journal
entry and the final profile against `c3fb81e04`. The instance lane now has
multi-hour evidence. Creature visibility and relocation (#1342/#1354), loot
recovery (#1339/#1341) and the #47 save-under-load campaign retain their
separate acceptance.

### Creature relocation and money recovery on the #46 branch

On 2026-11-22 the local candidate based on `d17febe40` restored the
3.4.3 move-list phase for creature cell changes. Same-cell movement updates
immediately. A blocked relocation tries the spawn grid, clears combat and
motion, and queues removal when that grid is unavailable. Stationary players
at the origin and destination receive visibility updates from the physical
move. The source anchors at `a5f8da2eb` are `Unit::UpdatePosition`,
`Map::CreatureRelocation`, `MoveAllCreaturesInMoveList`,
`CreatureRespawnRelocation` and `ChaseMovementGenerator::Update`.
At `52933ae7d` the stationary-observer, blocked-respawn and player-owned
grid tests passed. A Session aggro fixture still sampled its owner before
the queued move. At `fbe495202` both owner-range cases passed with
`cargo test --locked -p wow-world --lib creature_aggro_creature_owned_creature`.
The resulting test binary passed all 4,206 active cases (one ignored).
The earlier six-library campaign spent 11m16s in its library step and
failed the old aggro fixture. It exceeded the ten-minute warm budget.

The [#1354 relocation capture](../architecture/captures/1354-creature-relocation-54261.md)
identifies a wild wolf leaving and re-entering the stationary graphical client's
view and an independent Den Grunt patrol on the merged branch. It also records
the unloaded-grid regression where a patrol returned home but stopped there.

The Characters adapter at `32ea0410e` passed
`cargo test --locked -p wow-database --test loot_money_restart -- --exact money_claims_survive_process_restart --ignored --nocapture`
using a disposable MariaDB socket. Separate claim and recovery processes
verified stored-Item money, shared payouts with a capped recipient, a
rolled-back transaction and unrelated spending. A fresh process recovered
the spent chest using realm, map, instance, persistent spawn and loot scope.
It refused a stale personal grant and a stale deadline, and credited the
next generation once after the stored deadline elapsed. The expanded case
at `c7c9d94ce` forced the respawn-row write to fail, verified that the
source deadline rolled back too, and recovered both records in a third
process after a successful commit with no map acknowledgement. The parent
test took 3.18s after compilation. The shared QA database was untouched.

On 2026-11-25 the same MariaDB test passed on aarch64 at `c4465d22a`.
Across three child processes it checked that retiring one dungeon leaves a
paid chest on another map with the same instance ID intact. A late claim
was rejected and the replacement generation paid once. The startup case
preserved the exact saved map and a faction-split world chest on map 609,
team 1. The runtime case also checked realm isolation. The parent test took
3.07s after compilation. In the 3.4.3 source at `a5f8da2eb`,
`MapManager::CreateMap` selects the team ID for split world maps and
`MapManager::DestroyMap` releases reusable instance IDs. RustyCore delays
reuse until the Characters transaction retires the destroyed map's receipts.

QA spawn 9106001 uses consumable chest template 2846 (loot 2278, group
loot enabled). The 3.4.3 C++ anchors are `GameObjectData.h:99–112,127`,
`GameObject.cpp:1609–1651,3711–3721` and `LootHandler.cpp:142–213`.
The [2026-11-22 live QA record](../architecture/captures/46-qa-54261-2026-11-22.md)
shows the real chest paying once across a world-server restart. A
[November 26 rerun](../architecture/captures/46-qa-54261-2026-11-22.md#november-26-restart-on-integrated-343)
on integrated `b0b974061` passed both bot plans, including the expected socket
disconnect. A second claim after relog paid zero and preserved the same single
MariaDB receipt. In the earlier run, two official 3.4.3.54261 clients reached
the online realm and disconnected during world
encryption negotiation before character selection. The same disconnect
occurred with both Battle.net and world served by the C++ reference. The
captured client proof and persisted session key matched for a single join.
After the public address and Battle.net certificate were corrected, the
client authenticated on the shared world endpoint and still disconnected
before character enumeration. Rebuilt June 26 Rust services reproduced
reason 24 in the isolated comparison. On November 24 a temporary isolated
backend sent a correctly signed `EnterEncryptedMode(enabled=false)`. The stock
client still answered reason 24; its pinned Ed25519 public key differs from the
TrinityCore identity, and the captured signature verified only under the latter.
The experiment was reverted and its runtime/database fixtures removed. A
backend-only direct launch cannot satisfy the stock client's signature check
without the corresponding private key. A disposable client with the matching
public keys then entered the world. The [November 24 #1342 campaign](../architecture/captures/1342-real-client-2026-11-24.md)
matched creature chase/home return and range-driven visibility. It found observer
spell-publication and near-transfer mismatches, and did not accept the phase
scenario. The common finalization now clears `player_logout` after disconnect,
with a production-linked regression. At `503f27eb1`, loading exploration into
the self CREATE removed the premature VALUES seen on both original connections.
A graphical 54261 mage completed the near-teleport ACK, and a protocol observer
received Fireball Start/Go. The observer damage log was still missing in this
run. Its local correction at `b948a6a36` passed the 24 cast lifecycle tests
and the packet format test. On November 26 two protocol clients on integrated
`b0b974061` received the same Fireball Start, Go and 13-damage log in order,
disconnected, and both re-entered map 0 on fresh sessions.
A graphical 54261 mage then reproduced the same paired Fireball result.
After #1519, the graphical paladin's combat log matched every damaging
melee swing in the confirmation encounter. Both sockets received all 14
rounds, including the zero-damage round. [Graphical melee capture](../architecture/captures/1342-real-client-2026-11-24.md#northshire-melee-seen-by-a-graphical-observer-november-26)

After a cross-map Hearthstone to Durotar, the destination showed an empty
settlement. Relogging at the saved coordinates made Kaltunk visible and
selectable. Local candidate `9cba4f021` prepares the destination spawn grid
on the worldport ACK. On a fresh world with the same 54261 graphical client,
both Kaltunk and Gornek were selectable on first arrival and game object
CREATEs reached the client. [Far-transfer capture](../architecture/captures/1342-real-client-2026-11-24.md#durotar-visibility-after-a-far-transfer-november-26)

At `70d950d3c` the graphical 54261 mage transferred and logged back in on
the same realm connection while Kaltunk's map-owned respawn was pending.
Gornek was selectable on both arrivals. Kaltunk's CREATE and selection
followed the timer on the new instance connection. [Queued respawn capture](../architecture/captures/1342-real-client-2026-11-24.md#far-transfer-and-character-re-entry-with-a-pending-respawn-november-26)

On November 25 the project accepted the identified QA client for gameplay
development and deferred original-client world entry. At Sentinel Hill this
client measured ground above the saved graveyard and two creature spawns.
For Riverpaw Bandit 275256 the server sent Z 40.7784 and the client landed
at 66.9881 at the same XY. Correcting the disposable homebind height gave
the mage a safe Hearthstone arrival and a subsequent jump and landing. The
[paired positions and packet evidence](../architecture/captures/1342-real-client-2026-11-24.md#sentinel-hill-terrain-and-creature-spawns-november-25)
bound the result to these outdoor positions. A separate [54261 phase
capture](../architecture/captures/1342-phase-recalculation-2026-11-25.md)
shows creatures and game objects appearing and disappearing on a same-area
quest change, and an area trigger following an aura change.

The November 25 [spawn placement review](../architecture/captures/1342-real-client-2026-11-24.md#wrath-spawn-placement-review-november-25)
identified shared coordinates with later game versions in TDB 343.24081.
The local world migration restores 18 independently checked Wrath heights
and excludes 22 retail Stormwind event spawns from map 0. The original
Wrath positions of the Stormwind rabbit and Sentinel Hill bandit remain open.

At `d33ce0635`, the final profile passed all 15 steps in 7m07s with 8,216
active tests and 13 ignored. The verified manifest is
`20261124T160457.303898Z-2026186-final.json`. The separate production-linked
logout regression also passed with one test and 42 filtered out. The first
acceptance attempt reached its executor limit; the second failed with `ENOSPC`.
The successful run followed inspection and removal of 380 older incremental
sessions (about 22 GiB), not a reduction of the required checks.

On the native aarch64 host, clean commit `6d2b7dbae` passed
`./tools/validation-v2 final --base origin/3.4.3 --architecture --timings`
against `d17febe40`. The verified final manifest is
`20261122T193904.796478Z-1600866-final.json`. The 11 affected libraries
passed 7,709 active tests (12 ignored), including stationary-observer
visibility, interrupted chest release, replacement of a chest during a
pending save, and the map waiting for durable respawn confirmation.
The architecture checker passed 465 tests and the SQL compositor passed
its 11 fixture tests. The three-process MariaDB test above also passed
on that commit in 3.18s (13.98s including compilation, startup and shutdown).

The final profile took 34m18s. Its main costs were checking 40 packages
(12m57s), compiling and testing the 11 libraries (11m49s), and the SQL
compositor (5m03s). From the start of this green profile through the
database test, wall time was 34m50s. Including the preceding failed
profile at `697edffb0` and its runtime-dependency correction, the interval
was 37m41s (19:36:14–20:13:55 UTC). This exceeded the ten-minute budget.

## Instance enter/leave and reconnect (#45)

[PR #1511](https://github.com/alseif0x/rustycore/pull/1511) integrated manual
reset, group difficulty changes and occupied-instance expiry on `3.4.3`
at `98f1f7ded`. The implementation follows the 3.4.3 C++ reference
`a5f8da2ebf5424bf0450ca4e08843ecbf72577bd`. In `Map.cpp`,
`InstanceMap::Reset` reports the occupied map, retains its players,
and schedules unload only on a successful empty reset. A normal reset
leaves persisted character locks intact. `InstanceMap::Update` processes
the original expiry even on an extended save. The extension prompt arms
the canonical Player's pending bind for a non-warning lock. See the
dated issue-branch record at `7eb4fccca:docs/migration/STATE.md` for the
source paths, positive and negative tests, packet bytes, timings and
limits of each comparison.

The [post-merge review](https://github.com/alseif0x/rustycore/pull/1511#discussion_r4655374017)
found that two groups selecting the same loaded raid could both list it among
their owned instances. In the C++ reference, `InstanceMap::TrySetOwningGroup`
(`Map.cpp:2993`) links only the first owner. That link calls
`GroupInstanceReference::targetObjectBuildLink` (`GroupInstanceReference.cpp:21`).
`Group::ResetInstances` (`Group.cpp:1354`) walks the resulting references.
The follow-up checks the map's owning group and writes the group's reset
reference under the same map-manager guard. A second group can still select
the instance through its leader's lock. Only the owner lists the instance
for reset.

On November 22 the two-session regression reproduced the second group's
unexpected `[(631, 1)]` on the integrated code. At `5d87fc3ee`, both groups
selected the same ID-bound map twice. The owner's reset list contained
exactly `[(631, 1)]` and the second group's list stayed empty.
`./tools/validation-v2 final --base origin/3.4.3 --architecture --timings`
passed all 10 steps on aarch64, including 4,206 library tests with one
ignored. The verified final took 3m09s. Including the earlier run and its
test-line budget correction, acceptance took 10m52s. The local manifest is
`target/qa/issue45-group-owner/final-5d87fc3ee.json`.

The separate live `instance-group-reset` scenario used the debug server from
the same commit. The owner received the occupied reset failure, the member
remained inside, and the empty reset succeeded after the member left. The
guarded run took 8m30s and restored the service, configuration and fixture.
An initial attempt timed out during server startup and the fixture was
restored before retrying. The live report is
`/tmp/rustycore45-group-owner-5d87fc3ee-r2/death-runtime-report.json`
(SHA-256 `fadd3f19c97cafb7ab82a1caf5eee45a83b62190d4fbba349b81f664ad80ee67`).

Solo and group reset had paired action captures on the earlier issue
candidate. On November 21 the production MariaDB adapter at `af6919ee0`
also demonstrated a new member lock surviving a real database restart.
The Rust debug executable from `0362df4e3` (SHA-256
`79887a11fdb0d3ffc2118ddfbcb031fb3037503525ddbd0d74cf73bbf4920a66`)
and the pinned C++ R6 executable each passed three ICC epochs. All 11
selected expiry/decision packets and both post-restart leave packets
matched in order, direction, connection and body. Declining left the
member unbound. Acceptance saved its lock, and the leader renewed after
60 seconds. Both characters reloaded the same save. The occupied reset
and subsequent group removal preserved those locks. Both campaigns
restored the server, configuration and disposable fixture.

The local Rust and C++ reports are in
`/tmp/rustycore45-icc-bind-rust-0362df4e3-r6/` and
`/tmp/rustycore45-icc-bind-cpp-9e2c716fc-r5/`. The paired comparison
is `target/qa/issue45-restart/icc-expiry-leave-r6.txt` (SHA-256
`44d288458c6c149a0fcc5146147ee36486b0213cc0069ecf3c8212ec8947e3fa`).
The local component suites at `cbf831f0f` passed 5,933 tests with three
ignored. The initial compile exceeded the ten-minute local target.
A separate open-world login `WorldServerInfo` difficulty-field difference
is recorded at `7eb4fccca`.

### Difficulty change and party recovery after restart

On November 21 the same Rust and C++ binaries each passed two difficulty
epochs on aarch64. Changing to difficulty 2 kept the occupant inside.
The raw change request and both difficulty replies matched in order,
body and connection. Each server restarted, loaded the group from MariaDB
and admitted both characters to the same instance. Each character's
first realm `PartyUpdate` matched the native 89-byte body, including the
leader, both members, the recipient index, the online and offline slots,
the update sequence and the difficulty settings. The native layout and
roster are defined in `PartyPackets.cpp:446-530` and
`Group.cpp:836-909`. Both servers accepted the subsequent one-byte
leave request, removed the group rows and restored the fixture.

The Rust and native reports are in
`/tmp/rustycore45-difficulty-{rust,cpp}-0362df4e3/` (SHA-256
`0c5a64abe32de80e1def1653d8a7336fcfc792ee9fb7e1714ba77831377b2726`
and `543d4374ebc24e53441e88d907d49c834252e93ced0644418c2fcb1a4b800cfe`
respectively). From fixture preparation to final report, Rust took
12m52s and C++ took 6m58s. The paired result is
`target/qa/issue45-restart/difficulty-comparison.json`. The strict
change and leave windows had zero missing, extra, body or route
differences. The earlier solo and group reset captures remain recorded
at `7eb4fccca`; their raw files were unavailable for replay on November 21.
For empty map 33 the historical capture shows the successful reset response.
The current map-manager test observes destruction on the next update. The
production lifetime test also verifies that a failed destroy keeps an occupied
instance ID allocated. The live ICC comparison covers reset with an attached lock.

### Local acceptance on November 21

The aarch64 host tested clean code revision `411dde392eb1a6dcb2a0862c216a10be3c0fbcd8`
against `3.4.3` at `229d28970e74faf1cd4e54db1e1346d59c3a6f9b`. With two Cargo
jobs and one test thread, `./tools/validation-v2 final --base origin/3.4.3
--architecture --timings --logs --require-changes --keep-going` passed all 23 steps
in 611.8 seconds. The 14 affected library suites passed 8,392 tests with 12
ignored. The handler-contract checker passed all 465 tests. The verified local
manifest is `target/qa/issue45-restart/terminal-final-411dde392.json`, SHA-256
`d9ea1680bcb73964c8bf5f43b0d639fadd1e42760c60fce46e50344ce6891cbe`.

The three production integration targets (`production_handler_registry_contract`,
`production_player_lifetime` and `production_login_player_owner`) passed 56 tests.
The standalone `tools/wow-test-bot` Cargo suite passed 267. The three Python
suites `test_instance_scenario`, `test_death_fixture` and `test_death_scenario`
passed all 87 distinct tests, including a follow-up of the optional DDL check
against the pinned C++ checkout. The ordinary campaign ran from 21:29:43 to
21:44:09 UTC (14m26s), plus 0.004s for that DDL test. It exceeded the ten-minute
budget. The contract suite took 4m30s and compiling the production tests took
3m48s. Two earlier attempts took 17m34s and 20m26s and exposed the missing
map-command classification, registrar export grouping and bot formatting.

The separate `target/arch-tools/release/session-ownership-check check` passed
in 7m22s. It matched 43 session commands, 784 direct registry rows, 8,206
production and 2,681 fixture persistence accesses, and 1,095 semantic groups.
The four added production accesses belong to the read-only instance script
template loader. The local log is `target/qa/issue45-restart/terminal-exhaustive-411dde392.log`.

## Earlier evidence

The [archived checkpoint at this revision](https://github.com/alseif0x/rustycore/blob/d287f333d69d643ccfd7f84426e51a925836bded/docs/migration/STATE.md) contains the dated C++ references, capture and QA records, commands, tested SHAs and limits from earlier deliveries. Use the [port plan](PORT_PLAN.md) and the open owner issue when deciding what to implement next.

## 5. Definition of "done" going forward (replaces `represented-complete`)

A capability is **done** only when: (1) it runs in the **live runtime**, (2) its wire output
is **capture-clean vs a C++ capture** of the same action — byte/opcode exact unless a narrowly
reviewed comparator omits only an intrinsically runtime-allocated identifier or canonicalizes
only proven unordered C++ collection order, while retaining every stable value/count and failing
malformed input — (3) it has been **exercised on a running server/client**, and (4) C++ refs +
the validating capture/test are cited.
`represented-complete` is no longer a closure state — it means "logic drafted, not yet live".

This gameplay-capability definition does not require a fresh capture for every behavior-preserving
structural commit. Refactors follow the proportional gates in AGENTS.md and their explicit issue
acceptance: preserve bytes, metadata, connection and order with focused evidence; obtain the
required action-specific capture/live evidence when the change or acceptance calls for it.
Report a bounded proof as bounded, and distinguish code tests, historical golden regression,
fresh runtime evidence and full functional parity. Architecture completion requires the complete
technical gate: #584 core, the #583 product (including the mandatory Rust/Wasm/C mixed delivery
with optional operator activation), and the independent #153 audit. #133 is already closed
administratively and is not a future gate. Do not substitute a favorable field count or test
total. Neither architecture closure nor playable M6 closes the full Part-2 parity ledgers.
