"""Git-backed operator lifecycle tests (#583) split from test_rustycore_module.py."""
from __future__ import annotations

import json
import pathlib
import subprocess
import shutil
import sys
import tempfile
import tomllib
import unittest

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
CLI = REPO_ROOT / "tools/modules/rustycore-module"


class Workspace:
    """A throwaway repo root with just enough structure for the CLI."""

    def __init__(self, root: pathlib.Path):
        self.root = root
        (root / "tools/modules").mkdir(parents=True)
        (root / "crates").mkdir()
        for name in ("compose.py", "rustycore-module", "module_sql.py"):
            shutil.copy2(REPO_ROOT / "tools/modules" / name, root / "tools/modules" / name)
        for template_dir in (
            "skeleton",
            "skeleton_native_v2",
            "skeleton_rust_wasm",
            "skeleton_c_wasm",
            "skeleton_cpp_wasm",
            "skeleton_wat_component",
            "skeleton_native_cdylib",
        ):
            shutil.copytree(REPO_ROOT / "tools/modules" / template_dir, root / "tools/modules" / template_dir)
        shutil.copytree(REPO_ROOT / "crates/wow-module-api", root / "crates/wow-module-api")
        shutil.copytree(REPO_ROOT / "crates/wow-core", root / "crates/wow-core")
        (root / "modules").mkdir()
        (root / "database/migrations").mkdir(parents=True)
        shutil.copy2(
            REPO_ROOT / "database/migrations/manifest.toml",
            root / "database/migrations/manifest.toml",
        )
        (root / "Cargo.toml").write_text("[workspace]\nmembers = []\n", encoding="utf-8")
        if (REPO_ROOT / "rust-toolchain.toml").is_file():
            shutil.copy2(REPO_ROOT / "rust-toolchain.toml", root / "rust-toolchain.toml")

    def run(self, *args: str) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, str(self.root / "tools/modules/rustycore-module"), *args],
            cwd=self.root, capture_output=True, text=True, check=False,
        )


