# Track A packet evidence for client 3.4.3.54261

Reviewed on 2026-12-26 for Wave `P2.241` (`3.4.3` Track A), and extended on
2026-12-28 for the final `3.4.3.54261` live-QA wire-hold closure (`fix/final-54261-parity-polish`).
This note records the exact wire layouts established by inspecting the offline
initialized `.text` image of `WowClassic.exe` (`3.4.3.54261`, SHA-256
`e240f9d88445643d2545ac54b3c3874b2f86336bc8947256584ef07bb5fd66a7`, preferred
base `0x140000000`, `.text` RVA `0x1000`, same executable provenance as
[inspect-result-54261.md](inspect-result-54261.md) and
[auction-packets-54261.md](auction-packets-54261.md)). Neither the client
executable nor any memory dump is included in this repository.

## Shared 54261 primitive helpers

- Writers: `0x1402ca320` (`u8`), `0x1402ca3d0` (`u16`/opcode), `0x1402ca480`
  (`u32`), `0x1402ca530` (`u64`), `0x1402ca5e0` (`f32`), `0x1402cab90` (bytes),
  `0x1406f5d20` (`flush_bits`), `0x141550bf0` (packed 128-bit GUID), `0x14074b660`
  (`AddOnInfo` taint).
- Readers: `0x1402c9990` (`u8`), `0x1402c99e0` (`u16`), `0x1402c9a30` (`u32`),
  `0x1402c9a80` (`u64`), `0x1402c9ad0` (`f32`), `0x1402c9f90` (bytes),
  `0x1402c9fe0` (string), `0x141550b20` (packed 128-bit GUID).

## 1. Auction House browse, owner, bidder, and pending sales

All four legacy WotLK Auction House opcodes are active in `54261` (retail bucket
and commodity opcodes remain `0xBADD`):

- `CMSG_AUCTION_LIST_ITEMS` (`0x34CD`, `0x14075bda0` -> `0x140750000`):
  `auctioneer: PackedGuid`, `offset: u32`, `min_level: u8`, `max_level: u8`,
  `quality: i32`, `sort_count: u8`, `known_pets_len: u32`, `max_pet_level: i8`,
  `known_pets: [u8]`, bit header 1 (`has_addon: 1b`, `name_len: 8b`, `flush`),
  `name`, bit header 2 (`class_filters_len: 3b`, `only_usable: 1b`,
  `exact_match: 1b`, `flush`), optional `AddOnInfo`, class/subclass filter rows,
  `data_len: u32`, `data` sort pairs.
- `CMSG_AUCTION_LIST_OWNER_ITEMS` (`0x34CF`, `0x14075bde0`):
  `auctioneer: PackedGuid`, `offset: u32`, `has_addon: 1b` + `flush`, optional `AddOnInfo`.
- `CMSG_AUCTION_LIST_BIDDER_ITEMS` (`0x34D0`, `0x14075bca0` + `0x140758d20`):
  `auctioneer: PackedGuid`, `offset: u32`, `outbid_count: 7b` + `has_addon: 1b` + `flush`,
  optional `AddOnInfo`, `outbid_ids: [u32; outbid_count]`.
- `CMSG_AUCTION_LIST_PENDING_SALES` (`0x34D2`, `0x14075be70`): 0-byte body.
- `SMSG_AUCTION_LIST_ITEMS_RESULT` (`0x2863`, `0x1406b7f20` + `0x14070b070`):
  `items.len(): u32`, `total_count: u32`, `desired_delay: u32`, `only_usable: 1b`
  (MSB `shr al, 7`), `[AuctionItem]` (stride `0x198`, 2-byte vs 3-byte bit header
  controlled by `censor_bid_info`).
- `SMSG_AUCTION_LIST_OWNER_ITEMS_RESULT` (`0x287C`) and
  `SMSG_AUCTION_LIST_BIDDER_ITEMS_RESULT` (`0x287D`): both invoke `0x1406b7df0`
  (`items.len(): u32`, `total_count: u32`, `desired_delay: u32`, `[AuctionItem]`).
- `SMSG_AUCTION_LIST_PENDING_SALES_RESULT` (`0x26F5`, `0x1406b8170` + `0x14070c6e0`):
  `mails.len(): u32`, `total_num_records: u32`, `[MailListEntry]`.

## 2. Death Knight runes

All four `RuneData` (`0x140718f40`: `start: u8`, `count: u8`, `cooldowns_len: u32`,
`cooldowns: [u8]`) consumers in `54261` are wired:

- `SMSG_RESYNC_RUNES` (`0x2C5C`, `REALM`, `0x140749b3e`): `RuneData`.
- `SMSG_CONVERT_RUNE` (`0x2C5D`, `REALM`, `0x140749bad`): `RuneData`,
  `index: u32`, `rune_type: u32`.
