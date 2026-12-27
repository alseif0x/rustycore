# Trusted linked modules

Issue #228 earned the source API; issue #229 makes independent module repositories
compilable into the server through an explicit, reproducible step.

The first source API (#228–#231) provided composition, typed configuration and the login
hook. `3.4.3` also ships source API 2, the [hook catalogue](#hook-catalogue-1444-first-wave),
`example.milestones`, guarded module SQL (`#1444`), and the completed `#583` stateful native
and operator-optional Core Wasm ABI v1 product (audited in `#153`; see
[modularity-and-ecs-plan.md](modularity-and-ecs-plan.md)).

## Trust model, stated plainly

These are **in-process trusted modules, not sandboxed plugins**. A module is compiled
into the server binary, runs with its full privileges, and requires a rebuild and
restart to change. There is no isolation boundary, no stable native ABI, and no hot
reload. Install only code you would merge.

What the API does prevent is *accidental* reach: `wow-module-api` is classified
`foundation` with an empty external allowlist, so a module cannot obtain a
`WorldSession`, `Player`, `Map`, database pool or packet writer through a type.

## Layout

```
modules/<checkout>/module.toml     operator-managed, untracked
modules.lock.toml                  generated record of what was composed
crates/world-modules/              generated compositor crate
tools/modules/compose.py           sync | check
tools/modules/fixtures/            copyable example module
tools/modules/examples/milestones/  example.milestones: the source API 2 example (#1444)
```

## `module.toml`

```toml
[module]
id = "example.greeter"          # lowercase [a-z0-9_.], starts with a letter
version = "1.0.0"
display_name = "Example Greeter"
order = 0                       # optional; operator composition order

[build]
package = "example-greeter"     # the Cargo package this checkout provides
crate_path = "."                # relative to this manifest, must stay inside it
registrar = "example_greeter::register"

[compatibility]
source_api = "1"
```

## Composing

```bash
python3 tools/modules/compose.py sync     # regenerate lock + compositor
PROTOC=/home/ubuntu/.local/protoc/bin/protoc cargo build -p world-modules  # composed server
python3 tools/modules/compose.py check    # CI: fail if the tree drifted
```

`sync` is an **explicit operator step**. The build never runs it or the module manager's
Git installation/update workflow; no compositor `build.rs` discovers or rewrites the
source tree implicitly. Ordinary dependency downloads still follow Cargo's configuration.

The compositor invokes registrars in the operator's `order`, then module id
(`tools/modules/compose.py::ordered` / `render_main`). Hook callbacks of every family instead
run in `ModuleId` order, because `ModuleRegistry` stores modules in a `BTreeMap`. These are two
distinct deterministic orders, neither inferred from linker inventory: `modules.lock.toml`'s
`enabled_order` records that registration order, and module SQL (#1444 H6) is applied in it
(then by version); it never sets callback order. Operator composition order does not set
callback order; a pre-decision family states its own composition rule (for `chat.message`, the
first `Deny` wins and `ReplaceText` chains in `ModuleId` order).

## What the compositor refuses before compiling

- an id, version, package, crate path or registrar that fails its format rule;
- a `crate_path` that escapes the module checkout;
- a duplicate module id or duplicate Cargo package across checkouts;
- a `source_api` this server does not provide;
- a module crate with a normal dependency (`[dependencies]` or `[target.*.dependencies]`) on
  any server workspace crate other than `wow-module-api`, whether by name, by a `path` into
  the server tree or by `workspace = true`, including through a helper crate inside the module
  checkout (#1445, ADR-002). It does not follow a path dependency that leaves both the checkout
  and the server tree: native modules are trusted code, and this rule guards against accidental
  coupling to server internals, not against a deliberate workaround. `wow-module-api` re-exports `ObjectGuid`, so neither a module nor
  its tests need `wow-core`; development dependencies are not checked.
  `tools/modules/fixtures/forbidden_dependency/` is the refusal fixture.

## `modules.lock.toml`

Records identity, version, package, source path, requested ref, resolved commit,
registrar, source API, enabled order and a content digest for every composed module,
plus its SQL record (below). It holds no credentials and no URLs with secrets.

## Module SQL (#1444 H6)

A module that needs tables ships `data/sql/manifest.toml`:

```toml
format = 1
min_core_schema = "2026.08.02.00"   # a core migration version this module builds on

[[migrations]]
database = "characters"              # characters or world only
version = "2026.10.21.00"            # dot-separated numbers, unique per database
description = "per-character milestone counts"
file = "characters/2026_10_21_00_counts.sql"   # relative to data/sql

[[purge]]                            # reviewed DROP scripts, run only by an explicit purge
database = "characters"
file = "purge/characters.sql"
```

Owner decisions (2026-10-21, recorded on #1444):

- **Scope.** A module changes only `characters` and `world`, and there only its own tables,
  named `mod_<id with . as _>_…` (`example.milestones` → `mod_example_milestones_`). No
  ALTER or DML on core tables; `auth` and `hotfixes` are closed to modules for now. Two
  modules may not share a prefix.
- **Record.** `compose.py sync` validates the manifest (files exist inside `data/sql`,
  `min_core_schema` is a version this core's migration manifest reaches) and records it in the
  lock: `[module.sql]` with `min_core_schema` and `source`, one `[[module.sql.migration]]` per
  file with its SHA-256 (CRLF normalized, as `rustycore-db` hashes), and `[[module.sql.purge]]`.
- **Immutable.** A migration recorded in the lock keeps its checksum and may not be dropped
  from the manifest: `sync`/`check` refuse a change, and the startup check refuses applied
  history whose checksum differs. A fix is a new migration file.
- **Namespace.** Module history lives in the same `rustycore_schema_history` table, with
  `component = "module:<id>"`.
- **Embedded.** When any module has SQL or a tombstone exists, the generated compositor calls
  `world_server::run_with_composition(args, modules, include_str!("../../../modules.lock.toml"))`.
  The startup check (`ModuleSchema::from_lock` + `MigrationManifest::with_module_schema`) then
  treats a composed module's migrations as `active` — the server refuses to start while one is
  pending — and a tombstoned module's as `archived`: its history is accepted with its
  checksums and nothing is required. The plain `world-server` binary and a zero-module
  composition accept no module history; their compositor is unchanged.
- **Removal keeps data.** A removed module leaves a tombstone in the lock: a block after the line
  `# --- tombstones: written by rustycore-db module remove; …` holding `[[tombstone]]` entries
  shaped like `[[module]]` ones. `compose.py` keeps that block byte for byte and refuses to
  drop a module whose SQL is in the lock unless it is tombstoned. A re-installed module must
  continue its tombstoned history. Removal never deletes data; a separate explicit purge runs
  the module's reviewed DROP scripts.
- **Static guard.** `compose.py` (`tools/modules/module_sql.py`) at sync and `rustycore-db`
  (`wow_database::migration::module_sql`) before applying or purging check every statement, with
  comments removed and strings emptied (`--` is a comment only before whitespace, as in MariaDB;
  backslash escapes are assumed, which holds because `SET` is refused):
  - migrations may `CREATE TABLE` the module's tables with columns first and then only the
    options `ENGINE` (InnoDB, Aria, MyISAM, MEMORY), `[DEFAULT] CHARSET`/`CHARACTER SET`,
    `COLLATE`, `COMMENT`, `AUTO_INCREMENT`, `ROW_FORMAT`; `ALTER TABLE` them with only
    `ADD`/`DROP`/`MODIFY`/`CHANGE`/`ALTER` clauses, the same options, and MariaDB's online-DDL
    clauses `ALGORITHM [=] {DEFAULT|INSTANT|NOCOPY|INPLACE|COPY}` and
    `LOCK [=] {DEFAULT|NONE|SHARED|EXCLUSIVE}`; `CREATE`/`DROP INDEX` on them; and
    `INSERT`/`REPLACE`/`UPDATE`/`DELETE` their rows without naming another table;
  - purge scripts may only `DROP TABLE IF EXISTS` them, so a retried purge is safe;
  - refused everywhere: qualified names, `SELECT`, `JOIN`, `RENAME`, `UNION`, partitions
    (`PARTITION`, `EXCHANGE`, `CONVERT TABLE`), `TABLESPACE`, `DATA`/`INDEX DIRECTORY`,
    `CONNECTION`, other engines, file I/O, sequences, side-effecting functions (`LOAD_FILE`,
    `GET_LOCK`, `RELEASE_LOCK`, `SLEEP`, `BENCHMARK`, …), executable `/*! */` comments, foreign
    keys to other tables and every other statement. The SQL splitter also skips backtick-quoted
    identifiers (including doubled `` `` `` escapes) so semicolons inside quoted identifiers do
    not split statements mid-identifier;
  - two modules may not have one table prefix inside the other (`mod_demo_` vs `mod_demo_x_`).
  Both guards are tested against the shared `tools/modules/sql_guard_vectors.json`.
- **Commands** (dry run unless `--yes`, which also requires `--config`), `rustycore-db module <apply|remove|purge> <id>`:
  - `apply` runs the composed module's pending migrations per database in version order. It
    tolerates only pending module migrations: it refuses while the schema has any other problem
    (checksum drift, incomplete rows, unknown history), while an earlier module in `enabled_order` has a
    pending migration, when `min_core_schema` is newer than the core manifest, when a file no
    longer matches its recorded checksum, or when the guard refuses it. Like `purge`, it checks
    every recorded file of both databases before it connects, and with `--yes` it dry-runs both
    databases before changing either, so the refusals that can be checked in advance (files,
    guard, core schema problems, `enabled_order`, `min_core_schema`) are found before
    `characters` changes (#1468). A runtime SQL error in `world`, or a concurrent change between
    the dry run and the write, can still leave `characters` applied; the incomplete history row
    then needs explicit repair. It holds the same
    advisory lock as `migrate`, and a failed statement leaves the row incomplete for explicit
    recovery, like a core migration.
  - `remove` keeps every table and history row. It copies the recorded files to
    `modules/.retired/<id>/data/sql` and writes the module's tombstone into the lock. Then
    `rustycore-module remove <id>` (which refuses before that step), `sync` and a rebuild.
  - `purge` (only for a tombstoned, no longer composed module) runs the retained, re-verified and
    guarded DROP scripts, deletes the module's history rows once none of its tables remain (so an
    interrupted purge can be rerun), then its tombstone and the retained copy. Run `sync`
    afterwards.
- **Tests** use a throwaway database (dropped automatically even on test failure or panic):
  the ignored `live_mariadb_module_apply_remove_and_purge` and
  `live_mariadb_example_milestones_sql_applies_and_purges` (`RUSTYCORE_DB_IT_USER`, `_HOST`,
  `_PORT`, `_PASS`, as the other `live_mariadb*` tests), run in CI by
  `.github/workflows/wow-database-live.yml`. Both `characters` module ITs serialize behind a
  shared `LIVE` mutex because MariaDB advisory locks (`GET_LOCK`) for the `characters`
  migration lock name are server-wide across databases. Never point them at a server database.
- **Core migrations stay separate.** `rustycore-db status|validate|migrate` read the lock
  (`--lock`, default `modules.lock.toml`) so module history is validated, but `migrate`
  applies core migrations only; module migrations are applied in `enabled_order`, then
  version, by the operator's explicit module command.

## The example module (#1444)

`tools/modules/examples/milestones/` (`example.milestones`, source API 2) uses the `player.login`,
`player.*`, `chat.*`, `world.*` and `creature.*` families together: a login greeting, a
configurable `level_message` on level milestones, a per-session count of rewarded quests, a self
message every `kill_milestone`-th kill (also logged on the next `world.update`), a `chat.message`
pre-decision that denies messages containing one of `blocked_words`, an optional world
announcement for level milestones queued from the player hook and sent by `world.update`, and a
creature death counter logged at shutdown. `enabled_hooks` declares its four `player.*` hooks, and
the `chat.*` family is registered only when a word is blocked. Its counters are in memory only;
its README lists the typed configuration and the state boundary. It also ships module SQL
(#1444 H6c): one `characters` migration creating `mod_example_milestones_counts` and its purge
script, which show the lifecycle below; nothing writes that table until #583 gives modules
durable state. Install it with
`rustycore-module install --path tools/modules/examples/milestones`, `sync`, and add
`modules/milestones` to the workspace members to build or test it; `test_rustycore_module.py`
checks that it installs and composes, and `tools/modules/check_sql_compositor.py` does exactly
that install/sync/member step, runs its tests and `cargo check -p world-modules` on the SQL-mode
compositor, and restores the checkout (`final` runs it for module-surface changes, #1468).

## The zero-module build is unchanged

With nothing under `modules/`, the compositor is a no-op that calls
`world_server::run_with_modules` with an empty registry, and `world-server`'s own
binary still calls `world_server::run`. That entry creates an empty registry; each World
adapter entry checks `registry.handles(<family>)` and returns before constructing a snapshot
or invoking callbacks, and the domain hook ports default to doing nothing.
This is the current zero-module source path, not fresh capture proof for every server action.

## The module manager

`tools/modules/rustycore-module` is the author/operator workflow. Every command is
non-interactive and never prompts, so a shell, a script or an agent drives it the same way.

| Command | Does |
|---|---|
| `new <id> [--template native\|native-v2\|rust-wasm\|c-wasm\|cpp-wasm\|wat-component\|native-cdylib] [--out-dir PATH]` | scaffold a native Rust (API 1/2), Core Wasm ABI v1 (Rust/C/C++), WIT Component Model, or Dynamic Native C-ABI v1 module |
| `build-wasm <target> [--out PATH]` | compile/stage a Core Wasm ABI v1 (Rust/C/C++) or WIT Component guest (`wasm-module.toml`) |
| `build-native <target> [--out PATH]` | compile a Dynamic Native C-ABI v1 `.so` shared library (`native-module.toml`) |
| `install --path P` / `--git URL [--ref R] [--commit C]` | register a checkout |
| `update <id-or-dir> [--ref R] [--commit C]` | fetch a Git checkout; select a revision when requested, rolling back on invalid manifests |
| `disable <id-or-dir>` / `enable <id-or-dir>` | toggle compositor registration without deleting the checkout or SQL history |
| `remove <id-or-dir>` | delete exactly one validated checkout |
| `list` | report installed modules |
| `sync` / `check` | regenerate, or verify without writing |
| `build` / `test` | cargo build/test the composed server |
| `doctor` | diagnose the installation |

Add `--json` to any command for machine-readable manager reports; manager errors go to stderr
as JSON carrying the same exit code. `build` and `test` also inherit Cargo's output, so their
entire stdout is not guaranteed to be a single JSON document.

### Exit codes

| Code | Meaning |
|---|---|
| 0 | success |
| 1 | usage or validation error |
| 2 | requested module not found |
| 3 | source or network error |
| 4 | refused: dirty or conflicting checkout |

### Safety

- Only `install` and `update` perform manager-controlled Git network operations. Cargo
  build/test may download dependencies and execute build scripts from the trusted source.
- Neither ever executes a script from the fetched repository: the manager clones or copies,
  reads `module.toml`, and stops.
- A rejected install leaves nothing behind — the partial checkout is removed.
- `update` refuses a checkout with local modifications rather than discarding them.
- `remove` resolves the id to exactly one validated checkout inside `modules/` and refuses any
  path that escapes it.
- The manager never runs SQL. Module SQL is recorded by `sync` and applied only through
  `rustycore-db` (see "Module SQL").

Git revision pins are stored inside `<checkout>/.git/rustycore-pin.json` (never modifying
tracked `module.toml`) and disabled state is stored in `modules/.disabled.json`, keeping
Git checkouts clean for `update` and `doctor`. `tools/modules/test_rustycore_module.py`
(`GitBackedLifecycleTests`) exercises pinned local-Git v1→v2 `install`, `update`,
`disable`, `enable`, `remove`, dirty-worktree refusal, invalid-commit rollback, and SQL
migration checksum immutability. Live server restart/DB-apply proof for an external module
upgrade remains part of the live-QA acceptance pass.

### The skeletons

`rustycore-module new <id> [--template ...]` scaffolds seven ready-to-build templates (inside `modules/<dir>` by default, or into any standalone external repository via `--out-dir <path>`):

- `native` (default, Source API 1): `module.toml`, `src/lib.rs` with `PlayerLoginModule`, focused `tests/hook.rs`, typed configuration example, and `data/sql/{characters,world}/`.
- `native-v2` (Source API 2): `module.toml` (`source_api = "2"`), `src/lib.rs` composing `PlayerLoginModule`, `PlayerModule` (`enabled_hooks`), and `XpPolicyModule` with validated typed config (`config.finish()?`), focused `tests/hook.rs`, and `data/sql/{characters,world}/`.
- `rust-wasm` (Core Wasm ABI v1): standalone `#![no_std]` Rust guest (`wasm-module.toml`, `src/lib.rs`) compiled with `rustycore-module build-wasm` (`rustc --target=wasm32-unknown-unknown`).
- `c-wasm` (Core Wasm ABI v1): standalone freestanding C guest (`wasm-module.toml`, `src/module.c`, vendored `include/rustycore_module_abi.h`) compiled with `rustycore-module build-wasm` (`clang --target=wasm32-unknown-unknown` + `wasm-ld`).
- `cpp-wasm` (Core Wasm ABI v1 C++20 SDK, `#99`): standalone freestanding C++20 guest (`wasm-module.toml`, `src/module.cpp`, vendored `include/rustycore_module_sdk.hpp` + `rustycore_module_abi.h`) compiled with `rustycore-module build-wasm` (`clang++ --target=wasm32-unknown-unknown -std=c++20` + `wasm-ld`).
- `wat-component` (Wasm Component Model / WIT, `#99`): standalone WIT guest (`wasm-module.toml`, `wit/rustycore-module.wit`, `src/component.wat`) implementing `rustycore:module/gameplay-module@0.1.0` with strict `rustycore:module/host@0.1.0` import allowlisting and zero external compiler dependencies.
- `native-cdylib` (Dynamic Native C-ABI v1 `.so`, `#99`): standalone trusted in-process C/C++ shared library (`native-module.toml`, `include/rustycore_native_abi.h`, `src/module.c`) compiled with `rustycore-module build-native` (`clang -shared -fPIC`) for binary ABI versioning and restart-free hot-reload without rebuilding `world-server`.

Non-linked guest projects use `wasm-module.toml` or `native-module.toml` rather than `module.toml`, so placing them under `modules/` keeps native `compose.py sync/check` completely neutral.

## Typed configuration

Options are namespaced by validated `ModuleId`, so two modules cannot collide on a key.

```toml
# module.toml — immutable package defaults, shipped with the module
[config]
enabled = true
welcome_text = "Example Greeter is installed."
```

```toml
# conf/modules/example.greeter.toml — operator overrides, outside the module repository
welcome_text = "Welcome to our realm!"
```

The override path is outside the checkout so module source updates do not replace that file.
Keep credentials out of module repositories and embedded options: composition writes typed
configuration into generated source/binaries, which are not secret storage. A separate path
does not itself guarantee that configuration values contain no secrets.

`sync` merges defaults with overrides, validates them, and **embeds the typed result** in the
generated compositor. A module therefore reads its configuration exactly once, at registration:
no callback touches a file, and there is no live reload to race against.

In the current skeleton, `enabled` is interpreted by the module itself: it suppresses the
greeting but does not prevent registration. It is not a host-managed disable/unload contract.
Changing embedded configuration requires sync, rebuild and restart.

### Validation happens before activation

A module takes the options it knows about and calls `finish()`. Anything left over is an
operator typo and fails registration, so a misspelled key is never silently ignored. Wrong types
and values the type system cannot express — a blank string, a negative count — are refused the
same way. A module that refuses its configuration is **not registered**, so an invalid value is
caught at startup rather than at a player's login.

### Digest

Every module's exact configuration has a deterministic digest, recorded in `modules.lock.toml`
and reported by `list` and `doctor`. It is computed identically on both sides — the Rust
`ModuleConfig::digest` and `compose.py` pin the same literals in their tests — so the lock always
describes what the module will actually see. Insertion order does not affect it, and the digest
is fixed at construction so it still describes what the module was *given* after it has read
its options.

## Source API compatibility

`module.toml` declares the `source_api` it was written against. Composition refuses anything this
server does not provide, with an actionable message, before a single line is compiled:

```
modules/incompatible_api/module.toml: source_api '3' is not supported;
this server provides ['1', '2']. Update the module or pin an older server.
```

`wow_module_api::SOURCE_API` and `COMPATIBLE_SOURCE_APIS` are the Rust side of the same
numbers; `test_rustycore_module.py` asserts the composer agrees with them.

## Source API 2: hook families, ports and the World adapter (#1445)

API 2 is **additive**. An API 1 module (the skeleton, `register_player_login_module`,
`PlayerLoginSnapshot` built with a struct literal, an exhaustive match on `PlayerLoginEffect`)
compiles and runs unchanged; the server records `source_api = "2"` and each module keeps its own.

**Registry by capability.** A module registers one `ModuleHooks` set with `register_module`,
offering one `Arc` per hook family it implements, so one value can serve several families and
keep one in-memory state. `register_player_login_module` is that call with only `player.login`.
A set with no family is refused. Families follow AzerothCore's script classes
(`src/server/game/Scripting/ScriptDefines/*.h`); `HookFamily` names them and
`registry.handles(family)` lets an owner skip building a snapshot nobody receives.

**Contract shape.** `wow-module-api` re-exports `ObjectGuid`, so a module names every type it
needs through that one crate. Snapshots are owned copies; API 2 snapshots are `#[non_exhaustive]` with a
constructor, so fields can be added without breaking modules. Effects are per family and
validated as one batch, all or nothing (`EffectBatch`). Confirmed-result hooks return
`NotificationEffect::SendSystemMessageSelf`; the pre-decision type `ChatDecision`
(`Allow`/`Deny`/`ReplaceText`) is declared for `chat.message`.

**Failure isolation.** Each callback runs under `catch_unwind` with `AssertUnwindSafe`: what a
panicking callback queued is discarded, and the module is disabled for every family for the rest
of the process (`HookOutcome::disabled`, `registry.is_disabled`). The other modules' batch still
applies. Native modules are trusted code; this is isolation from bugs, not a sandbox. It needs
unwinding panics, so no workspace profile may set `panic = "abort"` (a `wow-module-api` test
checks it). `world-server` registers `wow_module_api::module_callback_in_progress` with the
`wow-logging` panic hook, which then logs such a panic as contained instead of
`Trinity::Fatal`-like.

**Ports, not dependencies.** Domain crates never depend on `wow-module-api`. A hook point is a
provided method on the domain's existing host trait with an empty default body, taking a plain
domain event (for login, `ContinueLoginHostLikeCpp::player_login_hook_like_cpp` with
`PlayerLoginHookEventLikeCpp`). Where building the event costs anything (canonical Player reads
take the map lock), the port has a provided interest query too
(`player_login_hook_wanted_like_cpp`, default `false`, answered by the World from
`registry.handles`), so a zero-module server builds nothing. `WorldSession` overrides the port and calls the World adapter,
`crates/wow-world/src/session/module_hooks.rs`, the one place that converts the event to the
public snapshot, dispatches and applies the validated effects through the canonical owner. Test
hosts implement nothing. No `wow-world*` dependency edge is added, so `wow_world_closure.py` and
`dependency-policy.json` are unchanged; `wow-world-application`, `wow-world-lifecycle` and
`wow-world-core` no longer depend on the module API at all.

**Registry ownership.** The compositor's `Arc<ModuleRegistry>` is process-owned and immutable.
The session factory installs the same `Arc` the dispatch catalogs carry into each session once,
through `WorldSession::install_module_hooks_like_cpp` (a second install is refused and asserted
in debug builds); it replaces the former test-only
`SessionCore::module_registry_like_cpp`. Nothing else is installed into the session this way.

**Ordering and locks.** A port is called where C++ calls `sScriptMgr`, after the transition and
its persistence boundary (#169), and never with a split borrow, map guard, money guard or
respawn-order guard held, nor across an `.await` with a guard. World and map hooks dispatch from
`world-server` after the map lock is released. Modules never mutate the player spell map (#754):
no effect can.

`tools/modules/fixtures/incompatible_api/` is that fixture, and `doctor --json` reports
`supported_source_apis` alongside each module's own.

## Hook catalogue (#1444 first wave)

Every hook below is a confirmed-result notification unless marked otherwise. Each one is raised
after its transition and that transition's persistence boundary, exactly once, never under a
map, money or respawn-order guard, and only when the port's interest query says a module wants
it: `registry.handles_player_hook(<hook>)` for a `player.*` hook (AzerothCore
`CALL_ENABLED_HOOKS`; a module declares its hooks with `PlayerModule::enabled_hooks`, every hook
by default), `registry.handles(<family>)` for the others. `player.creature_kill` and
`player.spell_cast` are **non-persistent observations**: they report an in-memory transition
(the death state, a cast sent to the client) that has no persistence boundary of its own, not a
durable or committed result.

| Hook | Family / method | AzerothCore | RustyCore call site | Effects |
|---|---|---|---|---|
| `player.login` | `PlayerLoginModule::on_player_login` | `PlayerScript.h:332`, `CharacterHandler.cpp:1136` | `wow-world-application` `continue_login/login.rs`, last step, after `mark_player_online` | self message |
| `player.logout` | `PlayerModule::on_logout` | `PlayerScript.h:338`, `WorldSession.cpp:828` | `wow-world-application` `session_lifecycle/finalization.rs`, `Retirement` step: after `CharacterSave` and the offline marks, after the registry cleanup, before the map removal | none (session closing) |
| `player.level_changed` | `PlayerModule::on_level_changed` | `PlayerScript.h:263`, `Player.cpp:2585` | `wow-world-quest` `quest/reward/xp_grants.rs` `give_xp_like_cpp`, once per level gained (TrinityCore `Player.cpp:2231-2236`), only after the XP save applied | self message |
| `player.money_changed` | `PlayerModule::on_money_changed` | `PlayerScript.h:282`, `Player.cpp:11688` | `wow-world-quest` `quest/objectives.rs`, the post-commit `MoneyChanged` drain every money path feeds (outside the exclusive money fence); a quest reward raises its own, see below | self message; the amount cannot be changed (#583) |
| `player.quest_accepted` | `PlayerModule::on_quest_accepted` | `PlayerScript.h:750`, `PlayerQuest.cpp:426` | `wow-world-quest` `quest_session/accept_handlers.rs`, quest giver and shared-quest confirmation (after its source-item step, TrinityCore `Player.cpp:14436`), only once the status save applied or a completion reward committed it | self message |
| `player.quest_rewarded` | `PlayerModule::on_quest_rewarded` | `PlayerScript.h:245`, `PlayerQuest.cpp:903` | `wow-world-quest` `quest/reward/coordinator.rs`, last step of the reward, after its single commit, the reward XP's level hooks and the reward's own money hook (AzerothCore order: `GiveXP`, `ModifyMoney`, `OnPlayerCompleteQuest`); carries the committed balances and the offered XP | self message |
| `player.creature_kill` | `PlayerModule::on_creature_kill` | `PlayerScript.h:254`, `Unit.cpp:14298`; TrinityCore `Unit.cpp:10755` (`OnCreatureKill`) | `wow-world-entities` `creature_kill_session.rs`, the kill completion every player kill ends in (spell damage at once, map-tick melee through the session's pending-kill queue): once per `setDeathState(JUST_DIED)`, after the map lock of that transition is released, only for the session's own player | self message; non-persistent observation |
| `player.spell_cast` | `PlayerModule::on_spell_cast` | `PlayerScript.h:326`, `Spell.cpp:3825`; TrinityCore `Spell.cpp:3671` | `wow-world-spell` `execution_session/execution.rs`, the only player `SMSG_SPELL_GO` producer: once per cast with the player as caster, after the SPELL_GO and before the effects; `triggered` is C++ `TRIGGERED_IGNORE_GCD`, the one trigger flag represented (every `CastSpell(..., true)` carries it) | self message; nothing can change spells or auras (#754); non-persistent observation |
| `item.equipped` | `PlayerModule::on_equip` | `PlayerScript.h:416`, `PlayerStorage.cpp:2940` | `wow-world-inventory` `item_session`: equip into an empty slot (`moves.rs`), a real swap (`real_swap.rs`, once per item that lands in an equipment position) and the child equip, after the inventory transaction committed and the position changed | self message |
| `player.loot_item` | `PlayerModule::on_loot_item` | `PlayerScript.h:431`, `Player.cpp:13918` | `wow-world-loot-ops` `loot_handlers/item.rs`, a directly looted item once durably stored, raised after the request's loot-removed notifications; roll winners and master-loot recipients are deliberately not reported, for AzerothCore parity: it raises `OnPlayerLootItem` only at the end of `StoreLootItem` (`Player.cpp:13918`) and other hooks for rolls and master loot (`Group.cpp:1652/1736`) | self message |
| `player.loot_money` | `PlayerModule::on_loot_money` | `LootScript.h:44`, `LootHandler.cpp:273` | `wow-world-loot-ops` `session_loot/handlers/money.rs`, once for the looter after the group fanout committed (`money` is the whole `loot->gold`, `share` what the looter received), or after an item's money was durably applied; on the creature/GameObject path a repeated request on an emptied loot reports 0, as AzerothCore does; the item-held loot path raises nothing on a repeat | self message |
| `chat.message` (**pre-decision**) | `ChatModule::on_chat_message` | `PlayerScript.h:657-709` (`OnPlayerCanUseChat`); TrinityCore `PlayerScript::OnChat` | `wow-world-social` `chat_handlers`: say, yell, free-text emote, party, raid, raid warning, instance chat and whisper, after every C++ check (language, mute, flood, length, `ValidateMessage`, links, GM silence, alive, level; group resolved; whisper receiver found), right before the send | `ChatDecision`: `Allow`, `Deny`, `ReplaceText` |
| `world.config_loaded` | `WorldModule::on_config_loaded` | `WorldScript.h:53`, `World.cpp:300` (`OnAfterConfigLoad(false)`) | `world-server` `app.rs`, `WorldModuleHooksLikeCpp::after_config_load_like_cpp`, after the databases are started, the online accounts cleared and the realm marked offline, before the realm list is read (C++ reaches `LoadConfigSettings` only after `StartDB`); `reload` is always `false` (no reload exists) | log, world announcement |
| `world.startup` | `WorldModule::on_startup` | `WorldScript.h:74`, `Main.cpp:395` (TrinityCore `Main.cpp:413`) | `world-server` `app.rs`, after both listeners are bound and the realm is marked online, beside the internal `on_startup_like_cpp`; the already spawned map loop dispatches no `world.update` before it | log, world announcement |
| `world.update` | `WorldModule::on_update` | `WorldScript.h:71`, `World.cpp:1342` (TrinityCore `World.cpp:2862`) | `world-server` `runtime/map/update_loop.rs`, once per completed canonical tick, at its end, after the map manager, spawn metadata and respawn-order guards were released and after game events; only after `world.startup`; `diff_ms` is the time since the previous dispatch | log, world announcement; 5 ms budget per module, throttled warning and per-module metric |
| `world.shutdown` | `WorldModule::on_shutdown` | `WorldScript.h:77`, `Main.cpp:419` (TrinityCore `Main.cpp:440`) | `world-server` `app.rs`, after the session flush and the respawn-writer drain, beside the internal `on_shutdown_like_cpp`, before the realm is marked offline. C++ runs it before `KickAll`/`UpdateSessions(1)`/`StopNetwork`; RustyCore's later point is an intentional deviation, so no module runs while sessions are still being finalized | log, world announcement |
| `creature.added_to_world` | `CreatureModule::on_added_to_world` | `AllCreatureScript.h:43` (`OnCreatureAddWorld`, `Creature::AddToWorld`) | recorded directly into `wow-map`'s per-map lifecycle event buffer where the creature enters its map: `wow-map` `add_map_object_record_to_map_like_cpp` (grid load, respawn, spawn-group, game-event, summons, and direct map adds) and `wow-world-entities` `creature_registry.rs` (canonical incarnation admission); drained by `world-server` from `MapManager` before releasing the tick's and game-event's guards (`runtime/map/update_loop.rs`) and dispatched after every guard is released; non-persistent observation | log, world announcement |
| `creature.died` | `CreatureModule::on_died` | `UnitScript.h:111` (`OnUnitDeath`, raised from `Unit::Kill`, `Unit.cpp:14307`) | `wow-entities` `Creature::set_kill_death_state_runtime_like_cpp`, the kill's transition from alive into `JUST_DIED` (player melee and spells, creature melee and damage share), recorded into `wow-map`'s per-map lifecycle event buffer at the kill transition (`return_lent_creature_like_cpp`, creature melee/reflect/share transitions, and `remove_map_object` before removal); a forced despawn, `DisappearAndDie` or forced respawn raises nothing, as in AzerothCore; pets are not creatures here and are not reported; drained and dispatched like `added_to_world`, exactly once per transition; the killer is not reported (see `player.creature_kill`); non-persistent observation | log, world announcement |

An operation that runs on the session host raises its hook through a provided host-trait method;
one that runs inside a borrowed context (`QuestRewardCx` and the objective drain on it) raises it
through the `QuestModuleHookPortLikeCpp` the World hands the context. Both reach the same World
adapter. A quest that completes and auto-rewards on accept reports `quest_rewarded` before
`quest_accepted`, because the accept only becomes durable through that reward's commit. A hook
whose persistence failed or is unknown is not raised: modules only observe durable results.
The reward's hooks run at the end of the reward future: if that future is cancelled after the
commit, its `money_changed` and `quest_rewarded` are lost together (the reward itself stays
committed); modules must not treat a missing notification as a missing reward.

**World family (#1444 H2).** `world.*` hooks have no session. `world-server`
`module_hooks.rs` (`WorldModuleHooksLikeCpp`) dispatches them on the composition root's own
tasks, asks `registry.handles(World)` first, and applies `WorldEffect`s: `Log` writes one line
attributed to the module; `AnnounceWorld` is the port of C++ `World::SendWorldText`
(`World.cpp:2982`): each non-empty line (TrinityCore `LineFromMessage` skips empty ones) as a
`CHAT_MSG_SYSTEM` to every registered session whose player is in the world
(`PlayerRegistry::in_world_registrations_like_cpp`), addressed with the realm's virtual address
(`virtual_realm_address_like_cpp`, the formula the sessions use). Texts follow the system-message
rules, and one dispatch sends at most 8 lines across its announcements; the rest is cut and logged,
so a module cannot fill the players' socket queues. `world.update` runs on the map loop: each
module's callback is timed apart from effect application against a 5 ms budget, the first
overrun of each module is logged at once and later ones are summarized every 10 s, and calls,
total, maximum and overruns are kept per module. A tick the loop skips (map timer not passed,
barrier held, abandoned tick, shutdown, or before `world.startup`) dispatches nothing, and the
next dispatch's `diff_ms` covers it.

**Creature family (#1444 H3b, #1462).** `creature.*` hooks have no session; their effects are the
`world.*` ones. Every map-add path (`wow-map` `add_map_object_record_to_map_like_cpp` — covering
grid loads, respawns, spawn groups, game events, summons, and direct map adds — plus
`wow-world-entities` canonical incarnation admission) and every kill transition into `JUST_DIED`
records a plain `wow-map` lifecycle event directly into that map's buffer (flushed into
`MapManager` if a map is destroyed or unloaded before drain), independent of the map's update
selection or player proximity. Thus creatures added and removed between ticks, game-event or
spawn-group creatures in unvisited cells, and creatures that leave the update selection before a
tick are all reported exactly once. `wow-map` does not depend on `wow-module-api`; the composition
root enables recording at startup only when a linked module handles `HookFamily::Creature` (so the
zero-module path allocates and buffers nothing), drains `MapManager` before releasing the tick and
game-event map guards, and dispatches outside every guard before `world.update`. Effect warnings of
the per-tick hooks (`world.update`, `creature.*`), such as a rejected
batch or an announcement cut at the line cap, go through the same throttle as the budget
warning: the first is logged, later ones are summarized every 10 s with the suppressed count.

**Combat hooks (#1444 H3).** Both are non-persistent observations (see above).
`player.spell_cast` is raised once the cast is visible (`SMSG_SPELL_GO` sent) and before its
effects apply; a notification observes a cast that already happened, so the module's message
follows the SPELL_GO. A cast that fails before SPELL_GO (cast checks, targets, power) raises
nothing. This differs from AzerothCore, which calls `OnPlayerSpellCast` at the start of
`Spell::_cast` (`Spell.cpp:3825`), before its `CheckCast` (`Spell.cpp:3851`), so a C++ module
also sees casts that then fail. Creature and GameObject casts on the map tick raise nothing. A group kill
reports only the killing player (the group reward fanout is not ported).

**Chat pre-decision (#1444 H4).** `chat.message` is the first hook that can change what happens.
`HookFamily::Chat` is a family of its own, so a server whose modules ignore chat builds nothing
per message. The chat handlers run in a borrowed context, so the World lends it a
`ChatModuleHookPortLikeCpp`. Decisions compose in `ModuleId` order: each module sees the text the
previous ones left, the first `Deny` drops the message, and a panicking module is disabled with
its decision discarded. A replaced text goes through the client-text rules again (511 bytes,
`ValidateMessage`, emptiness, hyperlink shape); one that fails them drops the message rather than
fall back to the text a module wanted replaced, and a module-inserted link never kicks the
sender. Guild and officer chat, channels, AFK/DND replies and addon messages are not offered:
guild chat and channel broadcast are not ported, and in C++ a veto after the AFK/DND toggle has
no effect. A whisper is reported with `LANG_UNIVERSAL`, as AzerothCore `Player::Whisper` passes it
(`Player.cpp:9667-9671`).

**Security consequence: chat filtering fails open.** A chat module that panics is disabled for the
rest of the process, like any module, and its decision is discarded. A module used as a
profanity or spam filter therefore stops filtering after its first panic, and messages are sent
unfiltered from then on (the disable is logged). A filter that must fail closed is out of scope
until #583.

**Equip hook coverage (#1444 H4).** `item.equipped` is raised only by the equip handlers (empty
slot, real swap, child equip). Unlike AzerothCore, it is not raised for the equipment loaded at
login (`QuickEquipItem` in `_LoadInventory`, `PlayerStorage.cpp:6008`), for a stack merged into an
equipped stack (`PlayerStorage.cpp:2932`), or for a new character's starting outfit
(`Player.cpp:724`).

## Shipped stateful module surface (`#583` M0–M4 under `#99`)

The [modularity and ECS plan](modularity-and-ecs-plan.md) keeps external extension contracts
independent of private runtime storage. `#99` owns the wider module ecosystem. `#578`, `#133`,
`#584`, and `#583` are delivered on `3.4.3`; `#153` owns the independent terminal audit.

### Delivered extension contracts (`#583` M0–M3)

Three capability classes are implemented and verified through real modules without exposing
Session/Map internals, entity guards, SQL connections, ECS handles, or packet writers:

- **Pre-decision policies:** typed allow/deny/modify results applied at a named point before
  the canonical transition (`chat.message`, `xp.policy` wired into C++ `Player::GiveXP`), with
  deterministic `ModuleId` ordering, explicit conflict rejection (`ExclusivePolicyConflict`),
  trace reporting, and panic isolation.
- **Behavior capabilities & encounter reentry:** host-mediated `EncounterHost` (owned canonically
  by `ModuleRegistry` sharing `ModuleRuntimeHost`, clock-advanced on `world.update` when timers
  are active, and timer/state-cleaned on `EncounterReset` and `MapInstanceDestroyed`) supporting
  read-after-action state, synchronous `JustSummoned` reentry without live mutable borrows,
  reentry-depth and per-step action bounds, and partial-effect preservation on summon failure.
- **Confirmed-result notifications:** immutable observations after the relevant transition
  and persistence boundary (`world.*`, `player.*`, `creature.*`, `item.equipped`), never a veto
  after commit.

Zero optional modules preserve exact base-server behavior and required first-party scripts;
optional custom rules have their own explicit contract and cannot bypass core identity,
economy, or transaction invariants.

### Shipped execution product — native Rust and operator-optional Wasm (`#583` M4)

First-party and custom modules share the same extension contract (`wow-module-api`); provenance
does not select an executor or make native code isolated.

- **Native Rust (default):** independent crates, explicit composition/build/restart via
  `tools/modules/rustycore-module` (`install`/`update` with `.git/rustycore-pin.json` and rollback,
  `disable`/`enable`, `remove`, `sync`) and `rustycore-db module apply/remove/purge`.
- **Wasmtime / Core Wasm (operator-optional, ADR-002 reconciled to Core Wasm ABI v1):**
  `crates/wow-module-wasm` ships a versioned Core Wasm ABI v1 (`CORE_WASM_ABI_VERSION = 1`,
  C header `crates/wow-module-wasm/include/rustycore_module_abi.h`), strict import allowlist (no ambient filesystem,
  network, WASI, or DB access), deterministic fuel/memory/action/payload limits, and trap
  isolation. Both a real `rustc` `wasm32-unknown-unknown` guest and a real `clang`/`wasm-ld`
  C guest pass ABI v1 conformance and live 3-executor composition alongside native modules;
  broader language support, Component Model/WIT, and hot-reload remain outside `#583` under `#99`.
- **Shared runtime & portability:** `ModuleRegistry`, `EncounterHost`, and CLI-loaded Wasm
  guests share one canonical `ModuleRuntimeHost` (`StateFormatVersion`, optimistic CAS
  `StateRevision` rejecting stale outer writes after nested callbacks, incarnation fencing,
  and idempotent `RewardReceiptLedger` backed by `MariaDbModuleStateRepository` InnoDB tables).
  Duplicate `ModuleId` across native and Wasm executors and incompatible `NativeOnly -> Wasm`
  state-format switches reject fail-closed before startup with existing state/history retained.
- **Artifact lifecycle:** native-only builds remain 100% free of Wasmtime; Wasm-enabled
  `world-modules --features wasm-modules` loads/replaces/disables/re-enables Core Wasm artifacts
  across restarts via `--wasm-module <id>=<path>` without rebuilding core (no implicit hot reload).

`hecs` remains reserved as a private runtime choice only when earned by measured storage work;
neither execution adapter depends publicly on `hecs`.

### State, persistence and removal

Module-owned state uses host-managed namespaces (`ModuleId`), declared scopes (`Character`,
`Account`, `MapInstance`, `Encounter`, `Incarnation`), `StateFormatVersion`, and explicit
lifecycle disposal (`PlayerLogout`, `EncounterReset`, `MapInstanceDestroyed`, `ServerShutdown`
dispose ephemeral scopes while preserving durable `Character`/`Account` state).

Rewards and module durable receipts share an idempotent commit/recovery contract
(`MariaDbModuleStateRepository` verified across real cross-process InnoDB restarts in
`wow-database --test module_durable_state_and_receipts`), preserving logical receipt identity
across retries, new incarnations, and upgrades while fencing `UnknownCommit`.

Module migrations extend `rustycore-db` (`module:<id>` component history, immutable checksums,
embedded lock, `remove` tombstone retaining tables as `archived`, explicit `purge --yes` for
destructive cleanup). **Disable is not purge:** deactivating callbacks or removing module code
never implicitly drops tables or history.

### Verification summary (`#583` acceptance)

Verified on `3.4.3` (see [STATE.md](../migration/STATE.md) for exact SHAs, packet hashes, and logs):
- `wow-module-api` (`52/52`), `wow-module-wasm` (`5/5` unit + `5/5` conformance with real `rustc`
  and `Ubuntu clang 18.1.3`/`wasm-ld` guests), `tools/modules` (`48/48`), `check_sql_compositor.py`
  (`example.milestones` `11/11`), and `wow-database --test module_durable_state_and_receipts`
  (cross-process disposable MariaDB restart).
- Live `qa_*` production QA running `world-modules --features wasm-modules` with Native
  `example.milestones` + Rust Wasm (`*150%` XP) + Clang C Wasm (`+25` XP): duplicate-ID rejection,
  `rustycore-db module apply/remove/purge` lifecycle, `verify_milestones_live.py` (chat veto,
  Quest 783 `40 -> 85` XP + level-up `1 -> 2`, chat control), and a real Windows x64 `3.4.3.54261`
  client session (Northshire Valley 60.0 FPS, all 3 greetings, wolf melee kill, Wasm Kill XP
  `25 -> 62` persisted on `/logout`, Native `on_creature_kill`/`on_died`/`on_update`/`on_shutdown`).

### Operator-optional Wasm execution (#583 M4)

`world-modules` keeps native-only builds free of Wasmtime by default. Operators who opt in build with `cargo build -p world-modules --features wasm-modules` and load Core Wasm ABI v1 artifacts into the same production `ModuleRegistry` before startup via repeatable `--wasm-module <module.id>=<path.wasm>` (with optional `--wasm-fuel <u64>` and `--wasm-memory-bytes <usize>`). `wow_module_wasm::extract_and_load_cli_modules` validates every artifact (ABI version, capabilities, strict import allowlist, and duplicate `ModuleId` rejection across both native and Wasm executors) before `world_server::run_with_modules` / `run_with_composition` starts, passing all remaining server flags through unchanged.

## ADR-002 reconciliation and `world-modules` boundary (`#99`)

Two historical `#99` checklist notes are formally resolved on `3.4.3`:

1. **ADR-002 ratified to Core Wasm ABI v1:** The earlier ADR-002 draft mentioned Wasmtime with Component Model/WIT. On `3.4.3`, ADR-002 is reconciled to the shipped **Core Wasm ABI v1** (`crates/wow-module-wasm`, `CORE_WASM_ABI_VERSION = 1`, C header `crates/wow-module-wasm/include/rustycore_module_abi.h`), which gives deterministic fuel/memory/action bounds, strict import allowlisting (no ambient WASI/FS/network/SQL), and verified multi-language Rust (`rustc wasm32-unknown-unknown`) + C (`clang`/`wasm-ld`) guest parity without pulling in Component Model/WIT machinery. WIT/Component Model remains explicitly deferred to future post-`3.4.3` ecosystem work.
2. **`crates/world-modules` -> `world-server` composition boundary:** `crates/world-modules/Cargo.toml` intentionally depends on `world-server` to invoke `world_server::run_with_modules` / `world_server::run_with_composition`. Both crates belong to the `"composition"` category in `tools/architecture/dependency-policy.json` (which permits `composition -> composition`), and `#153` audited and closed the workspace dependency policy with **0 workspace exceptions** and **0 external exceptions** (see [audit-153-terminal-report.md](audit-153-terminal-report.md)). External modules themselves remain strictly forbidden from depending on `world-server` or any server crate other than `wow-module-api` (`compose.py::reject_server_dependencies`).

## End-to-end authoring guide (`#99`)

### 1. Native Rust module (Source API 2)

```bash
python3 tools/modules/rustycore-module new my.seasonal --template native-v2
# Add "modules/my_seasonal" to [workspace].members in Cargo.toml, then:
python3 tools/modules/rustycore-module sync
python3 tools/modules/rustycore-module check
PROTOC=/home/ubuntu/.local/protoc/bin/protoc python3 tools/modules/rustycore-module test
PROTOC=/home/ubuntu/.local/protoc/bin/protoc python3 tools/modules/rustycore-module build
```

Use `--out-dir /path/to/repo` to scaffold a standalone Git repository outside `modules/` and install it later with `rustycore-module install --git <url> --commit <sha>`.

### 2. Core Wasm ABI v1 guest (Rust or C)

```bash
# Scaffold a Rust or C Core Wasm guest (or pass --out-dir for a standalone repo)
python3 tools/modules/rustycore-module new my.rust_xp --template rust-wasm
python3 tools/modules/rustycore-module new my.c_xp --template c-wasm

# Compile to binary .wasm artifacts (verified against \0asm magic + SHA-256)
python3 tools/modules/rustycore-module build-wasm my_rust_xp
python3 tools/modules/rustycore-module build-wasm my_c_xp

# Build the Wasm-enabled server once and load/upgrade .wasm artifacts across restarts
PROTOC=/home/ubuntu/.local/protoc/bin/protoc cargo build -p world-modules --features wasm-modules
./target/debug/world-modules \
  --wasm-module my.rust_xp=modules/my_rust_xp/dist/my_rust_xp.wasm \
  --wasm-module my.c_xp=modules/my_c_xp/dist/my_c_xp.wasm \
  --config-dir /path/to/etc
```

Run `python3 tools/modules/test_rustycore_module.py` and `cargo test -p wow-module-wasm --test wasm_module_conformance` to verify template generation, `build-wasm`, CLI loading, deterministic mixed-executor composition, and state/fuel/memory isolation end-to-end.

## Wider module ecosystem delivered on `3.4.3` (`#99`)

Building on Horizon 1 (`#228`–`#231`), Source API 2 + guarded module SQL (`#1444`), `#583` M0–M4, and the `#153` terminal audit, `3.4.3` now delivers the full `#99` wider module ecosystem without adding dependencies to native-only `world-server` builds:

1. **WebAssembly Component Model / WIT (`crates/wow-module-wasm/wit/rustycore-module.wit`):**
   - `WasmComponentLoadedModule` executes WIT-conforming components (`rustycore:module/gameplay-module@0.1.0`) alongside Core Wasm ABI v1 modules (`--wasm-module <id>=<path>` auto-detects both binary components and `(component ...)` WAT sources).
   - Enforces the exact same sandbox guarantees: strict import allowlist (`rustycore:module/host@0.1.0` with `emit-self-message`, `state-get-u64`, `state-set-u64` only; WASI and unknown imports rejected before instantiation), deterministic per-call fuel, linear memory limits, action/message caps, and shared `ModuleRuntimeHost` state.
2. **Additional guest language SDKs beyond Rust & C:**
   - Freestanding **C++20 Wasm SDK** (`crates/wow-module-wasm/include/rustycore_module_sdk.hpp`, `--template cpp-wasm`), **WIT Component** (`--template wat-component`), and **Dynamic Native C-ABI v1** (`--template native-cdylib`).
3. **Dynamic Native C-ABI v1 (`crates/wow-module-wasm/include/rustycore_native_abi.h`, `ExecutorKind::DynamicNative`):**
   - Loads versioned `.so` / `cdylib` plugins via `--native-module <id>=<path.so>` using staged private copies (bypassing Linux `dlopen` inode caching on hot-reload) and `Arc`-lifetime `dlclose` cleanup after in-flight callbacks complete.
   - **Trust model stated plainly:** dynamic native shared libraries are **in-process trusted native code, NOT sandboxed**; use Core Wasm ABI v1 or WIT Component Model whenever sandboxing is required.
4. **Safe restart-free hot-reload (`ModuleRegistry::replace_module` + `HotReloadController`):**
   - `ModuleRegistry` stores an immutable `Arc<BTreeMap<ModuleId, Arc<RegisteredModule>>>` snapshot swapped atomically under a short write guard while dispatches clone the `Arc` and run with **zero locks held during callbacks or across `.await`**.
   - `HotReloadController` reads, compiles, allowlist-validates, ABI-probes, and portability-checks replacement artifacts completely off-lock before calling `replace_module`. Any invalid replacement fails closed with **100% atomic rollback** (previous generation keeps serving uninterrupted); replacing a panic-disabled module cleanly re-enables it at `generation + 1`; unloading removes callbacks without deleting durable state or SQL schema history.
   - Enabled on `world-modules --features wasm-modules` via `--module-hot-reload-secs <N>` (`0` by default = disabled), executing file I/O and compilation on `tokio::task::spawn_blocking`.

Run `python3 tools/modules/test_rustycore_module.py`, `cargo test -p wow-module-api`, and `cargo test -p wow-module-wasm --all-targets` to verify all seven templates, 4-executor composition (`Native` + `Core Wasm C++20` + `WIT Component` + `Dynamic Native .so`), atomic hot-reload, rollback, and panic recovery end-to-end.
