# Endgame, Multiplayer & Real-Client Parity QA (`3.4.3.54261`)

- **Date:** 2026-12-27
- **Target client build:** Windows x64 `WowClassic.exe` `3.4.3.54261` (key-adjusted QA executable, isolated netns on remote GPU host; no live services or live schemas touched)
- **Server build:** RustyCore `3.4.3` `--release` `bnet-server` + `world-server` on `aarch64` (`4 vCPU / 23 GiB`) against `qa_*` MariaDB sandbox
- **Pre-fix capture:** `6,605` packets, `0` `CMSG_OBJECT_UPDATE_FAILED`
- **Post-fix capture:** `8,337` packets, `0` `CMSG_OBJECT_UPDATE_FAILED`, `73,035` `BroadcastText` hotfix rows + `146,070` `ruRU`/`esES` locale rows loaded in `1.2s` (`916 MiB` RSS steady state)
- **Branch / PR scope:** `fix/endgame-live-qa-54261`

## 1. Live Coverage Matrix (Pre-Fix & Post-Fix Re-Verification)

| Area | Character / Location | Live Client / Bot Action | Wire & Visual Verification | Result |
|---|---|---|---|---|
| **2-Player Live Multiplayer & Chat** | `Trackadk` (real client) + `Lfgmage` (bot) in Stormwind (`map=0`) | Observed `Lfgmage <RustyCore QA>` 3 yd away; `/s`, `/w`, `/g`, `/invite Lfgmage` | `Lfgmage` rendered at 60 FPS with `<RustyCore QA>` guild tag; `SMSG_CHAT` (`type=1/7/4`) delivered across sessions; `[Lfgmage] has come online.` delivered via `SMSG_GUILD_EVENT_PRESENCE_CHANGE (0x29F0, conn=0)` | **PASS** |
| **Guild Login State & Guild Roster (`0x29BB`)** | `Trackadk` + `Lfgmage` (`RustyCore QA`) | Checked `IsInGuild()`, `GetGuildInfo("player")`, Social -> Guild tab (`O`), `GetGuildRosterInfo` | Pre-fix: `UnitData::GuildGUID` hardcoded empty (`IsInGuild() == false`); initial post-fix revealed 12-byte/member shift in `GuildRosterMemberData` (retail `DungeonScoreSummary` absent in `3.4.3.54261`). Post-fix: `IsInGuild() == true`, `2 Guild Members (2 Online)`, `Trackadk \| Dalaran \| 80 \| Death Knight`, exact `MOTD` and `InfoText` | **FIXED & PASS** |
| **Dalaran Guild Vault** | `Trackadk` in Dalaran Merchant's Bank (`map=571`, GO `57532`) | Right-clicked Guild Vault | `CMSG_GUILD_BANK_QUERY_TAB (0x34C2)` -> `SMSG_GUILD_BANK_QUERY_RESULTS (0x29DF)`; opened `QA Vault (Full Access)` with `100g 0s 0c` balance and unlimited withdrawals | **PASS** |
| **Dalaran Mailbox & Mail Send** | `Trackadk` in Dalaran (`map=571`, GO `56975`) | Opened Mailbox, viewed 3 Auction House mails, sent mail | `MailListResult` rendered 3 AH mails; `CMSG_SEND_MAIL (0x35FB)` round-tripped cleanly via `MailCommandResult` | **PASS** |
| **Dungeon Entry, Fall Death, Spirit Release & Combat** | `Trackadk` in Utgarde Keep (`map=574`) & Howling Fjord graveyard | Entered `map=574`, died, clicked `Release Spirit`, revived, re-entered and engaged `Frenzied Geist` | `CMSG_REPOP_REQUEST` cleanly teleported to Wyrmskull Village graveyard; combat produced `AttackerStateUpdate (0x2952)` and DK Runic Power feedback at 60 FPS, `0` `CMSG_OBJECT_UPDATE_FAILED` | **PASS** |
| **Endgame WotLK Raids (`.gm on`)** | `Trackadk` in Icecrown Citadel (`map=631`) & Naxxramas (`map=533`) | Executed `.gm on`, `.go xyz -45 2213 28 631`, `.go xyz -385 2211 42 631`, `.go xyz 3005.7 -3454.1 297.1 533` | Pre-fix: `.gm on` only set `PLAYER_FLAGS_GM` without `PLAYER_EXTRA_GM_ON`, rejecting raid entry with `TRANSFER_ABORT_NEED_GROUP (14)`. Post-fix: entered Light's Hammer (`631`), The Spire / Lord Marrowgar (`631`), and Naxxramas (`533`) via `NewWorld (0x2594)` at 60 FPS, `0` `TransferAborted`, `0` `CMSG_OBJECT_UPDATE_FAILED` | **FIXED & PASS** |
| **Dungeon Finder (`LFG` Level 80 Normal `258`)** | `Trackadk` + 5-bot parallel LFG run | Queued Random Lich King Normal (`LFDQueueFrame_SetType(258)`) and clicked `Find Group` | `CMSG_DF_JOIN (0x360B)` -> `SMSG_LFG_JOIN_RESULT (0x2A1C, conn=0, result=0)`; UI switched to `Leave Queue` with green LFG minimap eye; 5 parallel bots all received `result=0` on `REALM` | **PASS** |
| **Stable Master Gossip (`BroadcastText 30361`)** | `Trackahunt` (Hunter 80) at `Erma <Stable Master>` (`entry=6749`, Goldshire) | Right-clicked `Erma` | Pre-fix: `CMSG_DB_QUERY_BULK (0x021826BB, 30361)` returned `Invalid(3)` and client closed gossip immediately. Post-fix: `SMSG_DB_REPLY (0x290E, len=188, Valid(1))` delivered `BroadcastText 30361`; gossip frame stayed open showing *"Greetings, hunter. I can assist you in recovering lost companions."* (`$c` expanded) and 4 stable options | **FIXED & PASS** |
| **`.server info` Uptime** | `Trackadk` | Executed `.server info` | Pre-fix: `WorldOpsState::default()` left `start_time_unix_secs = 0` (`20814` days). Post-fix: displayed real elapsed uptime (`Server uptime: 5:24`) | **FIXED & PASS** |
| **Bank Deposit / Relog / Withdraw Durability** | `wow-test-bot --bank-smoke` (`TESTBOT3@bot.local`) | Automated deposit -> relog -> withdraw -> DB persistence check | Pre-fix: bot did not poll `CONNECTION_TYPE_REALM` responses after PR #2063. Post-fix: `EXIT=0` with verified `qa_characters` item persistence | **FIXED & PASS** |

