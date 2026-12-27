# Server setup

## Requirements

- Rust pinned by [`rust-toolchain.toml`](https://github.com/alseif0x/rustycore/blob/3.4.3/rust-toolchain.toml)
- MariaDB `10.6` or newer
- `protoc` pinned by [`.protoc-version`](https://github.com/alseif0x/rustycore/blob/3.4.3/.protoc-version) for protobuf-dependent crates
- Trinity/TDB-style `auth`, `characters`, `world`, and `hotfixes` databases
- Extracted client data required by the runtime configuration

Detailed database preparation is maintained in the repository's
[DB bootstrap guide](https://github.com/alseif0x/rustycore/blob/3.4.3/docs/operations/db-bootstrap.md).
Use it only for the intended, authorized environment and data. Building this project does
not authorize service interruptions or database mutations. Normal server startup validates
schemas; `rustycore-db` is the separate migration authority.

## Build

```bash
git clone --branch 3.4.3 https://github.com/alseif0x/rustycore.git
cd rustycore
PROTOC=/path/to/protoc cargo build --locked -j 2 -p bnet-server -p world-server --release
```

## Configure and run

Create local `bnetserver.conf` and `worldserver.conf` files for your environment. These
files and their `.conf.d` override directories are ignored at the repository root. Never
commit passwords, database URLs, private keys, certificates, or runtime configuration.

Start the services in separate terminals, in this order. Wait for Battle.net to finish its
startup before launching the world service.

Terminal 1:

```bash
./target/release/bnet-server --config /absolute/path/to/bnetserver.conf
```

Terminal 2:

```bash
./target/release/world-server --config /absolute/path/to/worldserver.conf
```

Check the logs for successful database validation, realm activation, and listeners on the
configured ports before connecting a client.

## Docker Compose (optional)

RustyCore ships source-only releases (no precompiled binaries or repacks) together with a
multi-stage [`Dockerfile`](https://github.com/alseif0x/rustycore/blob/3.4.3/Dockerfile)
and [`docker-compose.yml`](https://github.com/alseif0x/rustycore/blob/3.4.3/docker-compose.yml)
that compile from source using the pinned Rust and `protoc` toolchains:

1. Create an untracked `.env` with `RUSTYCORE_DB_ROOT_PASSWORD`.
2. Copy local `bnetserver.conf`, `worldserver.conf`, and TLS certificates into
   `./docker/etc/` (pointing database hosts to `mariadb` and `DataDir = "/data"`).
3. Place your extracted 3.4.3 client assets in `./docker/data/` and verified TDB cache in
   `./docker/tdb-cache/`.
4. Bootstrap the database once via `rustycore-db`, then start the stack:

```bash
docker compose up -d mariadb
docker compose run --rm rustycore-db bootstrap --apply --offline \
  --cache-dir /cache --config /etc/rustycore/worldserver.conf
docker compose up -d
```

Normal container startup runs read-only schema validation (`rustycore-db validate`) before
starting `bnet-server` and `world-server`. See the
[DB bootstrap guide](https://github.com/alseif0x/rustycore/blob/3.4.3/docs/operations/db-bootstrap.md)
for details.
