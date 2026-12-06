# RustyCore — Open Defects in Existing Code

**Reconciled:** 2026-12-06 against `forever` @ `9aa023b2f` (originally audited 2026-07-22 on `3.4.3` @ `55719eb4`).

This register tracks **open defects and verified behavioral discrepancies in already-implemented Rust code**, contrasted against the inherited 3.4.3 C++ reference (`/home/server/woltk-trinity-legacy`). Entries from the July 2026 audit are **leads to verify against current code**, not automatic proof that a defect still exists unchanged; pre-`#1241` paths have since been split across `crates/wow-world/` and `crates/wow-world-*`.

**Forever verification rule:** On `forever`, 3.4.3 compatibility is not a goal. Before repairing any inherited discrepancy below, confirm whether target build `1.60.1.70170` requires a different wire format, schema, or gameplay rule (see [forever-login.md](../operations/forever-login.md)).

**Closed tracks on `forever` (archived in Git history):**
- All **CRIT D-C1..D-C9** integrity defects (`#20`, `#52`, `#88`, `#102`–`#115`).
- Closed medium/later items: **D-M2** (not a defect), **D-M6** (equipment sets, `#112`), **D-M7** (void storage, `#114`), **D-M14** (skill relation startup order, `#524`), **#43** ItemSparse `AllowableClass` field 46 (`#1484`), **#743** group-removal delivery convergence, **#1263 D4/D5** (`CMSG_SHOW_TRADE_SKILL` and `CMSG_BATTLE_PET_UPDATE_DISPLAY_NOTIFY` unregistration), and accepted bounded legacy repairs (`#159`, `#161`, `#163`, `#164`).

## Open defect family routing

| Finding family | Current review / implementation owner |
| --- | --- |
| Melee, damage/heal, offhand/haste, and threat modifiers | `#29`/`#31` and affected aura/proc/effect consumers `#32`/`#33`/`#34`; effective item stats `#61`. |
| Quest credit, timed/breadcrumb, and accept/reward participants | `#41` (with loot `#55`, area `#56`). Preserve `#718` reward transaction and `#1368` objective-completion slices. |
| Aura persistence and remaining `Player::SaveToDB` breadth | `#32` (aura semantics), `#584` (remaining core save/lifetime contracts), `#48`/L24 (full C++ save breadth). |
| Trainer/acquisition and effective skill data | `#524` (`SkillLineXTraitTree` / `TraitMgr`); new reproduced acquisition defects route through `#49`. |
| Group lifecycle/persistence/fanout | `#51` for full gameplay operation. |
| Movement, visibility, entry, and transfer presentation | `#63` and `#12` (including cinematic catalog and `SMSG_HOTFIX_CONNECT` routing). |
| Target player-name identity | `#486` (verify whether connected-target overlay and querying-session account ID handling are needed for build 70170). |
| Vendor/buyback races and item persistence | `#584` (represented inventory integrity) and `#48`/L12 (unrepresented item/buyback breadth). |
| Rest arithmetic, talent reset/load, glyph selection, and progression | `#48`/L18/L26; promote into active Forever work when a defect blocks target acceptance. |
| Protocol/value and source-reference discrepancies | `#48`/L2/L22/L26 and `#65`, verifying build-70170 consumers before implementation. |

## Verified open discrepancies

- **Exhaustive `session-ownership-check check` persistence inventory (Forever bounded hold).**
  Because post-merge `audit` previously triggered only on `3.4.3`, `tools/architecture/persistence-access-snapshot.json` remained frozen at `#1485` (`a680ab432`) and five pre-existing Forever items block exhaustive persistence inventory: `crates/wow-database/src/forever/create/commits.rs` (`trait CommitSteps`), `crates/world-server/src/forever/connection.rs` (`admitted`, `handle` `println!`), `crates/world-server/src/forever/game_utilities.rs` (`respond` `json!`), and `crates/bnet-server/src/rpc/services/connection.rs` (`generic handle_connect`). Meanwhile, `./tools/validate-full` enforces `session-ownership-check check --syntax-only` and `print-persistence-policy --from-snapshot` without claiming exhaustive inventory. **Closing action:** adapt those five items to explicit typed persistence adapters, semantically audit the post-`#1485` snapshot delta, verify `session-ownership-check check` passes cleanly, and re-enable exhaustive inventory in `tools/validate-full` and `tools/ci/full_policy.py`. **Forbidden meanwhile:** blindly regenerating `persistence-access-snapshot.json` or claiming exhaustive persistence inventory passed on `forever`.

