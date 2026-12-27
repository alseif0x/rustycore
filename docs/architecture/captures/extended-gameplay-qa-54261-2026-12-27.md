# Extended Live Real-Client Gameplay QA & Cold-Restart Durability (`3.4.3.54261`)

- **Date:** 2026-12-27
- **Target client build:** Windows x64 `WowClassic.exe` `3.4.3.54261` (key-adjusted QA executable, isolated netns on remote GPU host; no live services or live schemas touched)
- **Server build:** RustyCore `3.4.3` debug `bnet-server` + `world-server` (with PR #2063 `CONNECTION_TYPE_REALM` routing and `#1340` combined visibility refresh + `pathProgress = 0xFFFF` parity) on `aarch64` (`4 vCPU / 23 GiB`) against `qa_*` MariaDB sandbox
- **Total captured packets across post-fix sessions:** `3,810` packets (`1,190` in session 1 + `2,620` in cold-restarted session 2)
- **Client update errors (`CMSG_OBJECT_UPDATE_FAILED`):** `0`
- **Runtime `ERROR` logs in `world-server`:** `0` (only pre-existing startup static DB warnings for out-of-range `areatrigger_template_actions` / `areatrigger_create_properties` rows from `qa_world`)

## 1. Live Gameplay Coverage Matrix

| Area | Character / Location | Live Client Action | Wire & Visual Verification | Result |
|---|---|---|---|---|
| **Quest Turn-in & `#1340` Visibility Refresh** | `Realqac` (Blood Elf Mage 80, Borean Tundra `map=571`) | Interacted with `Mobu` (`25475`), turned in quest `11644` (`Super Strong Metal Plates!`) | `QuestGiverQuestListMessage (0x2A9A, conn=0)` -> `QuestGiverQuestComplete (0x2A83, conn=0)` -> single combined `UpdateObject (0x27CB, conn=1, num_updates=10, len=275)` matching C++ `#1822` byte-for-byte | **PASS** |
| **Quest Accept & Quest Log / POI** | `Realqac` at `Mobu` | Accepted follow-up quest `11643` (`Mobu's Pneumatic Tank Transjigamarig`) | `QuestGiverQuestDetails (0x2A92, conn=0)` -> `UpdateObject`, `QuestGiverStatusMultiple`, `QuestPoiQueryResponse`, `QuestCompletionNpcResponse`; visible in Quest Log (`1/25`) and Objectives tracker; Mobu indicator switched to silver `?` | **PASS** |
| **Class Spells & Self Auras** | `Realqac` (Mage 80) | Cast `Frost Armor` (`168`) | `SpellPrepare (0x2C35)` -> `SpellStart (0x2C37)` -> `SpellGo (0x2C36)` -> `AuraUpdate (0x2C1F)`; `Frost Armor (30 m)` icon rendered top-right | **PASS** |
| **Talents** | `Realqac` (Mage 80) | Learned `Arcane Subtlety (1/2)` (`talentId=74`) | `UpdateTalentData (0x25D7)` + `UpdateObject`; Talent UI updated to `Arcane Talents: 1`, `Unspent Talent Points: 70` | **PASS** |
| **Ranged Spell Combat, DoT & Creature Aggro** | `Realqac` vs `Sand Turtle` (`25482`) | Cast `Fireball` (`133`) twice | `SpellPrepare` -> `SpellStart` -> `SpellGo` -> `SpellNonMeleeDamageLog (0x2C2F)` -> `AttackStart (0x293D)` -> `SpellPeriodicAuraLog (0x2C18)`; `Sand Turtle` aggroed, chased into melee, and blocked `/logout` while in combat | **PASS** |
| **Cold `world-server` Restart Durability** | `Realqac` (`guid=22`) | Cold-stopped `world-server`, verified `qa_characters`, started fresh `world-server`, re-entered `Realqac`, executed clean `/logout` | Pre-restart & post-restart `qa_characters` retained `character_queststatus_rewarded (11644)`, `character_queststatus (11643, status=3)`, `character_talent (talentId=74)`, `character_aura (spell=168)`; reconnect sent `UpdateTalentData` + `AuraUpdate`; clean `/logout` committed atomic 225-statement `Player::SaveToDB` transaction | **PASS** |
| **Auction House** | `Trackadk` (Human DK 80, Stormwind Trade District `map=0`) | Interacted with `Auctioneer Fitch` (`8719`) | `AuctionHelloResponse (0x26EE, conn=0)` -> `AuctionListBidderItemsResult (0x287D)` + `AuctionListOwnerItemsResult (0x287C)` + `AuctionListPendingSalesResult (0x26F5)`; full `Browse Auctions` UI opened cleanly (`500g`, all tabs/categories) | **PASS** |
| **PvP / Battleground & Arena UI** | `Trackadk` (Stormwind) & `Trackahunt` (Goldshire) | Opened PvP (`H`), inspected Arena teams, switched to `Battlegrounds` tab | `ArenaTeamRoster (0x2760)`, `QueryArenaTeamResponse (0x2920)`, `ArenaTeamStats (0x2764)`, `RatedPvpInfo (0x2931)`, `BattlefieldList (0x2927)` populated `Random Battleground`, `Eye of the Storm`, `Strand of the Ancients`; see Section 2 note on `Join Battle` click | **PARTIAL (UI + list PASS; queue follow-up noted)** |
| **Hunter Pet Summon** | `Trackahunt` (Human Hunter 80, Goldshire `map=0`) | Cast `/cast Call Pet` (`883`) | `SpellPrepare` -> `SpellStart` -> `SpellGo` -> `PetSpellsMessage (0x2C22)` -> `QueryPetNameResponse (0x2919)` (`TrackWolf` summoned live) | **PASS** |
| **Dungeon / Instance Entry & Return (`L17`)** | `Lfgheal` (Human Paladin 80, Stormwind `map=0` <-> Stockade `map=34`) | Walked into Stormwind Stockade portal (`AreaTrigger 101`), verified inside `map=34`, walked back out (`AreaTrigger 503`) | Entry: `CMSG_AREA_TRIGGER (101)` -> `TransferPending (0x25CD)` -> `NewWorld (0x2594)` -> `ResumeToken` + `InstanceInfo (0x2634)` -> rendered inside `Stormwind Stockade` (`map=34`, `zone=717`, `59.9 FPS`). Exit: `CMSG_AREA_TRIGGER (503)` -> `TransferPending` -> `NewWorld (map=0)` -> returned cleanly to Stormwind (`zone=1519`) | **PASS** |
| **Stable Master Gossip (`BroadcastText` DB2 Query)** | `Trackahunt` at Stable Master `Erma` (`6749`) | Interacted with `Erma` | Server sent `GossipMessage (0x2A98, conn=0, len=339)` with 4 stable/pet options and `BroadcastTextID = 30361`; client sent `CMSG_DB_QUERY_BULK(table=0x021826BB, id=30361)` (`BroadcastText`); server returned `Invalid(3)` (`no typed DB2 storage serializer`), causing client to immediately close the gossip window; see Section 2 | **LIVE FINDING** |

## 2. Live-Client Findings Recorded for Follow-Up

1. **`DB2_HASH_BROADCAST_TEXT` (`0x021826BB`) in `CMSG_DB_QUERY_BULK`:**
   - When an NPC sends `SMSG_GOSSIP_MESSAGE` referencing a `BroadcastTextID` absent from the client's static DB2 cache (e.g. Stable Master `Erma` `entry=6749` -> `broadcast_text_id=30361`), `WowClassic.exe` (`3.4.3.54261`) queries `CMSG_DB_QUERY_BULK(table=0x021826BB, record=30361)`.
   - `wow_world_lifecycle::data_service_handlers` currently returns `Invalid(3)` (`no typed DB2 storage serializer`), and the client immediately responds with `CMSG_CLOSE_INTERACTION` instead of opening the gossip frame.
   - Adding a typed `BroadcastText` DB2 serializer backed by `hotfixes.broadcast_text` (matching C++ `BroadcastTextMeta`) will unblock all `BroadcastText`-backed gossip menus including Stable Masters.
2. **`BattlefieldList` (`0x2927`) / `Join Battle` interaction:**
   - Opening the `Battlegrounds` tab triggered `BattlefieldList` (`0x2927`, `conn=0`, `len=15`), rendering `Random Battleground`, `Eye of the Storm`, and `Strand of the Ancients`. Clicking `Join Battle` did not emit `CMSG_BATTLEMASTER_JOIN` from the remote UI session; a dedicated paired C++ vs Rust `SMSG_BATTLEFIELD_LIST` bit-field check should verify the trailing flags byte (`0x80`) against C++ `3.4.3.54261`.

## 3. Sandbox Isolation & Cleanup Verification

- All temporary QA processes (`WowClassic.exe`, `gamescope`, `gamescopereaper`, `slirp4netns`, `socat`, local QA `bnet-server`, QA `world-server`, SSH reverse tunnel) and temporary directories (`/tmp/rc-1340-*`, remote `forward/qa-*`) were stopped and deleted after capture.
- `qa_characters` rows for `Realqac` (`guid=22`, including customizations and inventory) and `Lfgheal` (`guid=15`) plus `qa_auth.realmlist` (`127.0.0.1:16885`) were restored to their pre-QA baselines.
- Live services (`1119`/`8081`/`8085`/`8086`) and live schemas (`auth`/`characters`/`world`/`hotfixes`) remained completely untouched throughout.
