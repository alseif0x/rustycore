# RustyCore Forever — Current State (single source of truth)

**Branch:** `forever` (target: WoW Forever `1.60.1.70170` Beta x64) · **Compacted:** 2026-12-06 from `9aa023b2f`.

> **Honest boundary:** RustyCore Forever is **experimental and not playable yet**. Real build-70170 Battle.net auth, world `AuthSession`/encryption, and the empty character-selection/creation UI work in isolated loopback fixtures, while durable character creation (`CharacterCreator` is still `None`), nonempty character enumeration, initial world entry, and live gameplay remain open. Full build-70170 protocol contracts, fixture procedures, and detailed capture logs live in [forever-login.md](../operations/forever-login.md).

## Current Forever capability summary

| Area | Status on `forever` | Evidence boundary |
| --- | --- | --- |
| Battle.net auth & realm list | Working in isolated fixture | Real build-70170 client auth, account queries, and realm-list exchange against disposable `auth_forever_70170` ([forever-login.md](../operations/forever-login.md)) |
| World handshake & encryption | Working in isolated probe | Real build-70170 `AuthSession` proof and encrypted world transport observed |
| Character screen | Observed empty | Empty selection and creation/customization UI observed with real client |
| Character creation | In progress (disabled at runtime) | Save/recovery projections, GUID/fencing, native skill/book/item kernels, and inventory capture landed; `CharacterCreator` remains `None` |
| World entry & gameplay | Open | Initial world loading, live character/world loop, and build-70170 gameplay parity remain open |
| Modular core & `#584:C4` | Integrated; C4 closed | Modular foundation integrated (`1d5dd370c`); `#584:C4` physical split closed (`2cce27564`); remaining `#584` logical owners, `#583`, and `#153` remain open |

## Verified Forever milestones (newest first)

Detailed per-commit acceptance command logs and manifests from November 2026 are archived in Git history at [`9aa023b2f`](https://github.com/alseif0x/rustycore/blob/9aa023b2f/docs/migration/STATE.md) and [`5fe18d391`](https://github.com/alseif0x/rustycore/blob/5fe18d391a4adb43e72a764f9235d855761fdf24/docs/migration/STATE.md).

| Date | Track / Issue | Commit(s) | Delivered scope & evidence boundary |
| --- | --- | --- | --- |
| 2026-11-21–12 | `#1508`, `#1510` | `f6aadf9f7`, `9aa023b2f` | Aligned Forever CI, guidance, and validation target-directory caching on `forever`. |
| 2026-11-20–21 | `#1368` quest objectives | `9e3bf55cc`..`51bda221d` | Local acceptance of objective completion transitions, `QuestUpdateComplete`, `HIDE_CREDIT_MSG`/`NO_CREDIT_FOR_PROXY`, completability, repeat/threshold/raid/PvP guards, inline/deferred persistence, quest-tracker completion, completion-effect catalog & spells across all families, `UpdateZoneDependentAuras`, `UpdateAreaDependentAuras` casts, and `UpdatePhaseShift`. Synthetic unit/wire proof; area-aura `CheckLocation` removal, GameEvent, Conversation, and live captures remain open. |
| 2026-11-20 | `#1367`, `#1473`, `#1486`, `#1487`, `#1492`, `#1495`, `#1357`, `#584` | `d9c25cade`, `6cfb90d64`, `b8e79d342`, `f9c361487`, `57ddce2e3`, `1c13e72c4`, `b2196c010`, `988aeebd9`, `d9ff480fc` | Local acceptance of unified `LootList` fanout, creature melee damage school, stored character-enum customizations, starting loadout, quest-accept close gossip, Forever `InspectResult` wire layout, AE loot phase/combat reach, and `Player` CREATE PartyMember / `Unit` VALUES Empath visibility. Synthetic/code proof, not live world captures. |
| 2026-11-20 | `#1354` creature & pet lifecycle | `59ceb11c6`..`5fb622307` | Local acceptance of creature relocation visibility, inaccessible chase retention, direct/lent/production respawn relocation, unloaded-move pet removal, summon-reagent return, persisted-aura removal, pet group-update flag, and alternate-minion retention. No live capture or full `#1354` closeout claimed. |
| 2026-11-20 | `#584:C4` closeout | `2cce27564` | Closed `584:C4` on `forever` (`physical-files --terminal` green; 44 shim rows moved to `1363:shim-retirement`; see [c4-physical-split-plan.md](../architecture/c4-physical-split-plan.md)). |
| 2026-11-17 | Forever skill/book/item | `920a32e0b` | Local qualification of native skill/book ops, enchant/item-bonus kernels, nine-table Item loader, C++ oracle (129 histories), and deletion of copied `InventoryState` Item-map producers. Canonical `Player` integration and `CharacterCreator` remain open. |
| 2026-11-16 | Forever inventory capture | `c59d5b36b` (base `d91650024`) | Local acceptance replacing whole-`Player` `Clone` in inventory/trade/quest capture paths with owned fact snapshots; removed `Clone` derive from `Player`, `PlayerGameplayState`, and `PlayerGameplayLoadRecord`. |
| 2026-11-11 | Forever publication | `bf1cfaf9c` (binary/native `c5ece0ba5`) | Publication candidate with passing architecture, library suites, Forever feature binary, `bnet-server`, and C# client-key probe; creation stayed disabled. |
| 2026-11-06 | Character creation resumed | `03eb9b532` | Authored creation save/recovery projections, GUID allocation, advisory writer fencing, and birth/skill/book state primitives ([forever-login.md](../operations/forever-login.md#character-creation-worktree-checkpoint--2026-11-06)); runtime creator remains disabled. |
| 2026-11-01 | Modular integration | `1d5dd370c` | Replayed 49 Forever commits onto `origin/3.4.3` (`a680ab432`); preserved nav/terrain adapters in `wow-world-core`, explicit Forever account-phase handlers, and v23/v56/v57 package admission. |

## Planning and architecture pointers

- **Target build protocol & fixtures:** [forever-login.md](../operations/forever-login.md)
- **Inherited milestone map & Part 2 ledgers:** [PORT_PLAN.md](PORT_PLAN.md) and [GitHub #49](https://github.com/alseif0x/rustycore/issues/49)
- **Architecture core/module/audit gate:** [refactor-completion-plan.md](../architecture/refactor-completion-plan.md), [ownership-and-boundaries.md](../architecture/ownership-and-boundaries.md), [c4-physical-split-plan.md](../architecture/c4-physical-split-plan.md)
- **Open code defects to verify before reuse:** [EXISTING-CODE-DEFECTS.md](EXISTING-CODE-DEFECTS.md)

## Definition of "done" (replaces `represented-complete`)

A gameplay capability is **done** only when:
1. It runs in the **live runtime**;
2. Its wire output is **capture-clean** against a target build-70170 (or explicitly scoped versioned C++) capture — byte/opcode exact unless a narrowly reviewed comparator canonicalizes only proven runtime-allocated IDs or unordered collections while preserving every stable value/count;
3. It has been **exercised on a running server/client**; and
4. Exact C++ / build-70170 anchors and the validating capture/test are cited.

`represented-complete` is not a closure state — it means "logic drafted, not yet live." Behavior-preserving structural refactors do not require fresh captures per commit, but must preserve bytes, metadata, connection routing, and order with focused regression proof. Always report bounded synthetic tests separately from live runtime or full parity evidence.
