# RustyCore — Open Defects in Existing Code

**Reconciled:** 2026-12-12 against `3.4.3` @ `133c34b2d` (originally audited 2026-07-22 @ `55719eb4`; updated 2026-12-28 on `fix/final-54261-parity-polish` for `#1342` residual spawns and `0x3522` wire audit).

This register tracks **open defects and verified behavioral discrepancies in already-implemented Rust code**, contrasted against C++ (`/home/server/woltk-trinity-legacy`). Entries from the July 2026 audit are **leads to verify against current code**, not automatic proof that the defect still exists unchanged; pre-`#1241` paths (such as `session.rs` or monolithic `handlers/*.rs`) have since been split across `crates/wow-world/` and `crates/wow-world-*`.

**Closed tracks (archived in Git history):**
- All **CRIT D-C1..D-C9** integrity defects (`#20`, `#52`, `#88`, `#102`–`#115`).
- Closed medium/later items: **D-M2** (not a defect), **D-M6** (equipment sets, `#112`), **D-M7** (void storage, `#114`), **D-M14** (skill relation startup order, `#524`), **#43** ItemSparse `AllowableClass` field 46 (`#1484`), **#486** `CMSG_QUERY_PLAYER_NAMES` connected-target overlay (`#1531` `7f8bc2243`), **#743** group-removal delivery convergence, **#1342** self-update CREATE ordering (`#1519`), **#1263 D4/D5** (`CMSG_SHOW_TRADE_SKILL` and `CMSG_BATTLE_PET_UPDATE_DISPLAY_NOTIFY` unregistration), and accepted bounded legacy repairs (`#159`, `#161`, `#163`, `#164`).

## Open defect family routing

| Finding family | Current review / implementation owner |
| --- | --- |
| Melee, damage/heal, offhand/haste, and threat modifiers | `#29`/`#31` and affected aura/proc/effect consumers `#32`/`#33`/`#34`; effective item stats `#61`. |
| Quest credit, timed/breadcrumb, and accept/reward participants | `#41` (with loot `#55`, area `#56`). Preserve the integrated `#718` reward transaction. |
| Aura persistence and remaining `Player::SaveToDB` breadth | `#32` (aura semantics), `#584` (remaining core save/lifetime contracts), `#48`/L24 (full C++ save breadth beyond `#47` periodic-save slice). |
| Trainer/acquisition and effective skill data | `#524` (`SkillLineXTraitTree` / `TraitMgr`); new reproduced acquisition defects route through `#49`. |
| Group lifecycle/persistence/fanout | `#51` for full gameplay operation. |
| Movement, visibility, entry, and transfer presentation | `#63` and `#12` (including cinematic catalog and `SMSG_HOTFIX_CONNECT` routing). |
| Vendor/buyback races and item persistence | `#584` (represented inventory integrity) and `#48`/L12 (unrepresented item/buyback breadth). |
| Rest arithmetic, talent reset/load, glyph selection, and progression | `#48`/L18/L26; promote into Part-1 when a defect blocks Part-1 acceptance. |
| Protocol/value and source-reference discrepancies | `#48`/L2/L22/L26 and `#65`, with an exact current consumer before implementation. |

## Verified open discrepancies

- ~~**Remaining Sentinel Hill / Stormwind spawn coordinates (residual from closed `#1342`).**~~
  Fixed in `fix/final-54261-parity-polish`: additive guarded world migration `core:world:2026.12.28.00` (`sql/updates/world/wotlk_classic/2026_12_28_00_world.sql`, registered in `database/migrations/manifest.toml`) aligns Sentinel Hill Riverpaw Bandit `275256` (`40.7784 -> 66.9870`) and Stormwind Rabbit `9006772` (`77.8678 -> 59.4562`) to verified build-`54261` `GridMap` terrain heights ([final-54261-holds-and-ui-qa-2026-12-28.md](../architecture/captures/final-54261-holds-and-ui-qa-2026-12-28.md), [1342-real-client-2026-11-24.md](../architecture/captures/1342-real-client-2026-11-24.md)). *(Self-GUID `CMSG_OBJECT_UPDATE_FAILED` in `crates/wow-world-lifecycle/src/support.rs` also invokes `LogoutPlayer(true)` via `finalize_session_with_resurrection_catalogs(CharacterSelection)` matching C++ `MiscHandler.cpp:1083-1095`.)*