class GitBackedLifecycleTests(unittest.TestCase):
    """#583 git-backed operator lifecycle: pinned v1 -> v2, disable/enable, rollback, remove."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.base = pathlib.Path(self._tmp.name)
        self.ws = Workspace(self.base / "ws")

    def tearDown(self) -> None:
        self._tmp.cleanup()

    @staticmethod
    def _git(cwd: pathlib.Path, *args: str) -> str:
        res = subprocess.run(
            ["git", *args],
            cwd=cwd,
            capture_output=True,
            text=True,
            check=True,
        )
        return res.stdout.strip()

    def _init_module_repo(
        self,
        name: str,
        module_id: str,
        package: str,
        with_sql: bool = False,
    ) -> tuple[pathlib.Path, str, str]:
        """Create a real local Git repository with pinned v1 (0.1.0) and v2 (0.2.0) commits."""
        repo = self.base / f"upstream_{name}"
        repo.mkdir(parents=True)
        self._git(repo, "init", "-b", "main")
        self._git(repo, "config", "user.email", "test@rustycore.local")
        self._git(repo, "config", "user.name", "RustyCore Test")

        crate = package.replace("-", "_")
        prefix = "mod_" + module_id.replace(".", "_") + "_"
        (repo / "src").mkdir()
        (repo / "src/lib.rs").write_text(
            "pub fn register(_r: &mut wow_module_api::ModuleRegistry, _c: wow_module_api::ModuleConfig) "
            "-> wow_module_api::Result<()> { Ok(()) }\n",
            encoding="utf-8",
        )
        (repo / "Cargo.toml").write_text(
            f'[package]\nname = "{package}"\nversion = "0.1.0"\nedition = "2024"\n\n'
            f'[dependencies]\nwow-module-api = {{ path = "../../crates/wow-module-api" }}\n',
            encoding="utf-8",
        )
        (repo / "module.toml").write_text(
            f'[module]\nid = "{module_id}"\nversion = "0.1.0"\ndisplay_name = "{name} v1"\n\n'
            f'[build]\npackage = "{package}"\ncrate_path = "."\nregistrar = "{crate}::register"\n\n'
            f'[compatibility]\nsource_api = "2"\n\n'
            f'[config]\nbonus = 10\n',
            encoding="utf-8",
        )
        if with_sql:
            sql_dir = repo / "data/sql"
            sql_dir.mkdir(parents=True)
            (sql_dir / "001_init.sql").write_text(
                f"CREATE TABLE IF NOT EXISTS `{prefix}scores` (`guid` BIGINT NOT NULL PRIMARY KEY);\n",
                encoding="utf-8",
            )
            (sql_dir / "manifest.toml").write_text(
                'format = 1\nmin_core_schema = "2026.08.02.00"\n\n'
                '[[migrations]]\ndatabase = "characters"\nversion = "1.0.0"\n'
                'description = "initial scores table"\nfile = "001_init.sql"\n',
                encoding="utf-8",
            )

        self._git(repo, "add", ".")
        self._git(repo, "commit", "-m", "v1: 0.1.0")
        v1 = self._git(repo, "rev-parse", "HEAD")

        # Commit v2 (0.2.0): bump version, default config, and append SQL migration 1.1.0.
        (repo / "Cargo.toml").write_text(
            (repo / "Cargo.toml").read_text(encoding="utf-8").replace('version = "0.1.0"', 'version = "0.2.0"'),
            encoding="utf-8",
        )
        (repo / "module.toml").write_text(
            f'[module]\nid = "{module_id}"\nversion = "0.2.0"\ndisplay_name = "{name} v2"\n\n'
            f'[build]\npackage = "{package}"\ncrate_path = "."\nregistrar = "{crate}::register"\n\n'
            f'[compatibility]\nsource_api = "2"\n\n'
            f'[config]\nbonus = 25\n',
            encoding="utf-8",
        )
        if with_sql:
            sql_dir = repo / "data/sql"
            (sql_dir / "002_add_tier.sql").write_text(
                f"ALTER TABLE `{prefix}scores` ADD COLUMN `tier` INT NOT NULL DEFAULT 0;\n",
                encoding="utf-8",
            )
            (sql_dir / "manifest.toml").write_text(
                'format = 1\nmin_core_schema = "2026.08.02.00"\n\n'
                '[[migrations]]\ndatabase = "characters"\nversion = "1.0.0"\n'
                'description = "initial scores table"\nfile = "001_init.sql"\n\n'
                '[[migrations]]\ndatabase = "characters"\nversion = "1.1.0"\n'
                'description = "add tier column"\nfile = "002_add_tier.sql"\n',
                encoding="utf-8",
            )

        self._git(repo, "add", ".")
        self._git(repo, "commit", "-m", "v2: 0.2.0")
        v2 = self._git(repo, "rev-parse", "HEAD")
        return repo, v1, v2

    def test_git_pinned_v1_to_v2_upgrade_disable_reenable_and_remove(self) -> None:
        sql_repo, v1, v2 = self._init_module_repo("bounty", "ext.bounty", "mod-ext-bounty", with_sql=True)
        # 1. Install pinned v1 from local git repo.
        inst = self.ws.run("install", "--git", str(sql_repo), "--commit", v1, "--dir", "ext_bounty", "--json")
        self.assertEqual(inst.returncode, 0, inst.stderr)
        inst_json = json.loads(inst.stdout)
        self.assertEqual(inst_json["id"], "ext.bounty")
        self.assertEqual(inst_json["resolved_commit"], v1)

        checkout = self.ws.root / "modules/ext_bounty"
        # Pin lives inside `.git/rustycore-pin.json`; worktree stays completely clean.
        self.assertEqual(self._git(checkout, "status", "--porcelain"), "")

        # Add workspace member + operator config override outside the git checkout.
        (self.ws.root / "Cargo.toml").write_text(
            '[workspace]\nmembers = ["modules/ext_bounty"]\n', encoding="utf-8"
        )
        conf_dir = self.ws.root / "conf/modules"
        conf_dir.mkdir(parents=True)
        (conf_dir / "ext.bounty.toml").write_text("bonus = 99\n", encoding="utf-8")

        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("check").returncode, 0)
        doctor = self.ws.run("doctor", "--json")
        self.assertEqual(doctor.returncode, 0, doctor.stdout + doctor.stderr)
        self.assertEqual(json.loads(doctor.stdout)["findings"], [])

        lock_v1 = tomllib.loads((self.ws.root / "modules.lock.toml").read_text(encoding="utf-8"))
        self.assertEqual(lock_v1["module"][0]["version"], "0.1.0")
        self.assertEqual(lock_v1["module"][0]["resolved_commit"], v1)
        self.assertEqual([m["version"] for m in lock_v1["module"][0]["sql"]["migration"]], ["1.0.0"])
        v1_sql_sha = lock_v1["module"][0]["sql"]["migration"][0]["sha256"]

        # 2. Upgrade to pinned v2 by module id.
        upd = self.ws.run("update", "ext.bounty", "--commit", v2, "--json")
        self.assertEqual(upd.returncode, 0, upd.stderr)
        upd_json = json.loads(upd.stdout)
        self.assertEqual(upd_json["previous_commit"], v1)
        self.assertEqual(upd_json["resolved_commit"], v2)
        self.assertEqual(upd_json["version"], "0.2.0")
        self.assertEqual(self._git(checkout, "status", "--porcelain"), "")

        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("check").returncode, 0)
        lock_v2 = tomllib.loads((self.ws.root / "modules.lock.toml").read_text(encoding="utf-8"))
        self.assertEqual(lock_v2["module"][0]["version"], "0.2.0")
        self.assertEqual(lock_v2["module"][0]["resolved_commit"], v2)
        self.assertEqual([m["version"] for m in lock_v2["module"][0]["sql"]["migration"]], ["1.0.0", "1.1.0"])
        self.assertEqual(lock_v2["module"][0]["sql"]["migration"][0]["sha256"], v1_sql_sha)
        # Operator config override survived the git upgrade.
        main_v2 = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("ModuleConfigValue::Integer(99)", main_v2)

        # 3. Disable: unregisters from compositor while keeping checkout & SQL history intact.
        dis = self.ws.run("disable", "ext.bounty", "--json")
        self.assertEqual(dis.returncode, 0, dis.stderr)
        self.assertFalse(json.loads(dis.stdout)["enabled"])
        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("check").returncode, 0)
        self.assertEqual(self._git(checkout, "status", "--porcelain"), "")
        main_disabled = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        cargo_disabled = (self.ws.root / "crates/world-modules/Cargo.toml").read_text(encoding="utf-8")
        self.assertNotIn("mod_ext_bounty::register", main_disabled)
        self.assertNotIn("mod-ext-bounty", cargo_disabled)
        self.assertIn('include_str!("../../../modules.lock.toml")', main_disabled)
        lock_disabled = tomllib.loads((self.ws.root / "modules.lock.toml").read_text(encoding="utf-8"))
        self.assertFalse(lock_disabled["module"][0]["enabled"])
        self.assertEqual(len(lock_disabled["module"][0]["sql"]["migration"]), 2)

        # 4. Re-enable: restores compositor registration with preserved config override.
        ena = self.ws.run("enable", "ext.bounty", "--json")
        self.assertEqual(ena.returncode, 0, ena.stderr)
        self.assertTrue(json.loads(ena.stdout)["enabled"])
        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("check").returncode, 0)
        main_reenabled = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("mod_ext_bounty::register", main_reenabled)
        self.assertIn("ModuleConfigValue::Integer(99)", main_reenabled)

        # 5. Non-SQL git module full install -> update -> disable -> enable -> remove.
        plain_repo, pv1, pv2 = self._init_module_repo("plain", "ext.plain", "mod-ext-plain", with_sql=False)
        self.assertEqual(self.ws.run("install", "--git", str(plain_repo), "--commit", pv1, "--dir", "ext_plain").returncode, 0)
        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("update", "ext.plain", "--commit", pv2).returncode, 0)
        self.assertEqual(self.ws.run("disable", "ext.plain").returncode, 0)
        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("remove", "ext.plain").returncode, 0)
        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertFalse((self.ws.root / "modules/ext_plain").exists())
        self.assertFalse((self.ws.root / "modules/.disabled.json").exists())

    def test_git_update_refuses_dirty_checkout_and_rolls_back_invalid_commit(self) -> None:
        repo, v1, v2 = self._init_module_repo("guard", "ext.guard", "mod-ext-guard", with_sql=False)
        # Add a third invalid commit with unsupported source_api.
        (repo / "module.toml").write_text(
            (repo / "module.toml").read_text(encoding="utf-8").replace('source_api = "2"', 'source_api = "999"'),
            encoding="utf-8",
        )
        self._git(repo, "add", "module.toml")
        self._git(repo, "commit", "-m", "v3: invalid source_api")
        v3_bad = self._git(repo, "rev-parse", "HEAD")

        self.assertEqual(
            self.ws.run("install", "--git", str(repo), "--commit", v1, "--dir", "ext_guard").returncode, 0
        )
        checkout = self.ws.root / "modules/ext_guard"
        # Dirty worktree must be refused with EXIT_DIRTY (4).
        (checkout / "untracked.txt").write_text("local edit\n", encoding="utf-8")
        dirty = self.ws.run("update", "ext.guard", "--commit", v2, "--json")
        self.assertEqual(dirty.returncode, 4, dirty.stderr)
        (checkout / "untracked.txt").unlink()

        # Invalid commit must fail and roll HEAD + pin back to v1.
        bad = self.ws.run("update", "ext.guard", "--commit", v3_bad, "--json")
        self.assertEqual(bad.returncode, 1, bad.stderr)
        self.assertEqual(self._git(checkout, "rev-parse", "HEAD"), v1)
        self.assertEqual(self._git(checkout, "status", "--porcelain"), "")
        self.assertEqual(self.ws.run("sync").returncode, 0)
        lock = tomllib.loads((self.ws.root / "modules.lock.toml").read_text(encoding="utf-8"))
        self.assertEqual(lock["module"][0]["resolved_commit"], v1)

    def test_git_update_rejects_mutated_sql_migration_checksum(self) -> None:
        repo, v1, _ = self._init_module_repo("sqltamper", "ext.sqltamper", "mod-ext-sqltamper", with_sql=True)
        self.assertEqual(
            self.ws.run("install", "--git", str(repo), "--commit", v1, "--dir", "ext_sqltamper").returncode, 0
        )
        self.assertEqual(self.ws.run("sync").returncode, 0)

        # Mutate the already-recorded v1 SQL migration in a new commit.
        (repo / "data/sql/001_init.sql").write_text(
            "CREATE TABLE IF NOT EXISTS `mod_ext_sqltamper_scores` (`guid` BIGINT NOT NULL PRIMARY KEY, `tampered` INT);\n",
            encoding="utf-8",
        )
        self._git(repo, "add", ".")
        self._git(repo, "commit", "-m", "tamper 001_init.sql")
        tampered = self._git(repo, "rev-parse", "HEAD")

        self.assertEqual(self.ws.run("update", "ext.sqltamper", "--commit", tampered).returncode, 0)
        synced = self.ws.run("sync")
        self.assertEqual(synced.returncode, 1)
        self.assertIn("changed after it was recorded", synced.stderr)
