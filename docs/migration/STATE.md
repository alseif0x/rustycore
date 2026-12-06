# RustyCore — Current State (single source of truth)

**Date:** 2026-12-06 · **Branch:** `3.4.3` @ `23c1db459` · **Target:** WotLK Classic `3.4.3.54261` (reference `/home/server/woltk-trinity-legacy` @ `a5f8da2eb`).

This page records what is integrated and verified on `3.4.3`, and what remains open. Detailed per-PR command logs, manifests, and timing diaries live on GitHub PRs/issues and Git history rather than here.

## Integrated milestones and verified evidence

| Area / Issue | Status | Integration SHA / PR | Evidence and scope boundary |
| --- | --- | --- | --- |
| Dev speed & persistent QA sandbox | Integrated | `23c1db459` ([#1532](https://github.com/alseif0x/rustycore/pull/1532)) | Default `CARGO_BUILD_JOBS=2`, persistent loopback `qa_*` MariaDB sandbox (`tools/qa/reset_qa_sandbox.sh`), streamlined `AGENTS.md`. |
| `CMSG_QUERY_PLAYER_NAMES` parity (#486) | Closed | `7f8bc2243` ([#1531](https://github.com/alseif0x/rustycore/pull/1531)) | C++ `QueryHandler.cpp:36-55` / `QueryPackets.cpp:167-271` parity: `PlayerRegistry` connected overlay, `native_sex`, `CONFIG_DECLINED_NAMES_USED`, unconditional `IsDeleted`, 50-GUID cap. Paired 54261 Rust vs C++ capture ([486-paired-query-player-names-54261.tsv](../architecture/captures/486-paired-query-player-names-54261.tsv)): entries 0–2 byte-identical; missing entry 3 intentionally sends `Result=1, HasData=0` (`QueryPackets.h:148`). Admin undelete/barber cache invalidation stays with those future features. |
| Periodic save under load & warning cleanup (#47) | Save slice integrated; #47 open for Part-1 exit | `bf026d625` ([#1530](https://github.com/alseif0x/rustycore/pull/1530)) | Restored C++ first-save randomization (`[interval/2, interval*3/2]`, `Player.cpp:17628-17630`). Verified via 15-table cross-process MariaDB load test (8 parallel sessions, rollback isolation), 4-client live `SIGKILL` + restart + relogin (`0.0000` coord error across 4 GUIDs, zero abandoned ticks/queue rejections), and workspace warning audit (`362 → 155`). `#47` remains open only for the Part-1 playable exit gate. |
| Movement & instance stability (#46) | Closed | `326eb8377` ([#1528](https://github.com/alseif0x/rustycore/pull/1528), [#1529](https://github.com/alseif0x/rustycore/pull/1529)) | 2h 2-client instance soak (31 group cycles, zero restarts/queue drops) and 2h 4-client Northshire movement + relogin soak (20 rounds, 1,920 ordered peer deliveries, zero queue rejections). Paired C++ movement capture ([46-paired-movement-54261.tsv](../architecture/captures/46-paired-movement-54261.tsv)): all non-clock payload bytes matched. |
| Loot-money durability & criterion 4093 (#1339, #1341) | Closed | `7b5fd7118` ([#1525](https://github.com/alseif0x/rustycore/pull/1525)–[#1527](https://github.com/alseif0x/rustycore/pull/1527)) | Durable shared/stored-item loot-money receipts, quarantine/recovery across restarts, per-recipient money-gain bonus, and achievement criterion `4093` / thresholds `1176–1181` persistence and login restoration ([46-qa-54261-2026-11-22.md](../architecture/captures/46-qa-54261-2026-11-22.md)). |
| Creature relocation, observer combat & phasing (#1342, #1354) | Closed | `b0b974061` / [#1519](https://github.com/alseif0x/rustycore/pull/1519) | Restored 3.4.3 creature move-list cell relocation ([1354-creature-relocation-54261.md](../architecture/captures/1354-creature-relocation-54261.md)), graphical 54261 spell/melee observer delivery, far-transfer destination grid prep, queued respawn re-entry, and phase recalculation ([1342-real-client-2026-11-24.md](../architecture/captures/1342-real-client-2026-11-24.md), [1342-phase-recalculation-2026-11-25.md](../architecture/captures/1342-phase-recalculation-2026-11-25.md)). |
| Instance enter/leave, reset & difficulty (#45) | Closed | `ad58236ad` ([#1511](https://github.com/alseif0x/rustycore/pull/1511), [#1512](https://github.com/alseif0x/rustycore/pull/1512)) | `InstanceMap::Reset`, `TrySetOwningGroup`, group difficulty change, occupied-instance expiry, and party/bind recovery across MariaDB restart with paired C++ captures. |
| Death lifecycle (#43) & logout admission (#54) | Closed | `dd0844474` ([#1484](https://github.com/alseif0x/rustycore/pull/1484), [#1485](https://github.com/alseif0x/rustycore/pull/1485)) | Death/release/corpse/resurrection lifecycle, ItemSparse `AllowableClass` field-46 fix, and logout admission/countdown. |
| Character enum, quest-giver, inspect & auction wire | Integrated (bounded) | `#1488`, `#1489`, `#1491`, `#1493`, `#1494`, `#1496` | Enum customizations/equipment, quest-giver replies/accept dialogue, inspect serialization ([inspect-result-54261.md](../audits/inspect-result-54261.md)), and auction packet layouts/house selection ([auction-packets-54261.md](../audits/auction-packets-54261.md)). |
| Core architecture & `wow-world` split (#133, #578, #585–#589, #1241, #1263) | Closed in bounded scopes | Integrated on `3.4.3` | Canonical `Map`/`Player` ownership, `WorldSession` split into domain `wow-world-*` crates, `PacketHandlerEntry` single dispatch source, `WorldCreature`/`GlobalLegacy` retired (`#1355`/`#1356`). |

## Client QA baseline

On 2026-11-25 the project accepted an identified build-`54261` QA client (carrying the matching TrinityCore Ed25519 key) for graphical gameplay development, while deferring stock-client direct world entry because the stock binary pins Blizzard's Ed25519 public key during `EnterEncryptedMode`. Protocol-level verification continues to pair `tools/wow-test-bot` captures against C++ `3.4.3` (`a5f8da2eb`) on the isolated `qa_*` sandbox.

## Open boundaries and next work

Use the [master index (#49)](https://github.com/alseif0x/rustycore/issues/49) and [PORT_PLAN.md](PORT_PLAN.md) for execution order:

1. **Open Part-1 functional milestones:** Auction transactions (`#39`), full quest lifecycle (`#41`), and remaining combat/class/social/world items tracked in `#49` and [EXISTING-CODE-DEFECTS.md](EXISTING-CODE-DEFECTS.md).
2. **Architecture chain (`#584 → #583 → #153`):**
   - `#584`: Remaining core acceptance and oversized-file physical splits ([c4-physical-split-plan.md](../architecture/c4-physical-split-plan.md), [refactor-completion-plan.md](../architecture/refactor-completion-plan.md)).
   - `#583`: Production integration of the mandatory native/Wasm mixed module product (operator activation remains optional; [modularity-and-ecs-plan.md](../architecture/modularity-and-ecs-plan.md)).
   - `#153`: Independent terminal architecture audit after `#584` and `#583`.
3. **Part-1 exit (`#47`) → Part-2 full parity (`#48`):** Once open Part-1 milestones and `#584 → #583 → #153` complete, record the Part-1 playable scenario matrix to close `#47`, then perform a fresh whole-port inventory before decomposing Part-2 (`#48`, L1–L28).

## Retained non-blocking residuals

- **TDB `343.24081` spawn heights:** A local migration restored 18 checked Wrath heights and excluded 22 retail Stormwind event spawns; exact Wrath coordinates for Sentinel Hill bandit `275256` and Stormwind rabbit `9006772` remain open.
- **Compiler warnings:** 155 warnings remain after `#1530` (mainly `world-server`/`bnet-server` dead code, `wow-world` test/hotspot-gated imports, and 36 `unsafe_code` in `wow-recastdetour`/`wow-core`).
- **Open defect register:** All remaining verified discrepancies and unverified legacy leads are tracked in [EXISTING-CODE-DEFECTS.md](EXISTING-CODE-DEFECTS.md).