- ~~**Shared `SPELL_AURA_DUMMY` constant mismatch (`#32`/`#49`).**~~
  Fixed: `crates/wow-data/src/spell/aura_types.rs` now defines `SPELL_AURA_NONE = 0` and `SPELL_AURA_DUMMY = 4` (with `SPELL_AURA_DUMMY_LIKE_CPP` aliasing `aura_types::SPELL_AURA_DUMMY`), matching C++ `SpellAuraDefines.h:95-99`.

- **Three unhandled 3.4.3 opcodes retained under bounded preservation holds (`#1263` D1–D3, expansion forbidden, no parity claimed):**
  1. **D1 `CMSG_BATTLEMASTER_JOIN_SKIRMISH` (`0x3522`)**: `STATUS_UNHANDLED` in C++ `Opcodes.cpp:220`; Rust `handlers/battlegrounds/pvp.rs` runs read-only gates (intent push is `#[cfg(test)]`; `3.4.3.54261` wire decode aligned via `0x14075c880` in [track-a-54261.md](../audits/track-a-54261.md)). Closes with 3.4.3 capture + upstream history check.
  2. **D2 `CMSG_ACCEPT_WARGAME_INVITE` (`0x35E1`)**: `STATUS_UNHANDLED` in C++ `Opcodes.cpp:144`; Rust `handlers/battlegrounds/pvp.rs` runs read-only gates (acceptance push is `#[cfg(test)]`). Closes with 3.4.3 capture + upstream history check.
  3. **D3 `CMSG_SET_CURRENCY_FLAGS` (`0x316C`)**: `STATUS_UNHANDLED` in C++ `Opcodes.cpp:888`; Rust `handlers/account_data/client_state.rs` mutates currency flags, persists them, and emits `SMSG_SETUP_CURRENCIES`. Closes with 3.4.3 capture + `player_currencies_like_cpp` consumer trace.

- **Repeatable quest turn-in markers reversed (`#41`).**
  `get_represented_quest_giver_status_like_cpp` (`handlers/quest/eligibility.rs`) selects `TRIVIAL_REPEATABLE_TURNIN` when trivial and `REPEATABLE_TURNIN` otherwise; C++ `Player.cpp:15742–15748` checks above the quest-level-plus-hide-difference threshold in the opposite direction. Needs separate packet-status verification.

- ~~**Cinematic catalog not wired at startup (`#12`).**~~
  Fixed: `crates/world-server/src/app/static_data_items.rs` loads `CinematicSequences.db2` at startup and `crates/world-server/src/session_resources.rs` installs `CinematicSequencesStore` on every session (`install_cinematic_sequences_store`).

- ~~**`SMSG_HOTFIX_CONNECT` routed over primary socket instead of Realm (`#12`).**~~
  Fixed: `crates/wow-world-lifecycle/src/data_service_handlers.rs` routes `SMSG_HOTFIX_CONNECT` via `send_packet_realm(&response)` matching C++ `Opcodes.cpp:1566`.

- ~~**Save projection clamps Detached health to `max_health` (`#584`).**~~
  Fixed: `player_save_header_like_cpp` (`crates/wow-world-core/src/session/player_save_owner.rs`) now writes `unit.data().health` directly regardless of `Active` or `Detached` map residence, matching C++ `Player::SaveToDB` (`Player.cpp:19422, 19557`).

- **Progression arithmetic/catalog discrepancies (`#48`/L18):**
  - **Rest consumption:** Rust uses `i64` truncation toward zero vs C++ `AddPct(uint32&, float)` (`RestMgr.cpp:125–138`, `Util.h:71–87`).
  - **Talent-reset cost:** Rust uses saturating subtraction/addition vs C++ unsigned subtraction + signed narrowing (`Player.cpp:3472–3503`).
  - **Talent login filtering:** Rust applies `TalentTab` + class-mask checks on login load; C++ applies them in `LearnTalent` (`Player.cpp:26036–26058`) but not `_LoadTalents` (`26623–26633`).
  - **Glyph loading:** Rust skips catalog lookup for glyph ID `0` and writes `glyph_groups[talent_group][slot]`; C++ validates via `sGlyphPropertiesStore` and writes `GetActiveTalentGroup()` (`Player.cpp:26573–26598`, `25477–25481`).

## Unverified leads from initial audit (re-verify against current code before fixing)

### HIGH — mechanics / silent failure / exploit