- `SMSG_ADD_RUNE_POWER` (`0x26B8`, `INSTANCE`, `0x1406b55f0`): `added_runes_mask: u32`.
- `SMSG_RUNE_REGEN_DEBUG` (`0x25B6`, `REALM`, `0x1406c9830`): `count: u32`, `[i32]`.
- `UpdateObject` ActivePlayer `HasRuneState` (`0x14070df6f`) and `SMSG_SPELL_GO`
  `RemainingRunes` (`0x140719a37`) both call `0x140718f40`.

## 3. Party partial state, Arena teams, Hunter stables/pet talents, PvP, Warden3, Support tickets

- `SMSG_PARTY_MEMBER_PARTIAL_STATE` (`0x2758`, `REALM`, `0x1406c6560` -> `0x1407016c0`):
  22-bit header + `flush`, optional pet block (`0x140715e20`) **before**
  `member_guid: PackedGuid` (`0x140701a11`), `party_type: u8`, conditional fields.
- Arena Team CMSGs (`0x36A4`, `0x36B8`..`0x36BE`, `0x140764370..0x140764560`) and
  SMSGs (`0x2760` `0x1406b7520`/`0x1406f7a30`, `0x2761` `0x1406b73f0`,
  `0x2762` `0x1406b7260`, `0x2763` `0x1406b7140`, `0x2764` `0x1406b7570`,
  `0x2920` `0x140722e3a`).
- Hunter Stables & Pet Talents: `CMSG_STABLE_PET` (`0x3168`, `0x140760e10`),
  `CMSG_UNSTABLE_PET` (`0x3169`, `0x140761490`), `CMSG_STABLE_SWAP_PET`
  (`0x316A`, `0x140761020`), `CMSG_PET_LEARN_TALENT` (`0x3554`, `0x14075e4e0`),
  `CMSG_LEARN_PREVIEW_TALENTS_PET` (`0x3555`, `0x14075e530`), and
  `SMSG_PET_STABLE_RESULT` (`0x2593`, `0x140729625`: `result: u8`).
- Inspect PvP (`0x36A3` `0x140767520` / `0x2722` `0x1406c25d0`), Arena CC spell
  (`0x352A` `0x14075fdf0` / `0x2632` `0x1406b6fc0`), and `SMSG_PVP_MATCH_START`
  (`0x2953`, `0x140726639`).
- Support Tickets: `CMSG_SUPPORT_TICKET_SUBMIT_BUG` (`0x3648`, `0x140769a20`) and
  `CMSG_SUPPORT_TICKET_SUBMIT_SUGGESTION` (`0x3649`, `0x140769b60`) share
  `SupportTicketHeader` + 10-bit `message`.
- Warden3: `CMSG_WARDEN3_DATA` (`0x35ED`, `0x14076a220`: `warden_token: u32`,
  `size: u32`, `[u8; size]`), `SMSG_WARDEN3_DATA` (`0x2577`, `0x14072842e`),
  `SMSG_WARDEN3_ENABLED` (`0x2822`, `0x140733932`), and `SMSG_WARDEN3_DISABLED`
  (`0x2823`). Blizzard-signed x64 Warden3 client modules cannot be forged
  server-side; RustyCore keeps a fail-safe `WardenBoundaryStateLikeCpp` contract.
- Unmapped `0xBADD` guards: `send_represented_capture_point_removed_like_cpp` now
  suppresses `ServerOpcodes::UpdateCapturePoint` (`0xBADD`), and
  `SMSG_CHAT_IGNORED_ACCOUNT_MUTED` (`0x2BAC`) maps to the default case in the
  `0x2BAC..0x2BCB` chat table (`SMSG_PRINT_NOTIFICATION = 0x25CA` remains the live
  muted-chat wire notification).

## 4. Follow-up `3.4.3.54261` wire departures (2026-12-28 closure, live-verified)

All five families below were verified directly in the same initialized
`WowClassic.exe` (`3.4.3.54261`, base `0x140000000`) `.text` image and confirmed
live against Windows x64 `WowClassic.exe` in
[final-54261-holds-and-ui-qa-2026-12-28.md](../architecture/captures/final-54261-holds-and-ui-qa-2026-12-28.md):

### 4.1 Guild Ranks (`0x29C9`) & `CMSG_GUILD_SET_RANK_PERMISSIONS` (`0x3067`)

- `SMSG_GUILD_ROSTER` (`0x29BB`, `0x1406c1b70` + `GuildRosterMemberData`
  `0x1406feeb0`) matches RustyCore's `#2074` layout byte-for-byte (no Retail
  `DungeonScoreSummary`).