## 2. Fixes Shipped in `fix/endgame-live-qa-54261`

1. **Hotfix `BroadcastText` (`DB2_HASH_BROADCAST_TEXT = 0x021826BB`) load & `CMSG_DB_QUERY_BULK` serializer:**
   - Added `BroadcastTextHotfixPersistencePortLikeCpp` (`wow-persistence`), `SEL_BROADCAST_TEXT` / `SEL_BROADCAST_TEXT_LOCALE` (`wow-database`), startup loader (`world-static-data`, overlaying `hotfixes.broadcast_text` + sibling-directory locale rows matching C++ `availableDbcLocales`), C++ `BroadcastTextMeta` wire record writer (`wow-data`), and `CMSG_DB_QUERY_BULK` handler (`wow-world-lifecycle`).
2. **Guild `UnitData::GuildGUID`, `PLAYER_FLAGS_GUILD_LEVEL_ENABLED`, and `Guild::SendLoginInfo`:**
   - Wired `UnitData::GuildGUID` (`parent bit 96`, `bit 107`) into `wow-entities`, `PlayerCreateData::write_create` (`wow-packet`), `entity_update_bridge` (`wow-world-core`), `apply_player_in_guild_with_realm_like_cpp` (`wow-world-social`), and login/worldport `CreateObject2` + `Guild::SendLoginInfo` (`GuildEventMotd`, `GuildRanks`, `GuildEventPresenceChange`, `GuildMemberDailyReset` on `REALM`) in `wow-world-character`.