- [x] **D-H1 Melee damage formula absent.** Fixed: `represented_white_swing_damage_like_cpp` (`crates/wow-world-creature/src/player_melee_application.rs`) rolls weapon damage, applies `melee_damage_bonus` done/taken, and reduces physical damage via `armor_reduced_damage_like_cpp` (`crates/wow-world-spell/src/melee_damage.rs`, matching C++ `Unit::CalcArmorReducedDamage`).
- [x] **D-H2 Melee hit table absent.** Fixed: `melee_outcome_like_cpp` (`crates/wow-combat/src/attack_table.rs`) implements the full C++ `Unit::RollMeleeOutcomeAgainst` table (immune/evade/miss/dodge/parry/glancing/block/crit/crushing/hit), wired into all 3 melee paths (`player_melee_application.rs`, `creature_melee_tick/creature_victim.rs`, `creature_melee_tick/player_victim.rs`).
- [x] **D-H3 Spell damage/heal uses raw base points.** Fixed: `represented_spell_damage_bonus_done_like_cpp` and `represented_spell_healing_bonus_done_like_cpp` (`crates/wow-world-spell/src/effect_session/combat.rs`) apply spell-power/AP coefficients and done-percent modifiers; `crates/wow-world-spell/src/spell_crit_and_resist.rs` implements C++ 3.4.3 `Unit::SpellCriticalDamageBonus`, `Unit::SpellCriticalHealingBonus`, `Unit::CalculateAverageResistReduction`, and `Unit::CalcSpellResistedDamage` (`Unit.cpp:1688–1787`, `7041–7087`), wired into `creature_damage.rs` (`SpellNonMeleeDamageLog` `resisted` + `SPELL_HIT_TYPE_CRIT = 0x02`) and `healing.rs` (`SpellHealLog::crit`).
- [x] **D-H4 Quest kill-credit (`MONSTER` objective).** Verified fixed: `on_creature_killed_with_generator_like_cpp` (`crates/wow-world/src/session/world_entities/creature_kill.rs`, invoked from `crates/wow-world-entities/src/creature_kill_session.rs`) dispatches `QUEST_OBJECTIVE_MONSTER` (`objective_type: 0`) credit through `quest_objective_operation_like_cpp`.
- [x] **D-H5 Quest area-trigger (explore) objectives not wired.** Fixed: `crates/wow-world-quest/src/quest/objectives/area_trigger.rs` handles `QUEST_OBJECTIVE_AREATRIGGER` (`area_explored_or_event_happens_like_cpp`, matching C++ `MiscHandler.cpp:512–555`).
- [x] **D-H6 Quest item-loot objectives not credited on loot path.** Verified fixed: `crates/wow-world-loot-ops/src/session_loot/requests/item_storage.rs` credits both quest-bound items (`LootQuestBoundProgress` transaction) and non-bound quest items (`apply_quest_source_item_added_non_bound_objective_progress_with_generator_like_cpp` + `save_changed_represented_quest_statuses_like_cpp`).
- [x] **D-H7 Auras not saved at logout.** Fixed: `crates/wow-world-core/src/session/player_save_owner/general_auras.rs` captures general saveable active player auras matching C++ `Aura::CanBeSaved` (`SpellAuras.cpp:1134–1171`) and `crates/wow-database/src/player/lifecycle_adapter/save_plan.rs` persists all active aura families via `DEL_CHAR_AURA_EFFECT` → `DEL_CHAR_AURA` → `INS_AURA`/`INS_AURA_EFFECT` (`Player::_SaveAuras`, `Player.cpp:19811–19866`). (Note: `SPELL_ATTR0_CU_AURA_CANNOT_BE_SAVED` custom-attribute exclusions remain tracked alongside broader `SpellCustomAttributesStore` wiring under `#32`.)
- [x] **D-H8 Remaining `Player::SaveToDB` coverage.** Fixed: periodic timer, first-save randomization, and 15-table crash recovery (`#17`/`#47`) plus `Player::_SaveStats` (`character_stats` 35-column `DEL_CHAR_STATS`/`INS_CHAR_STATS` transactional persistence in `crates/wow-database/src/player/lifecycle_adapter/save_steps/stats.rs` and `crates/wow-world-core/src/session/player_save_owner/request_builder.rs`, matching `Player.cpp:20490–20531`) now complete the full transactional `Player::SaveToDB` pipeline.
- [x] **D-H9 Trainer req-skill-rank and prerequisite-spell checks.** Fixed: `crates/wow-world-application/src/trainer_purchase/controller.rs` evaluates `trainer_spell.req_skill_line`, `req_skill_rank`, `req_ability`, and `req_level` through `prepare_trainer_offer_like_cpp`.
- [x] **D-H10 Movement trusts client position.** Verified parity with base C++ `HandleMovementOpcode` (`MovementHandler.cpp:310–405`): `crates/wow-anticheat/src/lib.rs` implements `Player::ValidateMovementInfo` (wired in `crates/wow-world-entities/src/movement_acks.rs` and `movement_opcodes.rs`) alongside GUID, `IsPositionValid`, spline-finalized, transport bounds, and ACK counter checks. Optional speed/teleport hack detection beyond base TrinityCore 3.4.3 belongs to future `#583` extensions, not C++ parity.
- [x] **D-H11 Vendor stock-limit TOCTOU.** Fixed: `crates/wow-entities/src/creature/vendor_stock.rs` stores canonical `Creature::m_vendorItemCounts` directly on `Creature` (`Creature.cpp:3038–3105`), `crates/wow-world-inventory/src/vendor_session/{catalog,list_inventory,buy}.rs` read and update stock through `mutate_world_creature` so multiple sessions share one canonical vendor stock under the map lock, and `buy.rs` re-validates vendor stock, `checked_sub` money balance, destination inventory plan, and currency/turn-in plans after acquiring `begin_exclusive_player_money_persistence_like_cpp().await`.
- [x] **D-H12 Buyback slot TOCTOU / overwrite without cleanup.** Fixed: `sell.rs` deletes overwritten buyback rows atomically inside the vendor-sale DB transaction and cleans up memory post-commit (`crates/wow-world-inventory/src/vendor_session/sell.rs`), and `buyback.rs` now re-validates the buyback slot identity, item object, price, `checked_sub` money balance, and destination inventory plan after acquiring `begin_exclusive_player_money_persistence_like_cpp().await` (`crates/wow-world-inventory/src/vendor_session/buyback.rs`).
- [x] **D-H13 Group created without leader on partial failure.** Verified fixed: `GroupRegistry::accept_invite_like_cpp` (`crates/wow-social/src/group/invites.rs:364–413`) validates `available_new_group_leader == Some(invite.leader_guid)`, returns `AddFailed` before registration if `add_member` fails, and atomically inserts the group with leader + invitee and records leader reconciliation (`mark_group_state_reconciliation_like_cpp`, `#743`) if the leader is transiently detached.
- [x] **D-H14 Duplicate-CREATE async race window.** Fixed: canonical dynamic visibility uses snapshot-fenced `publish_transition_if_snapshot_like_cpp` (`crates/wow-world-entities/src/visibility_session/update.rs`), and nearby creature/gameobject and DB-fallback visibility transitions now filter unseen CREATE blocks and out-of-range deltas against `known_before` atomically under `publish_transition_with_known_like_cpp` (`crates/wow-world-core/src/session/mailbox/protocol/visibility.rs`, `crates/wow-world-entities/src/visibility_session/{nearby,update}.rs`).
- [x] **D-H15 Creature `DESTROY_OBJECT` deferred to player movement.** Verified fixed: `Map::RemoveFromMap` emits `CanonicalObjectVisibilityDestroyLikeCpp` delivered immediately by `deliver_directed_object_destroy_like_cpp` (`crates/world-server/src/runtime/deferred_visibility.rs`, wired at `crates/world-server/src/runtime/map/update_loop.rs:904`) via `publish_known_destroy_like_cpp`.
- [x] **D-H16 `PartyUpdate` offline member serialization.** Fixed: `party_player_info_like_cpp` and `send_party_update` (`crates/wow-world-social/src/group_fanout.rs`) now serialize offline members from `group.member_slots` with `connected: false`, compute `my_index` from `player_list`, populate `leader_faction_group`, and map Alliance/Horde races to C++ `FactionTemplate.FactionGroup` masks (`3`/`5`/`1`, `Group.cpp:850–874`, `Player.cpp:6297–6304`).