- **Shared `SPELL_AURA_DUMMY` constant mismatch (`#32`/`#49`).**
  `crates/wow-data/src/spell/aura_types.rs` defines `SPELL_AURA_DUMMY = 0`, whereas C++ `SpellAuraDefines.h:95–99` defines `SPELL_AURA_NONE = 0` and `SPELL_AURA_DUMMY = 4`. Reconciling production consumers belongs to `#32`.

- **Three unhandled inherited opcodes retained under bounded preservation holds (`#1263` D1–D3, expansion forbidden, no parity claimed):**
  1. **D1 `CMSG_BATTLEMASTER_JOIN_SKIRMISH` (`0x3522`)**: `STATUS_UNHANDLED` in 3.4.3 `Opcodes.cpp:220`; Rust `handlers/battlegrounds/pvp.rs` runs read-only gates (intent push is `#[cfg(test)]`).
  2. **D2 `CMSG_ACCEPT_WARGAME_INVITE` (`0x35E1`)**: `STATUS_UNHANDLED` in 3.4.3 `Opcodes.cpp:144`; Rust `handlers/battlegrounds/pvp.rs` runs read-only gates (acceptance push is `#[cfg(test)]`).
  3. **D3 `CMSG_SET_CURRENCY_FLAGS` (`0x316C`)**: `STATUS_UNHANDLED` in 3.4.3 `Opcodes.cpp:888`; Rust `handlers/account_data/client_state.rs` mutates currency flags, persists them, and emits `SMSG_SETUP_CURRENCIES`.

- **Repeatable quest turn-in markers reversed (`#41`).**
  `get_represented_quest_giver_status_like_cpp` (`handlers/quest/eligibility.rs`) selects `TRIVIAL_REPEATABLE_TURNIN` when trivial and `REPEATABLE_TURNIN` otherwise; C++ `Player.cpp:15742–15748` checks above the quest-level-plus-hide-difference threshold in the opposite direction. Needs separate target-build packet verification.

- **Cinematic catalog not wired at startup (`#12`).**
  `cinematic_sequences_store` defaults to `None` in production (`set_cinematic_sequences_store` is test-only); `world-server` does not load `CinematicSequences.db2`, so `TriggerCinematic` skips native camera-state initialization (`DB2Stores.cpp:106,681`, `Player.cpp:6178–6185`).

- **`SMSG_HOTFIX_CONNECT` routed over primary socket instead of Realm (`#12`).**
  `handle_hotfix_request` calls generic `send_packet` (which switches to the Instance channel after `ConnectTo`), whereas C++ `Opcodes.cpp:1566` routes `SMSG_HOTFIX_CONNECT` exclusively on Realm.

- **Save projection uses staged level/map and residence-dependent dead health (`#584`).**
  `current_player_save_to_db_snapshot_like_cpp` reads staged level/map and zeroes dead health only in active residence (clamping to max when detached), whereas C++ `Player.cpp:19480–19557` reads `Player` directly and writes `GetHealth()`.

- **Progression arithmetic/catalog discrepancies (`#48`/L18):**
  - **Rest consumption:** Rust uses `i64` truncation toward zero vs C++ `AddPct(uint32&, float)` (`RestMgr.cpp:125–138`, `Util.h:71–87`).
  - **Talent-reset cost:** Rust uses saturating subtraction/addition vs C++ unsigned subtraction + signed narrowing (`Player.cpp:3472–3503`).
  - **Talent login filtering:** Rust applies `TalentTab` + class-mask checks on login load; C++ applies them in `LearnTalent` (`Player.cpp:26036–26058`) but not `_LoadTalents` (`26623–26633`).
  - **Glyph loading:** Rust skips catalog lookup for glyph ID `0` and writes `glyph_groups[talent_group][slot]`; C++ validates via `sGlyphPropertiesStore` and writes `GetActiveTalentGroup()` (`Player.cpp:26573–26598`, `25477–25481`).

## Unverified leads from initial audit (re-verify against current code and build 70170 before fixing)

### HIGH — mechanics / silent failure / exploit

