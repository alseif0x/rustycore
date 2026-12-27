# __MODULE_DISPLAY__

A RustyCore trusted linked module. This default skeleton implements the bounded
`player.login -> SendSystemMessageSelf` Source API 1 surface; use
`rustycore-module new <id> --template native-v2` for Source API 2 hooks or
`--template rust-wasm` / `--template c-wasm` for Core Wasm ABI v1 guests.

After `rustycore-module new` creates this directory, run these commands from the
RustyCore repository root. Do not `install --path` the already-created checkout:
`install` rejects an existing destination.

```bash
python3 tools/modules/rustycore-module sync
python3 tools/modules/rustycore-module check
PROTOC=/home/ubuntu/.local/protoc/bin/protoc python3 tools/modules/rustycore-module build
```

## Layout

- `src/lib.rs` — the module and its `register` entry point.
- `tests/hook.rs` — a focused hook test.
- `module.toml` — module metadata and configuration defaults embedded at composition.
- `conf/__MODULE_ID__.toml.example` — example operator configuration; copy reviewed
  overrides to the core's `conf/modules/__MODULE_ID__.toml`, outside this checkout
  (see `docs/architecture/modules.md`).
- `data/sql/{characters,world}/` — where module migrations go once declared in
  `data/sql/manifest.toml` (none by default).

## SQL

A module that needs tables declares its migrations in `data/sql/manifest.toml`
(`docs/architecture/modules.md`, "Module SQL"). `compose.py` records each file's
checksum in `modules.lock.toml`; only an operator's explicit
`rustycore-db module apply <id>` (#1444 H6b) runs it. Tables carry the module's prefix
(`mod_<id with . as _>_`), only the `characters` and `world` databases are open
to modules, and a recorded file never changes. Do not run module SQL by hand or
from a startup hook.

## Trust

This is in-process code compiled into the server binary with full privileges.
It requires a rebuild and restart to change. There is no isolation boundary,
no stable ABI and no hot reload.

`sync` rewrites composition/lock artifacts and `build` invokes Cargo; neither deploys
or restarts the running server. Review module code and build dependencies before compiling.
Installation is not permission to run SQL or delete a checkout containing local work.
Shared hooks/state/lifecycle and the operator-optional Wasmtime/Core Wasm ABI v1
adapter are documented in `docs/architecture/modules.md` and
`docs/architecture/modularity-and-ecs-plan.md`.
