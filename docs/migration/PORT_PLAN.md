# Port scope and delivery plan

Use [#49](https://github.com/alseif0x/rustycore/issues/49) for live milestone dependencies and [STATE.md](STATE.md) for what has landed on `3.4.3`. The [refactor completion plan](../architecture/refactor-completion-plan.md) documents the completed `#584 → #583 → #153` architecture sequence. Historical September 2026 dispositions and original lane prerequisites are preserved in Git at [`d287f333`](https://github.com/alseif0x/rustycore/blob/d287f333d69d643ccfd7f84426e51a925836bded/docs/migration/PORT_PLAN.md).

## Current execution status (`3.4.3` parity complete — `2027-01-02`)

- **Closed Part-1, Architecture, Part-2, and post-Part-2 deliverables on `3.4.3`:**
  - All Part-1 functional milestones (`M0`–`M6`, `#47`) and historical C++ reconciliation (`#65`).
  - Complete architecture programme chain: `#584` (core architecture & C4 physical splits) → `#583` (stateful native + operator-optional Core Wasm ABI v1 modules) → `#153` (independent terminal audit, `0` workspace/external baseline exceptions; see [audit-153-terminal-report.md](../architecture/audit-153-terminal-report.md)).
  - **Part-2 full `3.4.3` parity (`#48`, closed):** completed Waves `P2.1`–`P2.258` across ledgers `L1`–`L28` (see [part2-inventory.md](part2-inventory.md)), all 6 Track A `3.4.3.54261` capture-gated wire holds (`584` registered handlers), and `1,167/1,167` `L20` first-party C++ content scripts (`#1738`–`#2062`).
  - **Post-Part-2 hardening (`#2063`–`#2066`):** 93 `ServerOpcodes` `ConnectionType` fixes + 0-option gossip redirect (`#2063`); `#1340` **closed** with paired live C++/Rust `3.4.3.54261` byte-for-byte combined `SMSG_UPDATE_OBJECT` & `pathProgress = 0xFFFF` parity (`#2064`); extended real-client gameplay QA + cold-restart durability + Stockade instance entry/exit ([extended-gameplay-qa-54261-2026-12-27.md](../architecture/captures/extended-gameplay-qa-54261-2026-12-27.md)); full 58-crate `cargo fmt --all -- --check` & hotspot headroom extractions (`#2065`); and `#99` bounded ecosystem deliverables (`native-v2`/`rust-wasm`/`c-wasm` scaffolding, `build-wasm`, ADR-002 reconciliation, `#2066`).
  - **Release `v3.4.3.1` & wider module ecosystem (`#2074`–`#2076`):** endgame & multiplayer real-client QA fixes (`BroadcastText` `0x021826BB` hotfix DB load, Guild login & `SMSG_GUILD_ROSTER` `0x29BB` wire parity, `.gm on` raid entry, `.server info` uptime, dual-socket `wow-test-bot`, `#2074`; see [endgame-multiplayer-qa-54261-2026-12-27.md](../architecture/captures/endgame-multiplayer-qa-54261-2026-12-27.md)); `#99` **closed** (`#2075`: WIT Component Model `rustycore:module@0.1.0`, C++20 Wasm SDK, Dynamic Native C-ABI v1 `.so`, safe restart-free hot-reload with atomic rollback); official multi-stage `Dockerfile` + `docker-compose.yml` (`#2076`); and source-only Release `v3.4.3.1`.
  - **Release `v3.4.3.2` & deep live QA parity (`#2077`–`#2079`):** CI `wasm32` target & BroadcastText persistence inventory sync (`#2077`), Docker optional `world-modules` stage fix (`#2078`), and 5 real-client `3.4.3.54261` parity fixes (`UnitData`/`ActivePlayerData` block parent bits, same-map teleport grid load, `.cheat taxi on`, creature chat `SenderName`, `ActivePlayerData::PetStable`) + `#99` 3-executor live hot-reload verification (`#2079`, `2e572c3d9`; see [deep-gameplay-and-modules-hot-reload-qa-54261-2026-12-28.md](../architecture/captures/deep-gameplay-and-modules-hot-reload-qa-54261-2026-12-28.md)), deployed to `live`.
  - **Release `v3.4.3.3` — final `3.4.3.54261` wire-hold closure, Flows 4–8 UI parity & Docker smoke verification (`#2080`, `39c6a119a`):** closed all 3 remaining `3.4.3.54261` wire holds (Guild Ranks `0x29C9`/`0x3067`, Battlegrounds `0x2927`/`0x3520`/`0x2923`, Classic Hunter Stable `PetStableFrame`), live-verified all 8 gameplay/UI flows across 4 real-client runs (`50,842` packets, `0` `CMSG_OBJECT_UPDATE_FAILED`; see [final-54261-holds-and-ui-qa-2026-12-28.md](../architecture/captures/final-54261-holds-and-ui-qa-2026-12-28.md)), closed the 2 residual TDB `343.24081` spawn heights via `core:world:2026.12.28.00`, passed real `arm64` Docker/Compose smoke testing (`rustycore-db`/`bnet-server`/`world-server` + `mariadb:10.11`), passed `./tools/validate-full --base 3.4.3` (`11,310` tests, `0` warnings, cohesion reviews `118 -> 117`), deployed to `live`, and published source-only Release `v3.4.3.3`.
  - **Release `v3.4.3.4` — world-wide WotLK 3.3.5a spawn & calendar restoration, `MapDifficulty.db2` WDC4 fix, `_transportMaps` wiring & raid difficulty parity (`#2082`, `7085930c1`):** fixed `MapDifficultyStore::load` WDC4 relationship-block `MapID` offset + deterministic `BTreeMap` defaults, wired C++ `ObjectMgr::_transportMaps` into `wow-world-spawn` (`empty-difficulty=0`), delivered atomic world migration `core:world:2026.12.29.00` restoring pre-Cataclysm WotLK spawns/child metadata on all 10 corrupted maps plus Darkmoon Faire Terokkar (`530`), Dalaran heralds (`571`), kept-raid `spawnDifficulties`, and all 84 WotLK `game_event` rows through `2030-12-31`, and fixed raid difficulty downscaling (`MapManager::create_map_decision_like_cpp`), `WorldServerInfo` (`DifficultyID` + `InstanceGroupSize`), and post-add `RaidDifficultySet`/`DungeonDifficultySet` — live-verified on real `WowClassic.exe 3.4.3.54261` across all 6 capitals, Winter Veil, Deadmines (`36`), Stockade (`34`), Zul'Gurub (`309`), Ulduar (`603`), Karazhan (`532`), and Black Temple (`564`) (`0` `CMSG_OBJECT_UPDATE_FAILED`; see [world-spawns-and-mapdifficulty-54261-2026-12-29.md](../architecture/captures/world-spawns-and-mapdifficulty-54261-2026-12-29.md)).
  - **Release `v3.4.3.5` — extended 35-screenshot real-client validation tour, post-2024 holiday calendar-drift fix & `core:world:2026.12.29.01` (`#2083`, `5f3a3babb`):** verified 24 additional zones, instances, and live Stormwind AH/Flight Master/Innkeeper UI interactions on real `WowClassic.exe 3.4.3.54261` (`0` `CMSG_OBJECT_UPDATE_FAILED`), fixed post-2024 `SetHolidayEventTime` 360-day drift on exhausted `Holidays.db2` variable-date yearly events (`crates/wow-game-events/src/holidays.rs`), and delivered atomic world migration `core:world:2026.12.29.01` backfilling `153` missing `creature_model_info` rows (`547` spawned creatures), pruning `47` pre-existing TDB `343.24081` orphans (`TOTAL_INTEGRITY_ERRORS=0` across 24 SQL checks; `poolmgr 1576/1576`), and re-anchoring yearly non-holiday `game_event` `start_time`s to 2025/2026 — deployed to `live`.
  - **Release `v3.4.3.6` — talent passive aura/stat parity (`#2084`, `02f597905`), LFG random dungeon & Titan Rune reward/hotfix parity (`#2085`, `f3900f3c1`), and async FIFO `WUPDATE_EVENTS` DB writer (`fix/live-telemetry-and-v3436-docs`, pending merge):** applied/removed owned passive auras on talent learn/unlearn and expanded derived stat recalculation (Deflection Rank 5/5 Parry `5.00% -> 10.00%` plus all talent passive auras/stats); restored out-of-level `LFG_TYPE_RANDOM` lock info, `DfJoin` random parent validation, canonical `lfg_dungeon_rewards` (Classic/BC/LK & Titan Rune Alpha `2485`/Beta `2470`/Gamma `2447`) + `180/187/200/210` ilvl gates (`core:world:2026.12.30.01`), and removed stale build-`52237` `LFGDungeons.db2` hotfix overlay rows (`core:hotfixes:2026.12.30.01`); and offloaded `WUPDATE_EVENTS` world-event state & seasonal-quest DB mutations (`crates/world-server/src/runtime/map/update_loop.rs`) onto a dedicated FIFO async writer (`crates/wow-world-core/src/game_event_db_writer.rs`) with bounded shutdown drain, eliminating periodic `sql.performances` sync-in-world-tick warnings.
- **Remaining open trackers:** None — master index `#49` closed upon `v3.4.3.3` completion (`0` open issues on `3.4.3`).

## Part 1 acceptance — verified playable scenario matrix (`#47` closeout)

**Closeout baseline (`aarch64`, 4 vCPU / 23 GiB, `3.4.3` @ `d762d5177`):**
- **Target client:** Windows x64 WotLK Classic `3.4.3.54261` (`WowClassic.exe` SHA-256 `a3fad53638e6bd149d1082295926d83b7764d8078c3a8a799a603a291dccd4b4`, 60 FPS headless `gamescope` inside isolated netns over SSH `-R` tunnel to local `qa_*` sandbox).
- **C++ oracle & data:** `/home/server/woltk-trinity-legacy` (`a5f8da2eb`) and isolated `qa_auth`/`qa_characters`/`qa_world`/`qa_hotfixes` MariaDB schemas validated via `rustycore-db validate: compatible`.

| Milestone | Required integrated outcome | Executed closeout evidence (`3.4.3`) |
| --- | --- | --- |
| M0 foundations | Effective data/stats, terrain/LOS/pathing, respawn, and persistence/integrity prerequisites. | `58` workspace crates, `0` non-FFI Rust warnings (`#1712`–`#1713`), `10,739+` unit + `276` non-DB integration + `161/161` Python tests PASS; `0` workspace/external dependency exceptions (`#1724`); `rustycore-db validate: compatible`. |
| M1 entry | Create/login, bags/UI, and correct identity/initial publication with no client/Lua failures and capture-clean entry flows. | Real `3.4.3.54261` client TLS + SRP + Ed25519ctx + AES-GCM + char select + Northshire Valley entry (60 FPS, `0` `CMSG_OBJECT_UPDATE_FAILED`, `0` CUF/Lua warnings); 21-bit `SaveCufProfiles`/`LoadCufProfiles` (`0x318E`/`0x25BC`) byte-identical relog round-trip (`#1715`); paired `CMSG_QUERY_PLAYER_NAMES` (`#486`). |
| M2 world | Movement, visibility, patrol/path/aggro/evade, abilities, reactions, and respawn; multiple clients agree. | Paired movement capture (`46-paired-movement-54261.tsv`), creature relocation/visibility (`#1354`), real-client observer/phase recalculation (`#1342`), multi-client movement & instance stability soak (`#46`), and real-client Northshire movement/sit-stand/emote. |
| M3 combat/classes | Melee/spell outcomes, resources/cooldowns, periodic effects/CC/procs, talents, and death/recovery consequences. | Real `3.4.3.54261` client Northshire melee combat (`CMSG_ATTACK_SWING` -> `SMSG_ATTACK_START` -> 11 `SMSG_ATTACKER_STATE_UPDATE` swings -> Diseased Young Wolf `entry 299` kill -> `SMSG_ATTACK_STOP` -> `SMSG_LOG_XP_GAIN` `0x26E5`, `#1720`); spell/aura/proc/channel/talent parity (`#29`–`#35`, `#1361`, `#1630`). |
| M4 interaction | GO/item-use, quests/rewards, groups/loot, mail/trade/AH, vendor/bank, and flights end-to-end. | `10/10` live `qa_*` bot flows (`chat-check`, `quest-turnin --expect-level-up` Quest 783 + MariaDB `1 -> 2`, `movement-smoke`, `stand-state-smoke`, `bank-smoke`, `vendor-smoke`, `vendor-sell-smoke`, `homebind-smoke`, `equipment-set-race-smoke`, `trade-smoke`); cross-process MariaDB `mail_and_auction_restart` & `loot_money_restart`; production-linked `#1552`–`#1560` suites. |
| M5 lifecycle | Death/release/corpse/resurrection, homebind, transport/weather/world state, instances, and logout/relog recovery. | Death/graveyard/reclaim (`#43`), AreaTrigger cross-map transitions (`#56`, `#1557`), instances (`#45`), guild-bank repair (`#1553`), logout admission/delay/cancel (`#54`), and real-client clean `/logout` -> relog DB persistence (`online=0`, XP & CUF preserved). |
| M6 stability | Multi-session/map soak and periodic-save/recovery under load with no lost confirmed state or duplicate grants. | `5/5` disposable-MariaDB cross-process restart/quarantine suites PASS (`periodic_save_under_load` 8-session multi-wave 15-table saves + rollback negative control + child-process survival without logout, `loot_money_restart`, `loot_money_quarantine` `#1341`, `mail_and_auction_restart`, `module_durable_state_and_receipts`); 4-client live `SIGKILL`/restart recovery (`#1530`); exhaustive `persistence-access-snapshot.json` (`9,922` prod + `3,102` test rows, `0` gameplay SQL accesses). |

Wider target coverage was preserved under Part 2 (`#48`) without reducing the full 3.4.3 target; optional authoring tooling, the wider `#99` module ecosystem, and a production LFG queue remained outside the Part-1 playable exit (both `#48` and `#99` are now closed on `3.4.3`).

## Part 2 — full target parity coverage map (`#48`, closed)

`#48` completed the full 3.4.3 target beyond the playable Part-1 circuit across Waves `P2.1`–`P2.258` (see [part2-inventory.md](part2-inventory.md)). Legacy numeric baselines (`385/631` handlers, `42/150` effects, `5/255` auras, `110/325` stores) were retired in favor of target-version inventory and real-consumer verification for each domain below.

| Ledger | Required target coverage |
| --- | --- |
| L1 | Client packet handlers, metadata/admission, operation, and errors. |
| L2 | Server packet layouts, values, recipients, connection, and observable order. |
| L3 | Spell effects and their complete application chains. |
| L4 | Aura types, periodicity, stacking/removal, modifiers, and proc interactions. |
| L5 | Required DB2/DBC/GameTable catalogs, effective overlays/removals, and consumers. |
| L6 | Creature AI families and lifecycle beyond bounded combat slices. |
| L7 | SmartAI event/action/target execution and script integration. |
| L8 | Movement generators and transport/taxi/vehicle integration. |
| L9 | Terrain, pathfinding, LOS, collision, and required extraction/data support. |
| L10 | Conditions and their actual operation consumers. |
| L11 | Phasing and visibility refresh across state/lifecycle changes. |
| L12 | Complete item/inventory/bank/equipment/durability/buyback/gift behavior. |
| L13 | Complete quest rules, objective types, rewards, and persistent state. |
| L14 | Mail, calendar, petitions, and their delivery/lifecycle. |
| L15 | Target-version auction house and associated behaviors. |
| L16 | Battlegrounds, arenas, battlefields, and outdoor PvP. |
| L17 | Instances, save/bind/difficulty/lockouts/resets, and raids. |
| L18 | Achievements, reputation, skills, talents/glyphs, titles, and progression. |
| L19 | Pets, vehicles, totems, and related AI/state/lifetime. |
| L20 | Required first-party content scripts by family, independently of optional modules. |
| L21 | Warden/anticheat and target-supported enforcement. |
| L22 | UpdateField values and derived state, not only layouts. |
| L23 | Supported server configuration and effective runtime consumers. |
| L24 | Database statements/loaders, schemas, transactions, and recovery. |
| L25 | Remaining production runtime, grids, visibility/object updates, and legacy retirement. |
| L26 | Source-reference verification, including historical `#65` findings. |
| **L27** | **Explicit social coverage:** groups/raids, guilds, friends/ignores/channels, and automatic LFG beyond `#51`/`#582`. |
| **L28** | **Explicit authentication/network coverage:** bnet/world account and realm flows, session/connection lifecycle, and target-required security/protocol behavior. |

### Part 2 transition gate (completed)

Completed: after `#47` closed Part 1, the whole-port inventory was refreshed against that integration and versioned C++/data/captures in [part2-inventory.md](part2-inventory.md), and all `L1`–`L28` domains were closed under `#48` (`P2.1`–`P2.258`, `#1738`–`#2062`).
