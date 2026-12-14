# Part 2 Whole-Port Inventory (`#48`, Ledgers `L1`–`L28`)

**Date:** 2026-12-14 · **Measured snapshot:** `3.4.3` @ `e3e05fee6` (baseline `7e4bb4fcc`) · **C++ 3.4.3 oracle:** `/home/server/woltk-trinity-legacy` (`a5f8da2eb`) · **Host:** `aarch64`.

This document records the fresh whole-port inventory required after closing Part 1 (`#47`) and the architecture programme (`#584` → `#583` → `#153`), and tracks verified Part-2 (`#48`) wave progress on `3.4.3`. Every number below is measured directly against the repository and C++ 3.4.3 reference rather than copied from legacy baselines.

## 1. Machine-measured coverage snapshot (`e3e05fee6` vs C++ `a5f8da2eb`)

| Ledger | Measured surface | Baseline `7e4bb4fcc` | Current `3.4.3` (`e3e05fee6`) | C++ 3.4.3 reference | Remaining gap |
| --- | --- | --- | --- | --- | --- |
| **L1** | Non-NULL client packet handlers (`world-handler-contract.tsv` vs `Opcodes.cpp`) | `489` registered (`121` missing) | **576 registered (`100.0%` of active `WorldSession` handlers)** | `481` active `WorldSession` handlers (+ `6` socket-layer `STATUS_NEVER`/`EarlyProcess`) | **0 active `WorldSession` handlers** (only socket-layer opcodes below `WorldSession`) |
| **L2** | Server opcodes (`cpp-server-opcodes.tsv` & `wow-constants/src/opcodes/server.rs`) | `627 / 671` matched | **671+ constants** + new Part-2 payload structs (`PlayMusic`, `RespecWipeConfirm`, `PvpMatchStatistics`, `WorldServices`, `CharacterLobby`, `ItemExtra`, `Guild`, `Petition`, `LFG`, `Pet`) | `671` non-unhandled server opcodes | Broader payload producers for remaining edge-case sub-systems |
| **L3** | Spell effects (`SPELL_EFFECT_*` refs vs `Spell::Effect*`) | `104` distinct refs | **312** distinct refs; **124+ direct `Spell::Effect*` handlers** (`+22` WotLK effects in P2.10/P2.11, `+12` profession/enchant/item/currency effects in P2.18, `+8` pet/gathering/taxi/skill effects in P2.21) + DB2 `EffectItemType` projection + WotLK spell crit & school resist (`D-H3` closed) | `178` active C++ `Spell::Effect*` handlers | Remaining niche WotLK effects (e.g. `TameCreature`, `SummonPet`, scripted dummy hooks) |
| **L4** | Aura types (`SPELL_AURA_*` refs vs `AuraEffect::Handle*`) | `147` distinct refs | **255** distinct refs; **`+24` runtime WotLK `AuraEffect` handlers** in P2.12/P2.13/P2.23 (movement physics + `MoveSetFlag`, disarm, feign death, scale, FFA PvP, school/damage/dispel/mechanic immunities, spell reflection, victim damage-taken flat/pct `14`/`87`, `SCHOOL_ABSORB` `69`, `MANA_SHIELD` `97` wired into live combat & `SpellNonMeleeDamageLog.absorbed`) | `197` active C++ `AuraEffect::Handle*` handlers | Remaining niche WotLK & post-WotLK aura handlers |
| **L5** | DB2/DBC data stores (`pub struct *Store*` across `crates/`) | `67` `*Store` structs | **178** `*Store*` structs | `325` `DB2Storage` declarations | Remaining stores needed on demand per vertical |
| **L7** | SmartAI (`SmartScriptMgr.h`, `SmartScript.cpp`) | `0` SmartAI runtime | **`wow-ai` interpreter + live `wow-world-creature` runtime** (`Spawn`/`Aggro`/`Damaged`/`Evade`/`Death`/`Update`, `+27` creature/map/world actions in P2.14 & P2.19: `Morph`, `Mount`, `SetSheath`, `SetUnitFieldBytes1`, `SetRoot`, `SetVisibility`, `RemoveAurasFromSpell`, `SetHomePos`, `ForceDespawn`, `AddThreat`, `AttackStart`, `AttackStop`, `CombatStop`, `SetRun`, `FleeForAssist`, `PlayAnimKit`, `KillUnit` self & target, `MoveToPos`+`MovementInform`, `CallForHelp`, `DoAction`+`ActionDone`, `SetData`+`DataSet`, `SummonCreature`+`SummonedUnit`, `SetInCombatWithZone`, `CallAreaExploredOrEventHappens`, `FailQuest`, `CallKilledMonster`, `execute_smart_pending_casts_like_cpp`) | `132` `SMART_EVENT_*`, `154` `SMART_ACTION_*`, `32` `SMART_TARGET_*` | Remaining SmartAI events/actions (waypoints, gossip/GO scripts, timed actionlists) |
| **L15** | Dungeon & Raid `InstanceScript` (`InstanceScript.h/.cpp`) | Bind/lock lifecycle only | **Canonical `InstanceScript` boss encounter state machine, door conjunction rules & save-data persistence** (`instance_script.rs` P2.22) | Per-dungeon/raid concrete boss scripts | Concrete WotLK dungeon/raid scripts & GameObject door dispatch wiring |
| **L16** | Battlegrounds & Arenas (`Battleground.cpp`, `ArenaTeam.cpp`) | Queue intents only | **Live BG match tracker, live combat damage scoring & exact C++ 3.4.3 Arena Elo/MMR rating engine** (`bg_match_tracker.rs` P2.16, `arena_rating.rs` + `creature_damage.rs` P2.20) | Full `BattlegroundMgr` + per-BG scripts | Per-BG interactive GO/flag/node mechanics & Arena DB persistence |
| **L18** | Achievements & Criteria (`AchievementMgr.cpp`) | Loot-money only | **Full WotLK `AchievementMgr::UpdateCriteria` runtime + full login `SendAllData`** (`achievements_runtime.rs` P2.15) | Full `Achievement.db2`/`Criteria.db2` tree evaluation | Full DB2 criteria tree loader & timed criteria |
| **L19** | Pets, Stables & Totems (`PetAI.cpp`, `PetHandler.cpp`) | Action-bar metadata only | **All 13 pet/stable handlers + canonical `PetAI::UpdateAI` tick, `MoveTo` & `ACT_ENABLED` spell autocast** (`pet_ai_tick.rs` P2.17/P2.20, `pet_and_skill_effects.rs` P2.21) | Full `PetAI` + pet spell autocast & DB persistence | Hunter pet stable DB save/load & full pet talent sync |
| **L24 / Defects** | `EXISTING-CODE-DEFECTS.md` & `Player::SaveToDB` | `3` High defects open (`D-H3`, `D-H8`, `D-H11`) | **0 open defects (`100%` closed)**: canonical cross-session vendor stock (`D-H11`, `#1739`), WotLK spell crit & school resist (`D-H3`, `#1740`), 35-column `character_stats` persistence (`D-H8`, `#1741`) | Full `Player::SaveToDB` parity | Remaining secondary persistence tables (Guild Bank/BG/Pet/Arena) |

