# World Spawns, MapDifficulty WDC4, Transport Maps, Raid Downscaling & Calendar QA (`3.4.3.54261`, 2026-12-29)

- **Date:** 2026-12-29
- **Target client:** Windows x64 WotLK Classic `3.4.3.54261` (`WowClassic.exe`, 60 FPS headless `gamescope` inside isolated netns over SSH `-R` tunnel to isolated local `qa_*` sandbox)
- **Host:** `aarch64` Linux (4 vCPU / 23 GiB)
- **C++ reference:** `/home/server/woltk-trinity-legacy` (`a5f8da2eb`)
- **World data reference:** TrinityCore `TDB_full_world_335.26091_2026_09_09` (pre-Cataclysm WotLK 3.3.5a spawn & calendar baseline, mapped into `3.4.3.54261` schema/DB2 contracts)

## 1. Root Causes Identified

A full world-wide audit across all `creature`, `gameobject`, `MapDifficulty.db2`, transport, raid difficulty, and `game_event` data uncovered five distinct root causes behind missing/misplaced NPCs, gameobjects, seasonal events, and empty raids:

1. **`MapDifficultyStore::load` WDC4 field-offset bug (`crates/wow-data/src/map.rs`):**
   - `DB2Metadata.h::MapDifficultyMeta` defines `FieldCount = 10`, `FileFieldCount = 9`, `ParentIndexField = 9` (`MapID`), with physical field 8 being `Flags` and logical field 9 (`MapID`) stored in the WDC4 relationship block.
   - Rust previously read physical field 8 (`Flags`, values `0`/`32`) as `map_id`, causing `MapDifficultyStore` to index almost every map under nonexistent map IDs `0`/`32` instead of the real map IDs.
   - Additionally, `MapDifficultyStore::by_map_difficulty` used a `HashMap`, making `default_for_map_like_cpp` non-deterministic when multiple difficulties carried `DIFFICULTY_FLAG_DEFAULT` (e.g., `3` and `4` on WotLK raids). Switched to `BTreeMap<(u32, u8), u32>` with range iteration so `3` (10 Player) is deterministically selected first.

2. **Missing C++ `ObjectMgr::_transportMaps` wiring (`crates/wow-data/src/gameobject_template.rs`, `crates/wow-world-spawn`, `crates/world-server`):**
   - `SpawnStore` previously had `TRANSPORT_MAP_IDS_REPRESENTED: &[u32] = &[]`, dropping valid ship/zeppelin/ICC-gunship transport-map spawns (`type = 15` `data[6]` and `type = 38` `data[0]`).
   - Wired `GameObjectTemplateLifecycleStoreLikeCpp::transport_map_ids_like_cpp()` into `SpawnStore` loading so all transport-map spawns index cleanly (`empty-difficulty = 0`).

3. **Cataclysm-corrupted `TDB 343.24081` world spawns, Retail `spawnDifficulties`, orphaned child metadata & stale `game_event` calendar (`core:world:2026.12.29.00`):**
   - Ten classic/WotLK maps (`0` Eastern Kingdoms, `1` Kalimdor, `33` Shadowfang Keep, `34` The Stockade, `36` The Deadmines, `43` Wailing Caverns, `109` Sunken Temple, `309` Zul'Gurub, `369` Deeprun Tram, `568` Zul'Aman) contained post-Cataclysm Retail coordinates and Retail `spawnDifficulties` (`14/15/16/17/23/24`), causing classic NPCs/GOs to float, sink underground (e.g., Darnassus Temple of the Moon buried ~32m under terrain), or fail to spawn altogether.
   - Kept WotLK/TBC/Classic dungeons & raids (`409, 451, 469, 509, 531, 547, 553, 564, 603`) contained Retail `spawnDifficulties` tokens that never matched build-`54261` `MapDifficulty.db2`.
   - `TDB 343.24081` also carried `1,445` Retail-only `gameobject` rows (`map IN (669, 670)` or `> 724`), `4,287` pre-existing orphaned child rows, and expired/misconfigured `game_event` rows.
   - Atomic migration `sql/updates/world/wotlk_classic/2026_12_29_00_world.sql` (SHA-256 `e7222847273d0d4a460b72061dd84564b58d345f38f9f793f1242781dcb8f177`) restores pre-Cataclysm WotLK 3.3.5a spawns and child metadata (`creature`, `gameobject`, `creature_addon`, `gameobject_addon`, `waypoint_path`/`waypoint_path_node`, `pool_template`/`pool_members`, `spawn_group`/`spawn_group_template`, `creature_formations`, `game_event_creature`, `game_event_gameobject`, `smart_scripts`, `conditions`) across all 10 corrupted maps with exact `3.4.3.54261` `Phase.db2`/`PhaseXPhaseGroup.db2` mapping, restores missing Darkmoon Faire Terokkar (`530`, events `3`/`77`) and Dalaran Argent Tournament heralds (`571`, events `74`/`75`), prunes Retail-only GOs and orphaned child rows, repairs `spawnDifficulties` on kept maps (including exact Ulduar `3`/`4`/`3,4` split), and restores all 84 WotLK `game_event` rows through `2030-12-31 06:00:00` with valid build-`54261` `Holidays.db2` IDs (`374/375/376`).