- `SMSG_GUILD_RANKS` (`0x29C9`, `0x14073b667..0x14073b82d`) loops **`6` guild bank
  tabs** (`0x14073b759`: `mov r14d, 0x6`), NOT TrinityCore/Retail's
  `GUILD_BANK_MAX_TABS = 8`. `GetGuildBankTabPermissions` (`0x141c23c69`:
  `cmp r9d, 0x6`) and `GetNumGuildBankTransactions` (`0x141bc9eaf`:
  `cmp eax, 0x7`, i.e., 6 item tabs `0..5` + money log tab `6`) enforce the same
  6-tab wire contract. Sending 8 tabs shifted Rank 0's `rank_name_len`
  (`0x14073b7b6`) into `tab_flags[6]` and dropped Rank 1 from the client rank
  table (`0x143238574`), causing `GetGuildRosterInfo(2)` (`0x141c1a2a9` ->
  `LookupRankOrderByRankId` `0x141c23e50`) to return `nil`.
- `CMSG_GUILD_SET_RANK_PERMISSIONS` (`0x3067`, `0x14075b5b0..0x14075b6a3`):
  `rank_id: u32` (not `u8`), `rank_order: i32`, `flags: u32`,
  `withdraw_gold_limit: u32`, **`6`** `(tab_flags: u32, tab_withdraw_item_limit: u32)`
  pairs (`0x14075b60a`: `mov esi, 0x6`), **`old_flags: u32` BEFORE** 7-bit
  `rank_name_len` + `flush` + `rank_name` (`0x14075b635` before `0x14075b665`).
- RustyCore sets `GUILD_BANK_MAX_TABS_WIRE = 6` on the wire (keeping internal
  `wow_social::guild::GUILD_BANK_MAX_TABS = 8` for DB/storage compatibility) and
  accepts tab `6` as the money-log alias alongside `8` and `100`.

### 4.2 Battlegrounds & Arena Queueing (`0x2927`, `0x3520..0x3522`, `0x2923`)

- Neither `SMSG_PVP_OPTIONS_ENABLED` (`0x2938`, callback `0x1402112e0` is
  `ret 0x0`) nor `SMSG_REQUEST_PVP_REWARDS_RESPONSE` (`0x2939`, callback
  `0x1419b45d0` only caches 4 reward structs) gates `JoinBattlefield(0)`.
- `SMSG_BATTLEFIELD_LIST` (`0x2927`, `0x140724ca4..0x140724e24`, handler
  `0x1419b3070..0x1419b31dd`): reads **two `i32`s** between `battlemaster_guid`
  and `min_level`:
  1. `battlemaster_guid: PackedGuid` (`0x140724cd6`)
  2. **`battlemaster_param: i32`** (`0x140724ceb`, `this+0x30`; echoed back in
     `CMSG_BATTLEMASTER_JOIN` for NPC queues)
  3. **`battlemaster_list_id: i32`** (`0x140724d0a`, `this+0x38`)
  4. `min_level: u8`, `max_level: u8`, `battlefields: [i32]`, and 1 bit byte
     (`bit7 = pvp_anywhere`, `bit6 = has_random_win_today`).
  Omitting `battlemaster_param` shifted `min_level`/`max_level` into
  `battlemaster_list_id` (`0x500a = 20490`), making `JoinBattlefield(0)` return
  early on a missing `BattlemasterList.db2` lookup (`0x1419a5bfa..0x1419a61e6`).
- `CMSG_BATTLEMASTER_JOIN` (`0x3520`, `0x14075c760..0x14075c826`): single
  `queue_id: u64` (no leading `u32` count), `roles: u8`, `blacklist_map: [i32; 2]`,
  `battlemaster_guid: PackedGuid`, `battlemaster_param: i32`, `instance_id: i32`,
  `join_as_group: 1b` + `flush`.
- `CMSG_BATTLEMASTER_JOIN_ARENA` (`0x3521`, `0x14075c830..0x14075c87d`):
  `battlemaster_guid: PackedGuid`, `team_size_index: u8`, `roles: u8`.
- `CMSG_BATTLEMASTER_JOIN_SKIRMISH` (`0x3522`, `0x14075c880..0x14075c939`):
  `battlemaster_guid: PackedGuid`, `roles: u8`, `bracket: u8` (`0`-based),
  `join_as_group: 1b` (bit 7), `is_requeue: 1b` (bit 6) + `flush`.
- `SMSG_BATTLEFIELD_STATUS_ACTIVE` (`0x2923`, `0x140724942..0x14072496e`,
  handler `0x1419b3760`): 3 trailing bits in one byte with `arena_faction` on
  **bit 6** (`[rbx+0x7d]`, `0x1419b3797`), not bit 7.

