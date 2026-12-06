# Runtime clock and phase ownership trace

This trace documents the production world-server map/creature loop and supporting periodic tasks pinned in [`tools/architecture/runtime-clock-phase-trace.json`](../../tools/architecture/runtime-clock-phase-trace.json). `python3 tools/architecture/check_architecture.py check` (also invoked by `./tools/validate-full`) checks its declarations, source paths, and regression anchors. Always inspect current spawn/call paths and affected tests before changing runtime owners; a green metadata check does not prove reachability, exact phase order, or lock safety.

## Current single-runtime architecture (post-#787 / #1355 / #1356)

- **World-before-Map phase rail (`#787`):** `crates/world-server/src/runtime/map/update_loop.rs` (`spawn_canonical_map_update_loop`) is the sole simulation producer. Each step drives the World phase of ready sessions first (`World.cpp:2704`) and admits the Map tick only once quiescent (`World.cpp:2748`). Disconnecting World passes retain their permit and reply through task-owned finalization and active-registration retirement; Map passes never retire a disconnecting session (`WorldSession.cpp:488–540`, `World.cpp:3394–3432`).
- **Async lethal-hit continuation (`#43`):** The canonical producer invokes admitted async combat entry from `canonical_creature_runtime.rs` before resuming the same Map tick plan, releasing every Map borrow before delivery or `.await`. An unresolved operation holds the producer barrier across steps.
- **Legacy creature runtime retired (`#1263 F6-8E-1`, `#1355`, `#1356`):** The former legacy global creature loop, per-session diagnostic creature tick, `WorldCreature` owner, and `RuntimeTickOwner` switch have been deleted. `canonical_map_update` is the **only** creature runtime; retired config keys (`RustyCore.LegacyCreatureGlobalRuntime`, `RustyCore.CanonicalCreatureRuntime`) emit warnings only (`crates/world-server/src/bootstrap/config.rs::warn_retired_creature_tick_owner_keys_like_cpp`).

## The four traced production clocks

| Clock | Source entry | Cadence & diff | Owns |
| --- | --- | --- | --- |
| `canonical_map_update` | `crates/world-server/src/runtime/map/update_loop.rs::spawn_canonical_map_update_loop` | Configured map update interval (`MissedTickBehavior::Delay`); measured wall diff clamped to `u32`, zero-diff skipped | Canonical grid/spawn/respawn phases, area-trigger sweep, canonical game events, respawn conditions, World-phase and split Map-phase session rails, and canonical creature frames (lifecycle, movement, aggro/threat, spell, melee) |
| `group_ready_check` | `crates/world-server/src/runtime/map.rs::spawn_group_ready_check_tick_loop` | Own configured interval | Ready-check expiry across active groups |
| `realm_list_update` | `crates/world-server/src/lib.rs::spawn_realm_list_update_loop_like_cpp` | Own configured interval | Realm list refresh (no map/creature state) |
| `db_keepalive` | `crates/world-server/src/lib.rs::spawn_db_keepalive_loop_like_cpp` | Own configured interval | Database connection keepalive (no gameplay state) |

Note: `world_update_loop_step_like_cpp` (`crates/world-server/src/lib.rs`) is a timing helper exercised by `main_tests.rs`, not a spawned production loop.

## Delivery and resolution invariants

- **No delivery under a map guard:** Every clock declares `delivers_under_map_guard: false`. Recipients, packets, and phase requests are collected inside guarded blocks; every synchronous guard (MapManager, respawn order, spawn metadata, GroupRegistry) is released before delivery or `.await`.
- **Single resolution:** Only `canonical_map_update` executes map and creature frames under the creature execution lease. Unresolved permits (including `InterruptedAfterStart`) hold the producer barrier; shutdown suspends ordinary simulation while session owners drain and runs the final respawn tick only after the active-session registry is empty.
- **Checker enforcement:** `check_architecture.py check` verifies that every clock's source file, identifier-shaped entry point, non-empty resolution guard, `delivers_under_map_guard: false`, and regression test anchors exist. Source review, production-linked tests, and backpressure checks verify runtime lock/delivery safety at the [reanalysis checkpoints](modularity-and-ecs-plan.md#reanalysis-checkpoints--evidence-before-replication).