4. **Raid map downscaled difficulty dropped in `MapManager::create_map_decision_like_cpp` (`crates/wow-map/src/manager/state_2.rs`, `crates/wow-world-instances`):**
   - Discovered during live `3.4.3.54261` visual QA: all 4 tested raids (`309`, `603`, `532`, `564`) loaded at 60 FPS with `0` `CMSG_OBJECT_UPDATE_FAILED` yet spawned `0` creatures and displayed minimap banner `0`.
   - In C++ `MapManager::CreateMap` (`MapManager.cpp:176-177`), `DB2Manager::GetDownscaledMapDifficultyData(mapId, difficulty)` mutates `difficulty` by reference; in `3.4.3.54261`, `Difficulty.db2` has no `DIFFICULTY_NORMAL_RAID` (`14`) entry and no `DIFFICULTY_FLAG_LEGACY` on difficulties `3`/`4`/`5`/`6`. Rust computed `difficulty_context.difficulty_id` (the downscaled ID: `148`, `3`, `4`, `9`) but never assigned `difficulty = difficulty_context.difficulty_id`, creating every raid `ManagedMap` with `spawn_mode = 14` so `SpawnStore::cell_object_guids(map_id, spawn_mode, cell_id)` returned empty.
   - Also updated `map_entry.rs` and `admission.rs` to pass the downscaled difficulty into `access_requirement_abort_like_cpp` matching `Map::PlayerCannotEnter` (`Map.cpp:1780-1792`).

5. **Hardcoded `WorldServerInfo::default_open_world()` & missing post-add raid/dungeon difficulty notification (`crates/wow-packet`, `crates/wow-world-character`):**
   - Both login (`send_initial_packets_before_add_to_map`) and far-teleport (`handle_world_port_response_with_catalogs_like_cpp`) previously sent `WorldServerInfo { difficulty_id: 0 }` without `InstanceGroupSize`, causing the 3.4.3 client minimap banner to render `0`.
   - Implemented C++ `WorldServerInfo` (`MiscPackets.cpp:205-226`, `Player.cpp:23531-23539`) with live `DifficultyID` + `InstanceGroupSize` (`MaxPlayers`) and C++ `Player::SendInitialPacketsAfterAddToMap` (`Player.cpp:23639-23647`) `RaidDifficultySet`/`DungeonDifficultySet` emission with cross-socket ordering fences.

## 2. Isolated QA Server Boot & Migration Metrics

- Migration apply on isolated `qa_world`: `rustycore-db migrate` applied `core:world:2026.12.29.00` atomically in **31.7s**; `rustycore-db validate` returned **`compatible` (exit 0)**.
- Isolated QA `world-server` boot metrics:
  - `creatures`: `rows=152949`, `indexed=143017`, `event-managed=9931`, **`empty-difficulty=0`**, `missing-map=1` (Programmer Isle `451`)
  - `gameobjects`: `rows=92953`, `indexed=61486`, `event-managed=31417`, **`empty-difficulty=0`**, `missing-map=50` (Programmer Isle `451`)
  - `formations`: `1994/1994` (`0` missing-leader, `0` missing-member, `0` duplicate, `0` pruned)
  - `poolmgr`: `templates=3635/3635`, `go-members=26349/26349`, `pool-members=2589/2589`, `relation-removals=0`, `map-mismatches=0`, `circular=0`, `skipped-empty=0`, `skipped-broken=0`
  - `spawn-group`: `98714/98714` (`0` missing-spawn, `0` invalid-type, `0` missing-group, `0` map-mismatch, `0` duplicate)
  - Holiday warnings: **`0`**