## 2. Historical baseline — L1 missing client handlers at `7e4bb4fcc` (`121` total — all `100%` closed by PR `#1738`)

| C++ owner file | Missing | Representative opcodes | Target Part-2 macro |
| --- | ---: | --- | --- |
| `game/Handlers/GuildHandler.cpp` | **36** | `CMSG_GUILD_GET_ROSTER`, `CMSG_GUILD_INVITE_BY_NAME`, `CMSG_GUILD_LEAVE`, `CMSG_GUILD_PROMOTE_MEMBER`, `CMSG_GUILD_DEMOTE_MEMBER`, `CMSG_GUILD_OFFICER_REMOVE_MEMBER`, `CMSG_GUILD_SET_GUILD_MASTER`, `CMSG_GUILD_DELETE`, `CMSG_GUILD_ADD_RANK`, `CMSG_GUILD_DELETE_RANK`, `CMSG_GUILD_SET_RANK_PERMISSIONS`, `CMSG_GUILD_SHIFT_RANK`, `CMSG_GUILD_UPDATE_MOTD_TEXT`, `CMSG_GUILD_UPDATE_INFO_TEXT`, `CMSG_GUILD_SET_MEMBER_NOTE`, `CMSG_SWAP_ITEM_WITH_GUILD_BANK_ITEM`, `CMSG_SWAP_GUILD_BANK_ITEM_WITH_GUILD_BANK_ITEM`, `CMSG_MERGE_*_GUILD_BANK_*`, `CMSG_SPLIT_*_GUILD_BANK_*` | **P2.1** (L27 Guilds & Petitions) |
| `game/Handlers/PetitionsHandler.cpp` | **6** | `CMSG_PETITION_SHOW_LIST`, `CMSG_PETITION_BUY`, `CMSG_PETITION_SHOW_SIGNATURES`, `CMSG_OFFER_PETITION`, `CMSG_TURN_IN_PETITION`, `CMSG_PETITION_RENAME_GUILD` | **P2.1** (L27 Guilds & Petitions) |
| `game/Handlers/LFGHandler.cpp` | **17** | `CMSG_DF_JOIN`, `CMSG_DF_LEAVE`, `CMSG_DF_PROPOSAL_RESPONSE`, `CMSG_DF_SET_ROLES`, `CMSG_DF_BOOT_PLAYER_VOTE`, `CMSG_DF_TELEPORT`, `CMSG_DF_GET_SYSTEM_INFO`, `CMSG_DF_GET_JOIN_STATUS` | **P2.4** (L27 LFG / Dungeon Finder) |
| `game/Handlers/BattleGroundHandler.cpp` | **11** | Battleground/Arena queue, join, leave, status, and Commentator opcodes | **P2.3** (L16 Battlegrounds & Arenas) |
| `game/Handlers/PetHandler.cpp` + `NPCHandler.cpp` (stables) | **13** (`10` + `3`) | `CMSG_PET_ACTION`, `CMSG_PET_CAST_SPELL`, `CMSG_PET_ABANDON`, `CMSG_PET_RENAME`, `CMSG_PET_SET_ACTION`, `CMSG_PET_SPELL_AUTOCAST`, `CMSG_PET_STOP_ATTACK`, `CMSG_LEARN_PREVIEW_TALENTS_PET`, `CMSG_STABLE_PET`, `CMSG_STABLE_SWAP_PET`, `CMSG_UNSTABLE_PET` | **P2.5** (L19 Pets, Stables & Totems) |
| `game/Handlers/MiscHandler.cpp` | **9** | `CMSG_CONVERSATION_LINE_STARTED`, `CMSG_GET_REMAINING_GAME_TIME`, debug game-event toggles, misc queries | **P2.6** (L1/L12/L18 Remaining world/char/item/spell handlers) |
| `game/Handlers/ItemHandler.cpp` | **6** | `CMSG_READ_ITEM`, `CMSG_REMOVE_NEW_ITEM`, `CMSG_SOCKET_GEMS`, `CMSG_SPLIT_ITEM`, etc. | **P2.6** (L12 Item operations) |
| `game/Handlers/CharacterHandler.cpp` | **5** | `CMSG_GENERATE_RANDOM_CHARACTER_NAME`, `CMSG_REORDER_CHARACTERS`, `CMSG_CHAR_RACE_OR_FACTION_CHANGE`, `CMSG_ENUM_CHARACTERS_DELETED_BY_CLIENT`, etc. | **P2.6** (L28 Character/account services) |
| `game/Handlers/SpellHandler.cpp` | **4** | `CMSG_GET_MIRROR_IMAGE_DATA`, `CMSG_KEYBOUND_OVERRIDE`, `CMSG_MISSILE_TRAJECTORY_COLLISION`, `CMSG_UPDATE_MISSILE_TRAJECTORY` | **P2.6** (L3/L4 Spell/missile parity) |
| `game/Handlers/SkillHandler.cpp` | **3** | `CMSG_LEARN_PREVIEW_TALENTS`, `CMSG_REMOVE_GLYPH`, `CMSG_UNLEARN_SKILL` | **P2.6** (L18 Talents, glyphs & skills) |
| `game/Handlers/MovementHandler.cpp` | **3** | `CMSG_MOVE_CHANGE_TRANSPORT`, `CMSG_MOVE_DOUBLE_JUMP`, `CMSG_SUMMON_RESPONSE` | **P2.6** (L8 Movement/transport/summon) |
| `game/Handlers/SceneHandler.cpp` | **3** | `CMSG_SCENE_PLAYBACK_CANCELED`, `CMSG_SCENE_PLAYBACK_COMPLETE`, `CMSG_SCENE_TRIGGER_EVENT` | **P2.6** (L20 Scenes/scripts) |
| Remaining singletons (`BlackMarket`, `Token`, `InspectPvp`, `Group`, `Warden3`) | **5** | `CMSG_BLACK_MARKET_OPEN`, `CMSG_COMMERCE_TOKEN_GET_MARKET_PRICE`, `CMSG_INSPECT_PVP`, `CMSG_REQUEST_CROWD_CONTROL_SPELL`, `CMSG_WARDEN3_DATA` | **P2.6** / **P2.7** (L21 Warden & remaining services) |

