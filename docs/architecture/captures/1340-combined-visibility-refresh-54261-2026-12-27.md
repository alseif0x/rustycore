# #1340 Paired Live Capture: Combined GameObject and Spell-Click Visibility Refresh (`3.4.3.54261`)

- **Date:** 2026-12-27
- **Issue:** `#1340` (`[F4] Refresh: C++ combined-packet parity for gameobject/spell-click visibility`)
- **Target client build:** Windows x64 `WowClassic.exe` `3.4.3.54261` (key-adjusted QA executable, isolated netns on remote GPU host; no live services or live schemas touched)
- **Host / environment:** RustyCore `aarch64` debug binaries (`4 vCPU / 23 GiB`) against persistent `qa_*` MariaDB sandbox (`qa_auth`, `qa_characters`, `qa_world`, `qa_hotfixes`)
- **Pinned C++ 3.4.3 oracle:** `/home/server/woltk-trinity-legacy` (`a5f8da2ebf5424bf0450ca4e08843ecbf72577bd`, `Player::UpdateVisibleGameobjectsOrSpellClicks` in `Player.cpp:24433-24496`, `UpdateData::BuildPacket` in `UpdateData.cpp:40-63`, `ViewerDependentValue<UF::ObjectData::DynamicFlagsTag>` in `ViewerDependentValues.h:87-147`)
- **Pre-fix Rust baseline:** `3.4.3` @ `726f66d62` (after landing the paired live-caught 93-opcode `CONNECTION_TYPE_REALM` routing + `SendPreparedGossip` empty-options redirect fix in PR #2063)

## 1. Test Fixture (Identical Across C++ Oracle, Pre-Fix Rust, and Post-Fix Rust)

- **Character:** `Realqac` (`guid=22`, Blood Elf Mage, level 80, non-GM `SecurityLevel=0`, `map=571`, `zone=3537`, Coast of Echoes / Borean Tundra `(2815.7, 6718.8, 9.795, o=2.42)`)
- **Quest state:** Quest `11642` (`Tank Ain't Gonna Fix Itself`) rewarded; Quest `11644` (`Super Strong Metal Plates!`) active and ready for turn-in (`10/10` item `34786` in bag) at NPC `Mobu` (`entry=25475`)
- **Simultaneously visible refresh targets in client visibility set:**
  - 4 quest-chest GameObjects (`Super Strong Metal Plate`, `GAMEOBJECT_TYPE_CHEST`, `Data1 = 23093` quest loot table for `34786`): 2x `187684`, 1x `187685`, 1x `187687`
  - 6 conditioned spell-click Vehicles (`Horde Siege Tank`, `entry=25334`, `UNIT_NPC_FLAG_SPELLCLICK` + `CONDITION_SOURCE_TYPE_SPELL_CLICK_EVENT` requiring quest `11652`)
  - 2 `Infected Kodo Beast` Vehicles (`entry=25596`, `creature_template.npcflag = 0`, `VehicleId = 29`, conditioned spell-click; see Section 4 boundary note)

## 2. Wire-Level Comparison on `CMSG_QUEST_GIVER_CHOOSE_REWARD` (`0x349A`)

### A. Pinned C++ 3.4.3 Oracle (`2,044` total packets, `0` `CMSG_OBJECT_UPDATE_FAILED`)

Immediately after `#1804 CMSG_QUEST_GIVER_CHOOSE_REWARD (0x349A)` and `#1805 SMSG_QUEST_GIVER_QUEST_COMPLETE (0x2A83, conn=0)`, C++ emitted **one single combined `SMSG_UPDATE_OBJECT`** (`#1822`, `0x27CB`, `conn=1`, `len=327`, `num_updates=12`, `map=571`, `has_destroy=false`, `data_size=316`):

- 8 Vehicle `UPDATETYPE_VALUES` blocks (6x `25334` + 2x `25596`), each `sz=13`:
  `20000000080006000000000000` (`TYPEID_UNIT`, `NpcFlags[0] = 0`, `NpcFlags[1] = 0`)
- 4 GameObject `UPDATETYPE_VALUES` blocks (2x `187684`, 1x `187685`, 1x `187687`), each `sz=9`:
  `01000000500000ffff` (`TYPEID_OBJECT`, `ObjectData::DynamicFlags = 0xFFFF0000`, i.e. `pathProgress = 0xFFFF`, `dynFlags = 0x0000`)

### B. Pre-Fix Rust (`726f66d62`, `683` total packets, `0` `CMSG_OBJECT_UPDATE_FAILED`)

Immediately after `seq=530 CMSG_QUEST_GIVER_CHOOSE_REWARD (0x349A)` and `seq=532 SMSG_QUEST_GIVER_QUEST_COMPLETE (0x2A83, conn=0)`, pre-fix Rust showed **three wire divergences**:

1. **Fragmented per-object packets (`#1340`):** emitted **6 separate `SMSG_UPDATE_OBJECT` packets** (`seq=540..545`, each `len=41`, `num_updates=1`, `conn=1`) instead of one combined packet.
2. **Missing untouched canonical quest GameObjects:** emitted **0** blocks for `187684`/`187685`/`187687` because `refresh.rs` constructed a fallback `RepresentedGameObjectUseState` with `..Default::default()`, leaving `chest_loot_source = None` even though `GameObjectTemplateLifecycleStoreLikeCpp` had `Data1 = 23093`.
3. **`ObjectData::DynamicFlags` high-word mismatch:** `represented_gameobject_dynamic_flags_for_player_like_cpp` initialized `path_progress = (state.dynamic_flags >> 16) & 0xFFFF` (`0x0000` for canonical untouched chests) instead of C++ `ViewerDependentValues.h:90`'s `uint16 pathProgress = 0xFFFF` default (with only `GAMEOBJECT_TYPE_TRANSPORT` and `GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT` copying `dynamicFlags >> 16`).

### C. Post-Fix Rust (`1,190` total packets, `0` `CMSG_OBJECT_UPDATE_FAILED`)

Immediately after `seq=304 CMSG_QUEST_GIVER_CHOOSE_REWARD (0x349A)` and `seq=306 SMSG_QUEST_GIVER_QUEST_COMPLETE (0x2A83, conn=0)`, post-fix Rust emitted **one single combined `SMSG_UPDATE_OBJECT`** (`seq=314`, `0x27CB`, `conn=1`, `len=275`, `num_updates=10`, `map=571`, `has_destroy=false`, `data_size=262`):

| Block | Type | Entry | Counter | `sz` | Payload Hex | C++ `#1822` Match |
|---|---|---|---|---|---|---|
| 0 | `GameObject` | `187684` | `6` | `9` | `01000000500000ffff` | **Exact byte match** |
| 1 | `GameObject` | `187684` | `7` | `9` | `01000000500000ffff` | **Exact byte match** |
| 2 | `GameObject` | `187685` | `12` | `9` | `01000000500000ffff` | **Exact byte match** |
| 3 | `GameObject` | `187687` | `25` | `9` | `01000000500000ffff` | **Exact byte match** |
| 4..9 | `Vehicle` | `25334` | `12..17` | `13` | `20000000080006000000000000` | **Exact byte match** |

- Client accepted the combined packet with **`0` `CMSG_OBJECT_UPDATE_FAILED`**, `0` runtime `ERROR` logs, `61.5 FPS`, and cleared quest `11644` cleanly (`Super Strong Metal Plates! completed.`, `Reputation with Warsong Offensive increased by 250.`).

## 3. Code Changes & Automated Regressions

- [refresh.rs](../../../crates/wow-world-quest/src/quest/visibility/refresh.rs): unified `update_visible_gameobjects_like_cpp`, `update_visible_spell_clicks_like_cpp`, and `update_visible_gameobjects_or_spell_clicks_like_cpp` to accumulate all qualifying `UPDATETYPE_VALUES` blocks in deterministic sorted-GUID order (GameObjects then spell-click creatures/vehicles) and emit one combined `SMSG_UPDATE_OBJECT` via `publish_combined_refresh_blocks_like_cpp` (suppressing emission when `blocks.is_empty()`). Hydrates `chest_loot_source`, `goober_use_source`, and `gathering_node_loot_id` from `gameobject_template_lifecycle_store()` for canonical untouched GameObjects.
- [gameobject_flags.rs](../../../crates/wow-world-quest/src/quest/visibility/gameobject_flags.rs): aligned `viewer_gameobject_path_progress_like_cpp` with C++ `ViewerDependentValues.h:90,117-123` (`pathProgress = 0xFFFF` for all non-transport GameObjects; `(canonical_dynamic_flags >> 16) & 0xFFFF` only for `GAMEOBJECT_TYPE_TRANSPORT` and `GAMEOBJECT_TYPE_MAP_OBJ_TRANSPORT`), with unit test `viewer_path_progress_defaults_to_ffff_except_transports_like_cpp`.
- [visibility_refresh_combined_packet_1340.rs](../../../crates/wow-world/tests/visibility_refresh_combined_packet_1340.rs): byte-for-byte integration regression locking the single combined `SMSG_UPDATE_OBJECT` header, `01000000500000ffff` GO block bytes, `20000000080006000000000000` Vehicle block bytes, and negative control (`0` packets when zero visible objects qualify).
- Updated existing unit test assertions (`scenarios_visibility_3.rs`, `fixtures/packets.rs`, `scenarios_world_entities_7.rs`, `loot_6.rs`) for combined publication and the `0xFFFF_0000` default `pathProgress` high word.

## 4. Separate Out-of-Scope Observation

- **Vehicle `25596` (`Infected Kodo Beast`):** In `qa_world`, `creature_template.entry = 25596` has `npcflag = 0` and `VehicleId = 29`. C++ `Creature::CreateFromProto` dynamically adds `UNIT_NPC_FLAG_SPELLCLICK` when a vehicle kit with seats is instantiated (`Creature.cpp`), which is why C++ `#1822` included 2 extra Vehicle blocks (`12` total vs `10` in Rust). That spawn-time vehicle-kit `UNIT_NPC_FLAG_SPELLCLICK` synthesis is independent of `#1340`'s combined visibility-refresh packet contract and is recorded here for follow-up tracking.