## 3. Live Real-Client Visual QA (`WowClassic.exe 3.4.3.54261`)

Every single check across all 6 capitals, Winter Veil seasonal spawns, phased NPC exclusion, 2 restored classic dungeons, and 4 raids rendered at **59.6–60.4 FPS** with **`0` `CMSG_OBJECT_UPDATE_FAILED`**:

| Location / Map | Difficulty / Banner | Visual & Log Verification |
| --- | --- | --- |
| Orgrimmar — Valley of Strength (`map 1`) | Open world (`0`) | Winter Veil tree, gifts, roof lights, **Great-father Winter (13445)**, Orc Commoner holiday dialogues (`59.6–60.2 FPS`); Battle-for-the-Undercity phased NPCs (`31416`, `PhaseGroup=369`) strictly hidden (`source not visible`). |
| Orgrimmar — Grommash Hold & Skyway (`map 1`) | Open world (`0`) | **Thrall `<Warchief>`**, Kor'kron Elites, Ambassador Sunsorrow on throne; **Doras `<Wind Rider Master>`** standing cleanly on top of the wind rider tower (`59.9–60.0 FPS`). |
| Stormwind Keep (`map 0`) | Open world (`0`) | **King Varian Wrynn**, Anduin Wrynn, Advisor, and 4 golden lions (`60.0 FPS`). |
| Ironforge — Commons & High Seat (`map 0`) | Open world (`0`) | Winter Veil tree, presents, velvet rope queue, **Greatfather Winter (13444)**, Wulmort & Macey Jinglepocket; **King Magni Bronzebeard**, Senator Barin Redstone, Royal Historian Archesonus (`59.9 FPS`). |
| Undercity — Royal Quarter (`map 0`) | Open world (`0`) | **Lady Sylvanas Windrunner**, Champion Cyssa Dawnrose, Ambassador Sunsorrow (`59.9 FPS`). |
| Darnassus — Temple of the Moon (`map 1`) | Open world (`0`) | **Tyrande Whisperwind** and trainers standing cleanly on the marble floor (previously buried ~32m underground; `59.8 FPS`). |
| Thunder Bluff — High Rise (`map 1`) | Open world (`0`) | **Cairne Bloodhoof** and Bluffwatcher/Honor Guards (`60.4 FPS`). |
| The Deadmines (`map 36`) | Normal 5 (`1`) | Previously empty; **Edwin VanCleef**, **Captain Greenskin**, Defias Pirates (`128` creatures + `35` GOs loaded, `60.0 FPS`). |
| The Stockade (`map 34`) | Normal 5 (`1`) | Previously empty; main hall populated with **Defias Prisoners** (`93` creatures + `5` GOs loaded, `59.9 FPS`). |
| Zul'Gurub (`map 309`) | 20 Player (`148` / banner **`20`**) | **High Priest Venoxis** + **4 Razzashi Cobras** at The Coil altar + bloodvine/chest (`359` creatures + `48` GOs loaded, `60.0 FPS`). |
| Ulduar (`map 603`) | 10 Player (`3` / banner **`10`**) | Expedition Base Camp with **Brann Bronzebeard**, **Archmage Pentarus**, Kirin Tor Mages, **Salvaged Siege Engines**, **Salvaged Choppers** (`59.9 FPS`). |
| Karazhan (`map 532`) | 10 Player (`3` / banner **`10`**) | The Banquet Hall with **Moroes** behind the feast table; client chat confirmed `"Raid Difficulty set to 10 Player."` (`60.1 FPS`). |
| Black Temple (`map 564`) | 25 Player (`4` / banner **`25`**) | Karabor Sewers with **Aqueous Lord** and sewer spawns (`59.9 FPS`). |

