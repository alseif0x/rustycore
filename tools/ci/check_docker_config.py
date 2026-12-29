#!/usr/bin/env python3
"""Validate RustyCore Dockerfile, .dockerignore, and docker-compose.yml contracts."""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tomllib


REQUIRED_RUNTIME_TARGETS = ("rustycore-db", "bnet-server", "world-server", "world-modules")
REQUIRED_DOCKERIGNORE_ALLOWS = (
    "!Cargo.toml",
    "!Cargo.lock",
    "!rust-toolchain.toml",
    "!.protoc-version",
    "!crates/",
    "!database/",
    "!sql/",
    "!docs/migration/inventory/cpp-world-config-registry.tsv",
)
REQUIRED_DOCKERIGNORE_DENIES = ("*", "**/target/", "**/*.conf", "**/*.pem", "**/*.key")


def check_dockerfile(root: Path) -> list[str]:
    errors: list[str] = []
    dockerfile = root / "Dockerfile"
    if not dockerfile.is_file():
        return ["Missing Dockerfile"]
    text = dockerfile.read_text(encoding="utf-8")

    toolchain_path = root / "rust-toolchain.toml"
    if toolchain_path.is_file():
        channel = tomllib.loads(toolchain_path.read_text(encoding="utf-8")).get("toolchain", {}).get("channel")
        expected_from = f"FROM rust:{channel}-bookworm AS builder"
        if expected_from not in text:
            errors.append(f"Dockerfile must pin builder base to `{expected_from}` (matching rust-toolchain.toml)")
        expected_env = f"ENV RUSTUP_TOOLCHAIN={channel}"
        if expected_env not in text:
            errors.append(
                f"Dockerfile must pin `{expected_env}` in builder to avoid online rustup dev-component syncs"
            )

    protoc_path = root / ".protoc-version"
    if protoc_path.is_file():
        protoc_version = protoc_path.read_text(encoding="utf-8").strip()
        if f'"{protoc_version}"' not in text:
            errors.append(f"Dockerfile must pin protoc version `{protoc_version}` (matching .protoc-version)")

    if "sha256sum --check" not in text:
        errors.append("Dockerfile must verify downloaded protoc archives with `sha256sum --check`")

    for target in REQUIRED_RUNTIME_TARGETS:
        pattern = re.compile(rf"^FROM\s+\S+\s+AS\s+{re.escape(target)}\s*$", re.MULTILINE)
        match = pattern.search(text)
        if not match:
            errors.append(f"Dockerfile is missing runtime stage `{target}`")
            continue
        stage_tail = text[match.end():]
        next_stage = re.search(r"^FROM\s+", stage_tail, re.MULTILINE)
        stage_body = stage_tail[: next_stage.start()] if next_stage else stage_tail
        if not re.search(r"^USER\s+rustycore\s*$", stage_body, re.MULTILINE):
            errors.append(f"Dockerfile stage `{target}` must run as non-root `USER rustycore`")

    world_match = re.search(r"^FROM\s+\S+\s+AS\s+world-server\s*$", text, re.MULTILINE)
    mod_builder_match = re.search(r"^FROM\s+\S+\s+AS\s+builder-world-modules\s*$", text, re.MULTILINE)
    if mod_builder_match:
        if world_match and mod_builder_match.start() < world_match.start():
            errors.append(
                "Dockerfile stage `builder-world-modules` must appear after `world-server` "
                "so legacy builders skip optional Wasm builds for core targets"
            )
        tail = text[mod_builder_match.end():]
        next_stage = re.search(r"^FROM\s+", tail, re.MULTILINE)
        body = tail[: next_stage.start()] if next_stage else tail
        if not re.search(r"^ARG\s+CARGO_PROFILE=", body, re.MULTILINE):
            errors.append(
                "Dockerfile stage `builder-world-modules` must re-declare `ARG CARGO_PROFILE=...` "
                "(ARG scope resets on every FROM)"
            )

    return errors


def check_dockerignore(root: Path) -> list[str]:
    errors: list[str] = []
    dockerignore = root / ".dockerignore"
    if not dockerignore.is_file():
        return ["Missing .dockerignore"]
    lines = [line.strip() for line in dockerignore.read_text(encoding="utf-8").splitlines()
             if line.strip() and not line.lstrip().startswith("#")]
    if not lines or lines[0] != "*":
        errors.append(".dockerignore must begin with a deny-all `*` rule")
    for entry in REQUIRED_DOCKERIGNORE_DENIES:
        if entry not in lines:
            errors.append(f".dockerignore is missing required deny entry `{entry}`")
    for entry in REQUIRED_DOCKERIGNORE_ALLOWS:
        if entry not in lines:
            errors.append(f".dockerignore is missing required allowlist entry `{entry}`")
    return errors


def check_compose(root: Path, run_docker_cli: bool = True) -> list[str]:
    errors: list[str] = []
    compose = root / "docker-compose.yml"
    if not compose.is_file():
        return ["Missing docker-compose.yml"]
    text = compose.read_text(encoding="utf-8")

    if "REPLACE_WITH_LOCAL_SECRET" in text:
        errors.append("docker-compose.yml must use env var placeholders, not REPLACE_WITH_LOCAL_SECRET literals")
    if re.search(r"MARIADB_ROOT_PASSWORD:\s*[^\s$#]", text):
        errors.append("docker-compose.yml must not hardcode MARIADB_ROOT_PASSWORD")
    if "--replace-existing" in text:
        errors.append("docker-compose.yml must never invoke destructive --replace-existing")

    db_section = re.search(r"^  rustycore-db:\n((?:    .*\n|\n)*)", text, re.MULTILINE)
    if not db_section:
        errors.append("docker-compose.yml is missing the `rustycore-db` service")
    else:
        body = db_section.group(1)
        if "- validate" not in body:
            errors.append("docker-compose.yml `rustycore-db` default command must run read-only `validate`")
        if re.search(r"^\s*-\s*(migrate|bootstrap)\b", body, re.MULTILINE):
            errors.append("docker-compose.yml `rustycore-db` default command must not auto-mutate schemas")

    for required_service in ("mariadb", "rustycore-db", "bnet-server", "world-server"):
        if not re.search(rf"^  {re.escape(required_service)}:\s*$", text, re.MULTILINE):
            errors.append(f"docker-compose.yml is missing service `{required_service}`")

    if run_docker_cli and shutil.which("docker"):
        env = dict(os.environ, RUSTYCORE_DB_ROOT_PASSWORD="validation-placeholder")
        probe = subprocess.run(
            ["docker", "compose", "-f", str(compose), "config", "--quiet"],
            cwd=root,
            env=env,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        if probe.returncode != 0:
            errors.append(f"`docker compose config --quiet` failed: {probe.stdout.strip()}")

    return errors


def validate_root(root: Path, run_docker_cli: bool = True) -> list[str]:
    return [
        *check_dockerfile(root),
        *check_dockerignore(root),
        *check_compose(root, run_docker_cli=run_docker_cli),
    ]


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=Path.cwd(), help="repository root to validate")
    parser.add_argument("--no-docker-cli", action="store_true", help="skip invoking `docker compose config`")
    args = parser.parse_args(argv)
    errors = validate_root(args.root.resolve(), run_docker_cli=not args.no_docker_cli)
    if errors:
        for error in errors:
            print(f"docker-config: {error}", file=sys.stderr)
        return 1
    print("docker-config: Dockerfile, .dockerignore, and docker-compose.yml verified.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
