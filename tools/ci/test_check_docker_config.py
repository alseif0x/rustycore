"""Regression tests for tools/ci/check_docker_config.py."""

from __future__ import annotations

from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_docker_config


class DockerConfigCheckTests(unittest.TestCase):
    def test_repository_docker_files_pass(self) -> None:
        repo_root = Path(__file__).resolve().parents[2]
        self.assertEqual(check_docker_config.validate_root(repo_root), [])

    def test_detects_missing_non_root_user_and_toolchain_drift(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.98.0"\n', encoding="utf-8")
            (root / ".protoc-version").write_text("28.3\n", encoding="utf-8")
            (root / "Dockerfile").write_text(
                "FROM rust:1.97.0-bookworm AS builder\n"
                "FROM runtime-base AS rustycore-db\n"
                "FROM runtime-base AS bnet-server\nUSER rustycore\n"
                "FROM runtime-base AS world-server\nUSER rustycore\n"
                "FROM runtime-base AS world-modules\nUSER rustycore\n",
                encoding="utf-8",
            )
            errors = check_docker_config.check_dockerfile(root)
            self.assertTrue(any("1.98.0-bookworm" in e for e in errors), errors)
            self.assertTrue(any("ENV RUSTUP_TOOLCHAIN=1.98.0" in e for e in errors), errors)
            self.assertTrue(any("28.3" in e for e in errors), errors)
            self.assertTrue(any("sha256sum --check" in e for e in errors), errors)
            self.assertTrue(any("rustycore-db" in e and "USER rustycore" in e for e in errors), errors)

    def test_detects_optional_module_builder_ordering_and_missing_arg(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.98.0"\n', encoding="utf-8")
            (root / ".protoc-version").write_text("28.3\n", encoding="utf-8")
            (root / "Dockerfile").write_text(
                'FROM rust:1.98.0-bookworm AS builder\n'
                'ENV RUSTUP_TOOLCHAIN=1.98.0\n'
                'RUN test "28.3" = "28.3" && sha256sum --check\n'
                'FROM builder AS builder-world-modules\n'
                'RUN cargo build --profile "${CARGO_PROFILE}"\n'
                'FROM runtime-base AS rustycore-db\nUSER rustycore\n'
                'FROM runtime-base AS bnet-server\nUSER rustycore\n'
                'FROM runtime-base AS world-server\nUSER rustycore\n'
                'FROM runtime-base AS world-modules\nUSER rustycore\n',
                encoding="utf-8",
            )
            errors = check_docker_config.check_dockerfile(root)
            self.assertTrue(any("appear after `world-server`" in e for e in errors), errors)
            self.assertTrue(any("re-declare `ARG CARGO_PROFILE=" in e for e in errors), errors)

    def test_detects_hardcoded_compose_password_and_auto_migrate(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "docker-compose.yml").write_text(
                "services:\n"
                "  mariadb:\n"
                "    environment:\n"
                "      MARIADB_ROOT_PASSWORD: secret\n"
                "  rustycore-db:\n"
                "    command:\n"
                "      - migrate\n"
                "  bnet-server:\n"
                "    image: test\n"
                "  world-server:\n"
                "    image: test\n",
                encoding="utf-8",
            )
            errors = check_docker_config.check_compose(root, run_docker_cli=False)
            self.assertTrue(any("hardcode MARIADB_ROOT_PASSWORD" in e for e in errors), errors)
            self.assertTrue(any("read-only `validate`" in e for e in errors), errors)
            self.assertTrue(any("auto-mutate" in e for e in errors), errors)


if __name__ == "__main__":
    unittest.main()