3. **WotLK Classic `3.4.3.54261` `SMSG_GUILD_ROSTER (0x29BB)` wire parity:**
   - Documented intentional wire-parity departure from `woltk-trinity-legacy` `GuildPackets.cpp:191`: `WowClassic.exe 3.4.3.54261` does not read the retail 12-byte `DungeonScoreSummary` inside `GuildRosterMemberData` (confirmed byte-for-byte via live `InfoText` 44-byte shift across 2 members, resolved cleanly on live re-test), and packed `GuildRoster::create_date` as `WowTime` (`Guild.cpp:1310`).
4. **`.server info` elapsed uptime:**
   - Initialized `WorldOpsState::default().start_time_unix_secs` from current Unix epoch time instead of `0` (`wow-world-core`).
5. **`.gm on` / `.gm off` C++ `Player::SetGameMaster` parity:**
   - Updated `handle_gm_mode` (`wow-world-application`) to call `player.set_game_master_like_cpp(target)` alongside `PLAYER_FLAGS_GM_LIKE_CPP`, unblocking GM raid entry checks (`Map::PlayerCannotEnter`).
6. **`wow-test-bot` dual-socket `CONNECTION_TYPE_REALM` polling:**
   - Added non-cancelling `read_encrypted_packet_if_ready` polling across both `realm_connection` and `stream` so `bank-smoke` and LFG bot flows consume `REALM`-routed responses cleanly.

## 3. Follow-Up Observations Recorded During Live QA

1. **`SMSG_GUILD_RANKS (0x29C9)` rank names & secondary-rank roster row on `3.4.3.54261`:**
   - After fixing `GuildRosterMemberData`, `GetNumGuildMembers()` reported `(2, 2)`, `Trackadk` (`RankID=0`), `MOTD`, and `InfoText` populated cleanly, while `GuildControlGetRankName(1..2)` returned empty strings and `GetGuildRosterInfo(2)` (`Lfgmage`, `RankID=1`) returned `nil`. Follow-up should pair-capture `SMSG_GUILD_RANKS (0x29C9)` against a real `3.4.3.54261` client (checking `GUILD_BANK_MAX_TABS` / rank layout).
2. **`CMSG_REQUEST_STABLED_PETS (0x3491)` `ActivePlayerData::PetStable` update:**
   - Clicking *"I'd like to stable my pet here."* on `Erma` emitted `SMSG_NPC_INTERACTION_OPEN_RESULT (0x288A)` -> `CMSG_REQUEST_STABLED_PETS (0x3491)`. `handle_request_stabled_pets` hydrated `PetStable` in memory without publishing `UF::ActivePlayerData::PetStable.StableMaster` (`Player::SetStableMaster`, `Player.cpp:27731-27739`). Follow-up should wire the `ActivePlayerData::PetStable` dynamic update field.
3. **`qa_characters` LFG 5-bot seed alignment:**
   - In `qa_characters`, `Lfgtank (guid=14)` and `Lfghunt (guid=18)` are level 3 Horde characters while `Lfgheal (15)`, `Lfgmage (16)`, and `Lfglock (17)` are level 80 Alliance; matching a full 5-player proposal in `qa_characters` requires aligned level/faction fixtures.

## 4. Sandbox Isolation & Cleanup Verification

- All temporary remote QA processes (`WowClassic.exe`, `gamescope-wl`, `slirp4netns`, `socat`), remote files (`/tmp/rc-endgame-*`, `forward/qa-*`), local SSH reverse tunnel, bot daemon, QA `bnet-server`/`world-server`, and local `/tmp/rc-*` scratch files were stopped and removed.
- `qa_auth.realmlist` (`127.0.0.1:16885`), `qa_auth.account_access` (`AccountID=9 -> SecurityLevel=0`), and `qa_characters` (temporary guild `9901` deleted, `guid=16/23` restored from pre-QA baseline) were verified restored.
- Live services (`1119`/`8081`/`8085`/`8086`) and live schemas (`auth`/`characters`/`world`/`hotfixes`) remained untouched throughout.