## 4. Cleanup Verification

- Remote host `wowchad.work.gd`: all QA client/gamescope/netns processes terminated and temporary directories/sockets removed (`CLEAN_PROCS=0`, `CLEAN_FILES=0`), leaving unrelated host user sessions untouched.
- Local sandbox: QA daemon stopped (`LOCAL_QA_PORTS_FREE=1`), live services untouched (`4/4` ports up), `qa_auth`/`qa_characters`/`qa_world` restored from pre-QA dumps, `rustycore-db migrate --dry-run` verified exit code `3` (`Pending core:2026.12.29.00`), and `/tmp/rc-world-qa` + `/tmp/tdb335-audit` removed (`TMP_CLEAN=1`).

## 5. Follow-up Extended Real-Client Tour & 3 Live-Caught Fixes (`v3.4.3.5`, `core:world:2026.12.29.01`)

A follow-up multi-round real-client visual & interactive validation tour on Windows x64 `WowClassic.exe 3.4.3.54261` against the `v3.4.3.4` (`7085930c1`) release binaries on isolated `qa_*` verified **35 screenshots across 24 additional zones, instances, and live NPC interactions** (`0` `CMSG_OBJECT_UPDATE_FAILED`), paired with an exhaustive 24-check world DB integrity audit:

- **Additional locations & live interactions verified (`0` `CMSG_OBJECT_UPDATE_FAILED`):**
  - **Orgrimmar (all districts):** Valley of Strength (bank, mailbox, Winter Veil tree), Auction House (Auctioneer Wabang/Grimful, Grunt, podium), The Drag (Skinning/Leatherworking shop — Thuwd, Kamari, Karolek, Tamar), Valley of Honor (Weapon Master, banner, mailbox), Valley of Spirits (Deino `<Mage Trainer>`), Cleft of Shadow (Warlock trainer), Wind Rider Tower (Doras targeted).
  - **Kalimdor & Eastern Kingdoms hubs:** Durotar Zeppelin Tower (Snurk Bucksquick), Razor Hill (Orgnil Soulscar), Elwynn Goldshire (Marshal Dughan, Smith Argus), Dun Morogh Kharanos Thunderbrew Distillery (Innkeeper Belm + Winter Revelers), Tirisfal Brill Gallows' End Tavern (Innkeeper Renee), Stranglethorn Booty Bay (Gringer + Goblin Commoners), Mulgore Bloodhoof Village (Vorn Skyseer), Teldrassil Dolanaar Inn (Innkeeper Keldamyr), Barrens Crossroads (Devrak + Wyverns).
  - **Outland (`530`), Northrend (`571`) & Deeprun Tram (`369`):** Shattrath Terrace of Light (A'dal, Khadgar, General Tiras'alan, Winter Veil), Silvermoon Sunfury Spire (Lor'themar Theron, Halduron Brightwing, Rommath), Dalaran Violet Citadel (Rhonin, Vereesa, Aethas, Modera) & Runeweaver Square, Icecrown Argent Tournament Grounds (Akiak + mounts), Deeprun Tram Stormwind station platform (`369`).
  - **Restored dungeons & WotLK raids:** Shadowfang Keep (`33`, Deathstalker), Wailing Caverns (`43`, Disciple of Naralex), Sunken Temple (`109`, Hall of the Cursed + Atal'ai Slave), Zul'Aman (`568`, banner **`10`**), Naxxramas (`533`, banner **`10`**), Icecrown Citadel Light's Hammer (`631`, banner **`10`**, Argent Commander & Ebon Blade Commander).
  - **Live NPC UI interactions (Stormwind Trade District):** Auctioneer Jaxon (full `Browse Auctions` UI opened), Gryphon Master Dungar Longdrink (flight-master gossip UI opened), Innkeeper Allison (gossip + quest `! Assisting Arch Druid Staghelm` + hearthstone bind + vendor menu opened alongside dancing Winter Revelers).

- **3 real bugs caught during the real-client tour & DB audit, fixed and re-verified:**
  1. **Holiday calendar drift (`crates/wow-game-events/src/holidays.rs`):** `set_holiday_event_time_like_cpp` overwrote `event.occurence` to `YEAR / MINUTE` (`518_400` min = 360 days) even after static `3.4.3.54261` `Holidays.db2` explicit dates (ending in 2024) were exhausted on variable-date yearly holidays (`CalendarFilterType == -1`, `Looping == 0`, `single_date == false`). By Dec 29, 2026, Lunar Festival (`event 7`, `holiday 327`, SQL `start_time = 2020-01-24`) had drifted 31.5 days backwards (`2531 % 360 = 11 < 14`), spawning Lunar Festival Firework Launchers & Lanterns right next to Winter Veil Christmas trees in Dalaran Runeweaver Square and causing Orc, Goblin, and Human Commoners to speak Lunar Festival lines during Winter Veil. Fixed by re-anchoring exhausted non-looping yearly holidays onto the active or next upcoming civil year (`cur_year - 1`, `cur_year`, `cur_year + 1`, with Feb 29 leap-day clamping) using a 365-day cadence (`GAME_EVENT_GREGORIAN_YEAR_MINUTES = 525_600`), covered by 2 new regression tests (`wow-game-events`: `12/12` PASS; `wow-world-spawn`: `1/1` PASS).
  2. **Missing `creature_model_info` rows (`core:world:2026.12.29.01`):** `RUST_LOGIN grid_load` in Orgrimmar surfaced `creature_load_record_missing=3`, traced to `153` `DisplayID`s referenced by `creature_template_model` / overrides (affecting `547` spawned creatures across `65` templates, including `52` `Winter Reveler`s with `DisplayID 15713`) missing from `creature_model_info`, plus `20` `Smoldering Scrap Bunny` (`30169`) spawns with bogus `creature.modelid = 1`. Backfilled all `153` rows (`85` from AzerothCore `3.3.5a`, `15` from same-template siblings, `53` WotLK Classic `3.4.3` HD defaults) and reset `modelid = 0` on `30169`.
  3. **Residual pre-existing `TDB 343.24081` orphans & yearly non-holiday leap-year drift (`core:world:2026.12.29.01`):** Pruned `24` template-less Retail `gameobject` rows (`maps 30, 530, 571`), `21` orphan `pool_members` referencing nonexistent `pool_template 369`, and `2` nonexistent `creature_addon.PathId` values (`9069120`, `9266880` on `map 571`); re-anchored yearly non-holiday `game_event` `start_time`s (`event 6` New Year's Eve, `event 52` Winter Veil: Gifts, `events 34–45` Brew of the Month, `70`, `72`, `78`) to 2025/2026 so leap-year drift no longer hides Winter Veil Gifts on Dec 29 or activates New Year's Eve 2 days early.

- **Post-fix verification on isolated `qa_world` + rebuilt `--release` `world-server`:**
  - `rustycore-db migrate` + `validate`: **`compatible` (exit 0)**; exhaustive 24-check world DB integrity audit: **`TOTAL_INTEGRITY_ERRORS=0`** across every check (including `0` missing `creature_model_info`, `0` missing `gameobject_template`, `0` orphan `pool_members`, `0` invalid `PathId`).
  - Rebuilt `--release` `world-server` boot: `empty-difficulty=0`, **`poolmgr creature-members loaded=1576/1576`** (`0` skipped), `spawn-group 98714/98714`, `0` holiday warnings.
  - Live loopback verification via `tools/qa/sandbox.py chat-check` (`wow-test-bot`, build `54261`, `TESTBOT1@bot.local` logging into Orgrimmar Valley of Strength; remote GPU host `wowchad.work.gd:2222` timed out offline after the 35-screenshot tour): `.event activelist` confirmed **`2 - Winter Veil (Active)`**, **`52 - Winter Veil: Gifts (Active)`**, **`36 - Brew of the Month December (Active)`**, with **`Lunar Festival` (7) and `New Year's Eve` (6) completely absent** (`-202` Lunar Festival GOs despawned in Orgrimmar, `641 -> 439`; `creature_load_record_missing` dropped `3 -> 1`). Local `qa_auth`/`qa_characters`/`qa_world` restored from pre-tour dumps and `/tmp/rc-qa-tour` removed (`QA_PORTS_FREE=OK`, `QA_TMP_CLEANED=OK`).