## 3. Recommended Part-2 execution waves (ordered by playable impact and dependency)

1. **Wave P2.1 — Guilds, Guild Bank Item Operations & Petitions (L27, `42` client handlers):**
   - **P2.1a:** Complete Guild core lifecycle, roster, ranks, permissions, MOTD/info/notes, event log, and DB persistence (`GuildHandler.cpp` core).
   - **P2.1b:** Complete Guild/Arena charter petitions (`PetitionsHandler.cpp`: buy, list, signatures, offer, turn-in, rename, DB persistence).
   - **P2.1c:** Complete Guild Bank swap/merge/split/move item transactions (`GuildHandler.cpp` bank ops) with atomic InnoDB commit fences.
2. **Wave P2.2 — SmartAI Runtime & First-Party Content Scripts (L6, L7, L20):**
   - `smart_scripts` loader, core `SMART_EVENT_*`, `SMART_ACTION_*`, `SMART_TARGET_*` interpreter wired into canonical creature/gameobject/areatrigger ticks.
3. **Wave P2.3 — Battlegrounds, Arenas & Outdoor PvP (L16):**
   - `BattlegroundMgr`, queue/join/leave/status/scoreboard, `BattleGroundHandler.cpp`, Arena teams/rating.
4. **Wave P2.4 — Dungeon Finder / LFG (L27):**
   - `LFGMgr`, role checks, proposals, instance teleport, boot votes (`LFGHandler.cpp`).
