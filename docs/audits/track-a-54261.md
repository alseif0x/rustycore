# Track A packet evidence for client 3.4.3.54261

Reviewed on 2026-12-26 for Wave `P2.241` (`3.4.3` Track A). This note records the
exact wire layouts established by inspecting the offline initialized `.text` image
of `WowClassic.exe` (`3.4.3.54261`, SHA-256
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