### 4.3 Hunter Classic Stable (`ActivePlayerData::PetStable` / `StableInfo`)

- No `SMSG_PET_STABLE_LIST` opcode exists in `3.4.3.54261`: `CGPetStable::Initialize`
  (`0x141a3e090..0x141a3e34b`) registers only `SMSG_PET_STABLE_RESULT` (`0x2593`)
  plus 4 `UpdateField` observers (`StableInfo::Pets`, `StableInfo::StableMaster`,
  `ActivePlayerData::NumStableSlots`). Setting a non-empty `StableMaster` opens
  `InteractionManager(0x16)` (`0x141a3d950` -> `0x141a54d20`), firing
  `PET_STABLE_SHOW` (`0x141179df0`) and `PLAYER_INTERACTION_MANAGER_FRAME_SHOW(22)`
  (`0x14117a3b0`). `CMSG_BUY_STABLE_SLOT` (`0x316B`, `0x14075cb20`) carries
  `stable_master: PackedGuid`.
- **`ActivePlayerData::ReadUpdate` (`0x14250c58a..0x14250c5ae`):** reads 1 full
  byte (`shr dl, 7`) for `PetStable.has_value()`, requiring `flush_bits()`
  immediately after writing the 1-bit flag before byte-aligned
  `ResearchHistory::ReadUpdate` (`0x142519850`) / `StableInfo::ReadUpdate`
  (`0x142519b90`).
- **`StablePetInfo` (`ReadCreate` `0x142506eb9..0x142506f9d`, `ReadUpdate`
  `0x142519de1..0x142519ed8`):** omits Retail `PetSlot: u32` and includes
  `PetLoyalty: u8` (`0` in WotLK). `ReadCreate` order: `PetNumber: u32` (must be
  non-zero), `CreatureID: u32`, `DisplayID: u32`, `ExperienceLevel: u32`,
  `PetFlags: u8`, `PetLoyalty: u8`, `Name.len: u8` (`<= 127`) + `Name`.
  `ReadUpdate` 8-bit mask order: `0x02` `PetNumber`, `0x04` `CreatureID`,
  `0x08` `DisplayID`, `0x10` `ExperienceLevel`, `0x40` `PetFlags`,
  `0x80` `PetLoyalty`, then `0x20` `Name` last.
- **Dynamic update-field mask (`size > 32`):** `StableInfo::ReadUpdate`
  (`0x142519c4a..0x142519ca1`) reads 32-bit mask blocks via bit-packed reads
  whenever bit-packing is unfinished (`has_unfinished_bit_pack()`) rather than
  flushing to byte-aligned `write_uint32`.

### 4.4 Group Loot (`SMSG_START_LOOT_ROLL 0x261D` & WotLK `LootMethod`)

- `SMSG_START_LOOT_ROLL` (`0x261D`, `0x1406cb9b0`): reads
  `LootRollIneligibleReason` as **`[u32; 3]`** (`0x1406cbad1`, `0x1406cbae9`,
  `0x1406cbb01`: Need/Greed/Disenchant — no Retail 4th Transmog slot) before
  `Method`, `DungeonEncounterID`, and `LootItemData`. (`CMSG_LOOT_ROLL 0x3214`,
  `SMSG_LOOT_ROLL 0x261E`, `SMSG_LOOT_ROLLS_COMPLETE 0x2620`,
  `SMSG_LOOT_ALL_PASSED 0x2621`, `SMSG_LOOT_ROLL_WON 0x2622`, and
  `CMSG_SET_LOOT_METHOD 0x364B` all match byte-for-byte.)
- `WowClassic.exe 3.4.3.54261` only defines WotLK `LootMethod` `0..=4`
  (`freeforall`, `roundrobin`, `master`, `group`, `needbeforegreed`); Retail
  `PERSONAL_LOOT (5)` has no client string (`GetLootMethod() == "ERROR!"`).

### 4.5 Auction House `BrowseName` DB2 Catalog (`ItemSearchName.db2` vs `ItemSparse.db2`)

- In `3.4.3.54261`, `ItemSearchName.db2` contains only `25,914` equippable/transmog
  rows and omits trade goods and consumables (e.g. `Linen Cloth 2589`,
  `Copper Ore 2770`, `Hearthstone 6948`). All `44,866` item display names and
  browse metadata (`Display` field `5`, `AllowableRace` field `0`,
  `RequiredAbility` field `17`, `RequiredLevel` field `72`) live in
  `ItemSparse.db2`, which `resolve_item_browse_meta_like_cpp` now uses as its
  fallback catalog.