5. **Wave P2.5 — Pets, Stables, Vehicles & Totems (L19):**
   - `PetHandler.cpp` (`10`) + stable handlers (`3`), pet action bar/autocast/AI/talents, totem slots.
6. **Wave P2.6 — Remaining World, Item, Character, Talent/Glyph, Spell/Aura & Economy Parity (L3, L4, L8, L12, L18, L24, L26):**
   - Remaining `32` L1 handlers (`ItemHandler`, `CharacterHandler`, `SkillHandler`, `SpellHandler`, `MovementHandler`, `MiscHandler`, `SceneHandler`), remaining spell crit/resist (`D-H3`), cross-session vendor stock (`D-H11`), broader `Player::SaveToDB` (`D-H8`), achievements/criteria (`L18`), and Warden (`L21`).

## 4. Non-Part-2 open trackers preserved alongside `#48`

- `#1340`: Action-specific paired C++/Rust capture for `UpdateVisibleGameobjectsOrSpellClicks` combined `SMSG_UPDATE_OBJECT` parity (C++ `worldserver` binary not currently built on host).
- `#99`: Wider future external module ecosystem beyond `#583` (additional guest languages, Component Model/WIT, hot-reload).
- `#65`: Closed (`3.4.3` reconciliation complete; all historical Part-1 owner issues closed; remaining Part-2 source-evidence items tracked here under L26/`#48`).
