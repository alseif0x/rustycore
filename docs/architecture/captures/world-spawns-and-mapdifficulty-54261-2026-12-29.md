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