- [ ] **D-H1 Melee damage formula absent.** Uses raw weapon-damage range without armor mitigation, AP scaling, or level reduction (C++ `Unit::CalcArmorReducedDamage`).
- [ ] **D-H2 Melee hit table absent.** Miss/dodge/parry/block/glancing/crit bypassed with hardcoded normal swing (C++ `Unit::MeleeSpellHitResult`).
- [ ] **D-H3 Spell damage/heal uses raw base points.** Missing coefficient, crit, and resist calculations.
- [ ] **D-H4 ⚠VERIFY Quest kill-credit (`MONSTER` objective).** Contested across initial audit passes; verify live kill advancement under `#41`.
- [ ] **D-H5 Quest area-trigger (explore) objectives not wired.** Type 10 falls through to `false` (`#41`/`#56`).
- [ ] **D-H6 Quest item-loot objectives not credited on loot path.** Verify against current loot/quest handlers under `#41`/`#55`.
- [ ] **D-H7 Auras not saved at logout.** Buffs/debuffs reset on relog (C++ `Player::_SaveAuras`, `#32`).
- [ ] **D-H8 Remaining `Player::SaveToDB` coverage.** Broader C++ save tables remain open under `#48`/L24 (and Forever character creation/save integration).
- [ ] **D-H9 Trainer req-skill-rank and prerequisite-spell checks.** Verify current trainer acquisition path against C++ `Trainer.cpp:195–200`.
- [ ] **D-H10 Movement trusts client position.** Only NaN/map-bounds checks; no speed/teleport anticheat validation (`#63`/`#48` L21).
- [ ] **D-H11 Vendor stock-limit TOCTOU.** Verify current vendor stock decrement for oversell races (`#584`/`#48` L12).
- [ ] **D-H12 Buyback slot TOCTOU / overwrite without cleanup.** Verify current buyback storage path (`#584`/`#48` L12).
- [ ] **D-H13 Group created without leader on partial failure.** Verify runtime/DB consistency on group-creation failure (`#51`).
- [ ] **D-H14 Duplicate-CREATE async race window.** Verify `client_visible_guids` update ordering under current visibility path (`#63`/`#12`).
- [ ] **D-H15 Creature `DESTROY_OBJECT` deferred to player movement.** Verify after `#1354` creature relocation visibility slices whether any non-relocation path still defers despawn visibility.
- [ ] **D-H16 `PartyUpdate` offline member serialization.** Re-verify against current party recovery path (`Group.cpp:820–873`, `#51`).

### MED — wrong values / loose checks / minor loss

- [ ] **D-M1 Silent gold-save error.** Check for discarded DB execute results in gold persistence paths.
- [ ] **D-M3 Off-hand dual-wield damage penalty missing** (`#29`).
- [ ] **D-M4 Haste has no attack-speed cap** (`#29`/`#32`).
- [ ] **D-M5 Threat equals raw damage** with no ability/role modifiers (`#29`/`#31`).
- [ ] **D-M8 Group member DB insert failure logged-only** while runtime keeps member (`#51`).
- [ ] **D-M9 Phase not re-checked on movement** (verify remaining movement cases alongside `#1368` objective phase recalculation).
- [ ] **D-M10 Position save binds `instance_id`** vs C++ 7-field `SavePosition` (verify SQL parameter alignment).
- [ ] **D-M11 Loaded-grid GameObject/AreaTrigger GUID helpers hardcode realm `0`.** `create_gameobject_like_cpp` / `create_area_trigger_like_cpp` in `wow-core/src/guid.rs` skip active `realm.Id.Realm` substitution (C++ `ObjectGuid.cpp:590–631`).
- [ ] **D-M12 `SMSG_LOGOUT_COMPLETE` routing on immediate/timed logout.** Verify all logout paths route on `CONNECTION_TYPE_REALM` (`#54` / `#1485`).
- [ ] **D-M13 Base `AreaTable.db2` loader field offset shift.** Check whether `ContinentID`, `ParentAreaID`, `AreaBit`, and `ExplorationLevel` in `wow-data/src/area.rs` still read shifted indices.

### LOW — cosmetic / non-issues in practice

- [ ] **D-L1 Item `StackCount`/`Durability` written as `i32`** vs C++ `uint32` (identical bytes below 2³¹).
- [ ] **D-L2 Item Expiration/Artifact size field** cosmetic type/empty-array differences.
- [ ] **D-L3 DK `DisplayPower = 5` (Runes) vs `6` (RunicPower)** (`#1213`).
