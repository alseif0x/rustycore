# Port scope and delivery plan

This is the inherited WotLK milestone map. For active Forever `1.60.1.70170` work, use the [Forever runbook](../operations/forever-login.md) and the [branch checkpoint](STATE.md), and record the exact client build for every acceptance result.

Use [GitHub #49](https://github.com/alseif0x/rustycore/issues/49) for milestone dependencies, [STATE.md](STATE.md) for what has landed on `forever`, and [refactor-completion-plan.md](../architecture/refactor-completion-plan.md) for the `#584 → #583 → #153` architecture sequence. Original September 2026 lane dispositions are archived at [`5fe18d391`](https://github.com/alseif0x/rustycore/blob/5fe18d391a4adb43e72a764f9235d855761fdf24/docs/migration/PORT_PLAN.md).

## Part 1 acceptance — a complete playable circuit (`M0`–`M6`)

`M0`–`M6` are end-to-end milestone identifiers; their broad exits cannot be inferred from a child issue's closure or a single working spell/class.

| Milestone | Required integrated outcome |
| --- | --- |
| M0 foundations | Effective data/stats, terrain/LOS/pathing, respawn, and persistence/integrity prerequisites used by selected scenarios. Preserve accepted predecessor coverage and identify residuals. |
| M1 entry | Create/login, bags/UI, and correct identity/initial publication with no client/Lua failures and target-build capture-clean entry flows. |
| M2 world | Movement, visibility, patrol/path/aggro/evade, abilities, reactions, and respawn; multiple clients agree. |
| M3 combat/classes | Normal class rotations, melee/spell outcomes, resources/cooldowns, periodic effects/CC/procs, and required channels/areas with effective stats and correct death/recovery consequences. |
| M4 interaction | GO/item-use, common quest objective and reward types, groups/loot, mail/trade/AH, and flights work end-to-end. |
| M5 lifecycle | Death/release/corpse/resurrection (`#43`), homebind, transport/weather/world state, instances (`#45`), and deny/delay/cancel logout (`#54`); reconnect/relogin preserve the correct outcome. |
| M6 stability | Multi-session/map soak (`#46`) and periodic-save/recovery under load (`#47`); no lost acknowledged state, duplicate grant, unresolved integrity defect, or unbounded queue failure. |

At `#47` closeout, record a concrete scenario matrix with target client/build/data, representative class/race/level/map coverage, and every required milestone exit. Preserve wider target coverage for Part 2; any scope adjustment needs an explicit retained owner. Reproducible QA fixtures are required, while optional authoring tooling (`#260`), the full `#99` ecosystem, and a production LFG queue are not prerequisites for calling Part 1 playable.

## Part 2 — full target parity coverage map (`#48`)

`#48` retains full target parity beyond the playable Part-1 circuit. Legacy numeric baselines (`385/631` handlers, `42/150` effects, `5/255` auras, `110/325` stores) are retired; measure the target-version inventory and real consumers when each domain is audited. A registered opcode or loaded table alone is not coverage.

| Ledger | Required target coverage |
| --- | --- |
| L1 | Client packet handlers, metadata/admission, operation, and errors. |
| L2 | Server packet layouts, values, recipients, connection, and observable order. |
| L3 | Spell effects and their complete application chains. |
| L4 | Aura types, periodicity, stacking/removal, modifiers, and proc interactions. |
| L5 | Required DB2/DBC/GameTable catalogs, effective overlays/removals, and consumers. |
| L6 | Creature AI families and lifecycle beyond bounded combat slices. |
| L7 | SmartAI event/action/target execution and script integration. |
| L8 | Movement generators and transport/taxi/vehicle integration. |
| L9 | Terrain, pathfinding, LOS, collision, and required extraction/data support. |
| L10 | Conditions and their actual operation consumers. |
| L11 | Phasing and visibility refresh across state/lifecycle changes. |
| L12 | Complete item/inventory/bank/equipment/durability/buyback/gift behavior. |
| L13 | Complete quest rules, objective types, rewards, and persistent state. |
| L14 | Mail, calendar, petitions, and their delivery/lifecycle. |
| L15 | Target-version auction house and associated behaviors. |
| L16 | Battlegrounds, arenas, battlefields, and outdoor PvP. |
| L17 | Instances, save/bind/difficulty/lockouts/resets, and raids. |
| L18 | Achievements, reputation, skills, talents/glyphs, titles, and progression. |
| L19 | Pets, vehicles, totems, and related AI/state/lifetime. |
| L20 | Required first-party content scripts by family, independently of optional modules. |
| L21 | Warden/anticheat and target-supported enforcement. |
| L22 | UpdateField values and derived state, not only layouts. |
| L23 | Supported server configuration and effective runtime consumers. |
| L24 | Database statements/loaders, schemas, transactions, and recovery. |
| L25 | Remaining production runtime, grids, visibility/object updates, and legacy retirement. |
| L26 | Source-reference verification, including historical `#65` findings. |
| **L27** | **Explicit social coverage:** groups/raids, guilds, friends/ignores/channels, and automatic LFG beyond `#51`/`#582`. |
| **L28** | **Explicit authentication/network coverage:** bnet/world account and realm flows, session/connection lifecycle, and target-required security/protocol behavior. |

### Part 2 transition gate

After `#47` closes Part 1, refresh the whole-port inventory against that integration and versioned C++/target-build captures, then decompose the remaining L-ledgers into complete implementation macros. Do not create speculative child issues ahead of that pass; existing justified functional work may proceed earlier through its real dependencies.
