# Multi-stage source build for RustyCore (WoW WotLK Classic 3.4.3).
# Matches the pinned Rust toolchain (rust-toolchain.toml) and protoc version (.protoc-version).
# No precompiled server binaries or copyrighted client assets are bundled here.

FROM rust:1.98.0-bookworm AS builder

# Use the base image's preinstalled Rust toolchain directly instead of triggering
# rustup network syncs for dev-only components (rustfmt/clippy) from rust-toolchain.toml.
ENV RUSTUP_TOOLCHAIN=1.98.0

WORKDIR /src

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        lld \
        pkg-config \
        libssl-dev \
        unzip \
    && rm -rf /var/lib/apt/lists/*

COPY .protoc-version /tmp/.protoc-version
RUN set -eux; \
    protoc_version="$(tr -d '[:space:]' < /tmp/.protoc-version)"; \
    test "${protoc_version}" = "28.3"; \
    case "$(dpkg --print-architecture)" in \
        amd64) \
            protoc_arch="linux-x86_64"; \
            protoc_sha256="0ad949f04a6a174da83cdcbdb36dee0a4925272a5b6d83f79a6bf9852076d53f"; \
            ;; \
        arm64) \
            protoc_arch="linux-aarch_64"; \
            protoc_sha256="1de522032a8b194002fe35cab86d747848238b5e4de4f99648372079f5b46f9a"; \
            ;; \
        *) \
            echo "Unsupported architecture for pinned protoc ${protoc_version}: $(dpkg --print-architecture)" >&2; \
            exit 1; \
            ;; \
    esac; \
    curl -fsSL --retry 3 \
        "https://github.com/protocolbuffers/protobuf/releases/download/v${protoc_version}/protoc-${protoc_version}-${protoc_arch}.zip" \
        -o /tmp/protoc.zip; \
    printf '%s  %s\n' "${protoc_sha256}" /tmp/protoc.zip | sha256sum --check --strict; \
    unzip -q /tmp/protoc.zip -d /usr/local/protoc; \
    chmod +x /usr/local/protoc/bin/protoc; \
    test "$(/usr/local/protoc/bin/protoc --version)" = "libprotoc ${protoc_version}"; \
    rm -f /tmp/protoc.zip /tmp/.protoc-version

ENV PROTOC=/usr/local/protoc/bin/protoc

ARG CARGO_BUILD_JOBS=2
ARG CARGO_PROFILE=release
ARG GIT_HASH=unknown
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
ENV GIT_HASH=${GIT_HASH}

COPY . .

RUN set -eux; \
    out_dir="target/${CARGO_PROFILE}"; \
    if [ "${CARGO_PROFILE}" = "dev" ]; then out_dir="target/debug"; fi; \
    cargo build --locked --profile "${CARGO_PROFILE}" \
        -p bnet-server \
        -p world-server \
        -p rustycore-db; \
    install -d /app/out; \
    install -m 0755 \
        "${out_dir}/bnet-server" \
        "${out_dir}/world-server" \
        "${out_dir}/rustycore-db" \
        /app/out/

FROM debian:bookworm-slim AS runtime-base

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates \
        libstdc++6 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 1000 rustycore \
    && useradd --uid 1000 --gid 1000 --home-dir /app --shell /usr/sbin/nologin rustycore \
    && install -d -o rustycore -g rustycore /app /etc/rustycore /data /cache /modules /var/log/rustycore

WORKDIR /app

FROM runtime-base AS rustycore-db

RUN apt-get update \
    && apt-get install -y --no-install-recommends p7zip-full \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/out/rustycore-db /usr/local/bin/rustycore-db
COPY --chown=rustycore:rustycore database /app/database
COPY --chown=rustycore:rustycore sql /app/sql
COPY --chown=rustycore:rustycore modules.lock.toml /app/modules.lock.toml

USER rustycore
ENTRYPOINT ["/usr/local/bin/rustycore-db"]
CMD ["validate", "--config", "/etc/rustycore/worldserver.conf"]

FROM runtime-base AS bnet-server

COPY --from=builder /app/out/bnet-server /usr/local/bin/bnet-server

USER rustycore
EXPOSE 1119 8081
ENTRYPOINT ["/usr/local/bin/bnet-server"]
CMD ["--config", "/etc/rustycore/bnetserver.conf"]

FROM runtime-base AS world-server

COPY --from=builder /app/out/world-server /usr/local/bin/world-server

USER rustycore
EXPOSE 8085 8086
ENTRYPOINT ["/usr/local/bin/world-server"]
CMD ["--config", "/etc/rustycore/worldserver.conf"]

FROM builder AS builder-world-modules

ARG CARGO_PROFILE=release

RUN set -eux; \
    out_dir="target/${CARGO_PROFILE}"; \
    if [ "${CARGO_PROFILE}" = "dev" ]; then out_dir="target/debug"; fi; \
    cargo build --locked --profile "${CARGO_PROFILE}" \
        -p world-modules \
        --features wasm-modules; \
    install -d /app/out; \
    install -m 0755 "${out_dir}/world-modules" /app/out/world-modules

FROM runtime-base AS world-modules

COPY --from=builder-world-modules /app/out/world-modules /usr/local/bin/world-modules

USER rustycore
EXPOSE 8085 8086
ENTRYPOINT ["/usr/local/bin/world-modules"]
CMD ["--config", "/etc/rustycore/worldserver.conf"]