### MED — wrong values / loose checks / minor loss

- [x] **D-M1 Silent gold-save error.** Verified fixed: all gold mutation paths (`buy.rs`, `sell.rs`, `buyback.rs`, `bank.rs`, `refund.rs`, repair, loot-money, mail, auction, quest reward, trainer) persist through `begin_exclusive_player_money_persistence_like_cpp` + `await_exclusive_player_money_transaction_outcome_like_cpp` before mutating runtime money.
- [x] **D-M3 Off-hand dual-wield damage penalty missing.** Verified fixed: `weapon_damage_pct` initializes off-hand to `0.5` (`[1.0, 0.5, 1.0]` in `crates/wow-data/src/player/stats.rs`, computed through `crates/wow-world-inventory/src/stat_planning/equipment.rs`).
- [x] **D-M4 Haste has no attack-speed cap.** Verified non-defect vs C++: C++ `Unit::ApplyAttackTimePercentMod` (`Unit.cpp:10201–10225`) applies multiplicative `m_modAttackSpeedPct` with no hard cap, matched by `Unit::apply_attack_time_multipliers_like_cpp` (`crates/wow-entities/src/unit/ops_2.rs`).
- [x] **D-M5 Threat equals raw damage.** Verified fixed: `SPELL_AURA_MOD_THREAT` modifiers are wired across `crates/wow-world-spell/src/effect_session/threat.rs`, `initial_threat.rs`, and `crates/wow-world-creature/src/creature_melee_threat.rs`.
- [ ] **D-M8 Group member DB insert failure logged-only** while runtime keeps member (`crates/wow-world-lifecycle/src/state/group.rs` mirrors C++ async fire-and-forget `CharacterDatabase.Execute`; tracked under Part 2 `#48`/L27).
- [x] **D-M9 Phase not re-checked on movement.** Verified fixed: movement zone/area transitions call `update_zone_represented_like_cpp` (`crates/wow-world-entities/src/movement_opcodes.rs:457`), which invokes `update_player_area_phases_like_cpp` (`crates/wow-world-instances/src/instance_session/zone_area.rs:186`, `area_phase.rs`) to recompute area phase shifts.
- [x] **D-M10 Position save binds `instance_id` vs C++ 7-field `SavePosition`.** Fixed: `CharStatements::UPD_CHARACTER_POSITION` (`crates/wow-database/src/statements/character/statement_def.rs`) now matches C++ `CHAR_UPD_CHARACTER_POSITION` (`CharacterDatabase.cpp:481`, 7 parameters: `x, y, z, orientation, map, zone, guid`); incremental `Player::SaveToDB` continues using `UPD_CHARACTER_POSITION_PRESERVE_TRAVEL` (8 parameters including `instance_id`).
- [x] **D-M11 Loaded-grid GameObject/AreaTrigger GUID helpers hardcode realm `0`.** Fixed: `create_gameobject_like_cpp` and `create_area_trigger_like_cpp` in `wow-core/src/guid.rs` now accept `realm_id: u16` (matching `create_creature_like_cpp`/`create_vehicle_like_cpp` and C++ `ObjectGuid.cpp:590–632`), wired to `caches.realm_id` in `world-server/src/runtime/map.rs` and `wow-world-spawn/src/trigger_loaded_grid.rs`.
- [x] **D-M12 `SMSG_LOGOUT_COMPLETE` routing on immediate/timed logout.** Fixed: `crates/wow-world-application/src/session_lifecycle/finalization.rs` awaits the instance write fence and publishes `LogoutComplete` (`0x2684`) strictly over `realm_route_tx()` (`Opcodes.cpp:1665`).
- [x] **D-M13 Base `AreaTable.db2` loader field offset shift.** Fixed: `crates/wow-data/src/area.rs` reads `ContinentID`, `ParentAreaID`, `AreaBit`, and `ExplorationLevel` at WDC4 field indices `2/3/4/11` (accounting for external `IndexField = -1`).

### LOW — cosmetic / non-issues in practice

- [ ] **D-L1 Item `StackCount`/`Durability` written as `i32`** vs C++ `uint32` (identical bytes below 2³¹).
- [ ] **D-L2 Item Expiration/Artifact size field** cosmetic type/empty-array differences.
- [x] **D-L3 DK `DisplayPower = 5` (Runes) vs `6` (RunicPower)** (`#1213`). Fixed: `power_type_for_class(6)` (`wow-packet`), `primary_power_type_for_player_class_like_cpp(6)` (`wow-world-core`), and creature projection all map Death Knight to `PowerType::RunicPower` (`6`).
