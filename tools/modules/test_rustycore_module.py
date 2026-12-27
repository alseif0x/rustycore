#!/usr/bin/env python3
"""Integration tests for the module manager (issue #230).

Each test drives the real CLI in a temporary copy of the repository skeleton,
so nothing here touches the developer's own `modules/` checkout and no test
reaches the network.
"""
from __future__ import annotations

import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
CLI = REPO_ROOT / "tools/modules/rustycore-module"


from git_lifecycle_tests import GitBackedLifecycleTests, Workspace  # noqa: E402, F401

class ModuleManagerTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.ws = Workspace(pathlib.Path(self._tmp.name))

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def test_full_new_check_sync_remove_workflow(self) -> None:
        created = self.ws.run("new", "demo.greeter", "--json")
        self.assertEqual(created.returncode, 0, created.stderr)
        self.assertEqual(json.loads(created.stdout)["path"], "modules/demo_greeter")

        listed = json.loads(self.ws.run("list", "--json").stdout)
        self.assertEqual([m["id"] for m in listed["modules"]], ["demo.greeter"])

        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("check").returncode, 0)
        lock = (self.ws.root / "modules.lock.toml").read_text(encoding="utf-8")
        self.assertIn('id = "demo.greeter"', lock)
        self.assertIn("enabled_order = 0", lock)

        removed = self.ws.run("remove", "demo.greeter", "--json")
        self.assertEqual(removed.returncode, 0, removed.stderr)
        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertNotIn("demo.greeter", (self.ws.root / "modules.lock.toml").read_text())
        self.assertFalse((self.ws.root / "modules/demo_greeter").exists())

    def test_two_modules_compose_in_declared_operator_order(self) -> None:
        self.ws.run("new", "zulu.module")
        self.ws.run("new", "alpha.module")
        # Declared order must beat alphabetical order.
        manifest = self.ws.root / "modules/zulu_module/module.toml"
        manifest.write_text(
            manifest.read_text().replace('id = "zulu.module"', 'id = "zulu.module"\norder = -1'),
            encoding="utf-8",
        )
        self.assertEqual(self.ws.run("sync").returncode, 0)
        main = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        self.assertLess(main.index("zulu_module::register"), main.index("alpha_module::register"))

    def test_documented_exit_codes(self) -> None:
        self.ws.run("new", "demo.greeter")
        for args, expected in (
            (("new", "BAD.Id"), 1),
            (("install", "--path", "x", "--git", "y"), 1),
            (("remove", "nope.module"), 2),
            (("update", "demo_greeter"), 3),
            (("install", "--path", "modules/demo_greeter", "--dir", "demo_greeter"), 4),
        ):
            with self.subTest(args=args):
                self.assertEqual(self.ws.run(*args).returncode, expected)

    def test_errors_are_machine_readable(self) -> None:
        failure = self.ws.run("remove", "nope.module", "--json")
        payload = json.loads(failure.stderr)
        self.assertEqual(payload["exit_code"], 2)
        self.assertEqual(payload["command"], "remove")
        self.assertIn("nope.module", payload["error"])

    def test_install_from_a_local_path_and_reject_a_duplicate_id(self) -> None:
        self.ws.run("new", "demo.greeter", "--dir", "source_copy")
        installed = self.ws.run("install", "--path", "modules/source_copy", "--dir", "second")
        self.assertEqual(installed.returncode, 1, installed.stdout)
        self.assertIn("duplicate module id", installed.stderr)
        self.assertFalse((self.ws.root / "modules/second").exists(),
                         "a rejected install must leave nothing behind")

    def test_remove_refuses_to_escape_the_modules_directory(self) -> None:
        escaped = self.ws.run("remove", "../crates")
        self.assertNotEqual(escaped.returncode, 0)
        self.assertTrue((self.ws.root / "crates").is_dir())

    def test_doctor_reports_a_missing_workspace_member(self) -> None:
        self.ws.run("new", "demo.greeter")
        self.ws.run("sync")
        report = json.loads(self.ws.run("doctor", "--json").stdout)
        self.assertTrue(
            any("workspace member" in f for f in report["findings"]),
            report,
        )


    def test_operator_overrides_live_outside_the_module_and_change_the_digest(self) -> None:
        self.ws.run("new", "demo.greeter")
        before = json.loads(self.ws.run("list", "--json").stdout)["modules"][0]["config_digest"]

        conf = self.ws.root / "conf/modules"
        conf.mkdir(parents=True)
        (conf / "demo.greeter.toml").write_text(
            'welcome_text = "Overridden"\n', encoding="utf-8"
        )
        after = json.loads(self.ws.run("list", "--json").stdout)["modules"][0]["config_digest"]
        self.assertNotEqual(before, after, "an override must change the digest")

        self.assertEqual(self.ws.run("sync").returncode, 0)
        main = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("Overridden", main, "the override must reach the compositor")
        self.assertNotIn(
            "Overridden",
            (self.ws.root / "modules/demo_greeter/module.toml").read_text(encoding="utf-8"),
            "an override must never be written into the module checkout",
        )

    def test_the_digest_matches_the_rust_implementation(self) -> None:
        """Pinned in `wow-module-api`'s own tests; both sides must agree."""
        sys.path.insert(0, str(REPO_ROOT / "tools/modules"))
        import compose  # noqa: PLC0415

        self.assertEqual(compose.config_digest({}), "fnv1a64:cbf29ce484222325")
        self.assertEqual(
            compose.config_digest(
                {"enabled": True, "welcome_text": "Overridden by the operator"}
            ),
            "fnv1a64:1144d896121f347b",
        )

    def test_an_incompatible_source_api_is_refused_before_activation(self) -> None:
        shutil.copytree(
            REPO_ROOT / "tools/modules/fixtures/incompatible_api",
            self.ws.root / "modules/incompatible_api",
        )
        refused = self.ws.run("check")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("source_api", refused.stderr)
        self.assertIn("Update the module or pin an older server", refused.stderr)

    def test_a_module_depending_on_a_server_crate_is_refused(self) -> None:
        """ADR-002 / #1445 S0: `wow-module-api` is the only server crate allowed."""
        shutil.copytree(
            REPO_ROOT / "tools/modules/fixtures/forbidden_dependency",
            self.ws.root / "modules/forbidden_dependency",
        )
        refused = self.ws.run("check")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("depends on server crate 'wow-core'", refused.stderr)
        self.assertIn("only on wow-module-api", refused.stderr)

    def test_a_workspace_inherited_server_crate_is_refused_too(self) -> None:
        self.ws.run("new", "demo.greeter")
        root = self.ws.root / "Cargo.toml"
        root.write_text(
            root.read_text(encoding="utf-8")
            + '\n[workspace.dependencies]\nwow-core = { path = "crates/wow-core" }\n',
            encoding="utf-8",
        )
        cargo = self.ws.root / "modules/demo_greeter/Cargo.toml"
        cargo.write_text(
            cargo.read_text(encoding="utf-8").replace(
                "[dependencies]\n", "[dependencies]\nwow-core = { workspace = true }\n", 1
            ),
            encoding="utf-8",
        )
        refused = self.ws.run("sync")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("'wow-core'", refused.stderr)

    def test_a_server_crate_named_without_a_path_is_refused(self) -> None:
        self.ws.run("new", "demo.greeter")
        cargo = self.ws.root / "modules/demo_greeter/Cargo.toml"
        cargo.write_text(
            cargo.read_text(encoding="utf-8").replace(
                "[dependencies]\n", '[dependencies]\nwow-core = "0.1"\n', 1
            ),
            encoding="utf-8",
        )
        refused = self.ws.run("check")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("depends on server crate 'wow-core'", refused.stderr)

    def test_a_helper_crate_inside_the_module_cannot_smuggle_a_server_crate(self) -> None:
        self.ws.run("new", "demo.greeter")
        module = self.ws.root / "modules/demo_greeter"
        helper = module / "helper"
        (helper / "src").mkdir(parents=True)
        (helper / "src/lib.rs").write_text("", encoding="utf-8")
        (helper / "Cargo.toml").write_text(
            '[package]\nname = "demo-helper"\nversion = "0.1.0"\nedition = "2024"\n\n'
            '[dependencies]\nnot-a-server-name = { package = "wow-core", '
            'path = "../../../crates/wow-core" }\n',
            encoding="utf-8",
        )
        cargo = module / "Cargo.toml"
        cargo.write_text(
            cargo.read_text(encoding="utf-8").replace(
                "[dependencies]\n", '[dependencies]\ndemo-helper = { path = "helper" }\n', 1
            ),
            encoding="utf-8",
        )
        refused = self.ws.run("check")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("'wow-core'", refused.stderr)

        # The same helper without the server dependency is fine.
        (helper / "Cargo.toml").write_text(
            '[package]\nname = "demo-helper"\nversion = "0.1.0"\nedition = "2024"\n',
            encoding="utf-8",
        )
        self.assertEqual(self.ws.run("sync").returncode, 0)

    def test_dev_dependencies_and_api_one_modules_still_compose(self) -> None:
        """The skeleton is a source API 1 module; a dev-dependency is not checked."""
        self.ws.run("new", "demo.greeter")
        cargo = self.ws.root / "modules/demo_greeter/Cargo.toml"
        cargo.write_text(
            cargo.read_text(encoding="utf-8")
            + '\n[dev-dependencies]\nwow-core = { path = "../../crates/wow-core" }\n',
            encoding="utf-8",
        )
        self.assertEqual(self.ws.run("sync").returncode, 0)
        lock = tomllib.loads((self.ws.root / "modules.lock.toml").read_text(encoding="utf-8"))
        self.assertEqual(lock["source_api"], "2", "the server provides API 2")
        self.assertEqual(lock["module"][0]["source_api"], "1", "the module keeps its own API")

    def test_the_example_milestones_module_installs_and_composes(self) -> None:
        """#1444 H5: the shipped example is a valid source API 2 checkout."""
        example = self.ws.root / "examples/milestones"
        shutil.copytree(REPO_ROOT / "tools/modules/examples/milestones", example)
        installed = self.ws.run("install", "--path", "examples/milestones", "--json")
        self.assertEqual(installed.returncode, 0, installed.stderr)
        self.assertEqual(json.loads(installed.stdout)["id"], "example.milestones")
        self.assertEqual(self.ws.run("sync").returncode, 0)
        lock = tomllib.loads((self.ws.root / "modules.lock.toml").read_text(encoding="utf-8"))
        self.assertEqual(lock["module"][0]["source_api"], "2")
        compositor = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("example_milestones::register(&mut modules, config)", compositor)
        # #1444 H6c: its SQL is recorded and the lock is embedded.
        sql = lock["module"][0]["sql"]
        self.assertEqual(sql["min_core_schema"], "2026.08.03.00")
        self.assertEqual(
            [(m["database"], m["version"]) for m in sql["migration"]],
            [("characters", "2026.10.21.00")],
        )
        self.assertEqual([p["file"] for p in sql["purge"]], ["purge/characters.sql"])
        self.assertIn("world_server::run_with_composition(", compositor)
        self.assertEqual(self.ws.run("check").returncode, 0)

    def test_the_composer_and_the_module_api_agree_on_source_apis(self) -> None:
        sys.path.insert(0, str(REPO_ROOT / "tools/modules"))
        import compose  # noqa: PLC0415

        lib = (REPO_ROOT / "crates/wow-module-api/src/lib.rs").read_text(encoding="utf-8")
        self.assertIn(f'pub const SOURCE_API: &str = "{compose.SUPPORTED_SOURCE_API}";', lib)
        rendered = ", ".join(f'"{api}"' for api in sorted(compose.COMPATIBLE_SOURCE_APIS))
        self.assertIn(f"pub const COMPATIBLE_SOURCE_APIS: &[&str] = &[{rendered}];", lib)

    def test_zero_modules_and_no_config_keep_the_base_behaviour(self) -> None:
        self.assertEqual(self.ws.run("sync").returncode, 0)
        main = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        manifest = (self.ws.root / "crates/world-modules/Cargo.toml").read_text(encoding="utf-8")
        self.assertIn("No modules are installed", main)
        self.assertNotIn("ModuleConfig::new", main)
        self.assertIn(
            "test = false",
            manifest,
            "the generated launcher has no unit tests and must not link a libtest harness",
        )
        parsed = tomllib.loads(manifest)
        self.assertEqual(parsed["features"]["wasm-modules"], ["dep:wow-module-wasm"])
        self.assertIs(parsed["dependencies"]["wow-module-wasm"]["optional"], True)
        self.assertIn('#[cfg(feature = "wasm-modules")]', main)

    def test_workspace_lint_inheritance_is_checked_and_restored(self) -> None:
        self.assertEqual(self.ws.run("sync").returncode, 0)
        manifest_path = self.ws.root / "crates/world-modules/Cargo.toml"
        manifest_text = manifest_path.read_text(encoding="utf-8")
        self.assertIs(tomllib.loads(manifest_text)["lints"]["workspace"], True)

        without_lints = manifest_text.replace("\n[lints]\nworkspace = true\n", "\n", 1)
        self.assertNotEqual(without_lints, manifest_text)
        manifest_path.write_text(without_lints, encoding="utf-8")
        stale = self.ws.run("check")
        self.assertNotEqual(stale.returncode, 0)
        self.assertIn("crates/world-modules/Cargo.toml", stale.stderr)

        self.assertEqual(self.ws.run("sync").returncode, 0)
        restored = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
        self.assertIs(restored["lints"]["workspace"], True)


    # ------------------------------------------------ per-module SQL (#1444 H6)
    def _module_with_sql(self, module_id: str = "demo.greeter", database: str = "characters",
                         minimum: str = "2026.08.02.00", directory: str | None = None) -> pathlib.Path:
        directory = directory or module_id.replace(".", "_")
        created = self.ws.run("new", module_id, "--dir", directory, "--package", directory.replace("_", "-"))
        self.assertEqual(created.returncode, 0, created.stderr)
        root = self.ws.root / "modules" / directory
        sql = root / "data/sql"
        (sql / database).mkdir(parents=True, exist_ok=True)
        (sql / "purge").mkdir(exist_ok=True)
        prefix = "mod_" + module_id.replace(".", "_") + "_"
        (sql / database / "1.sql").write_text(
            f"CREATE TABLE {prefix}counts (guid BIGINT UNSIGNED PRIMARY KEY);\r\n", encoding="utf-8"
        )
        (sql / "purge/drop.sql").write_text(f"DROP TABLE IF EXISTS {prefix}counts;\n", encoding="utf-8")
        (sql / "manifest.toml").write_text(
            f'format = 1\nmin_core_schema = "{minimum}"\n\n'
            f'[[migrations]]\ndatabase = "{database}"\nversion = "2026.10.21.00"\n'
            f'description = "counts"\nfile = "{database}/1.sql"\n\n'
            f'[[purge]]\ndatabase = "{database}"\nfile = "purge/drop.sql"\n',
            encoding="utf-8",
        )
        return root

    def _lock(self) -> dict:
        return tomllib.loads((self.ws.root / "modules.lock.toml").read_text(encoding="utf-8"))

    def test_module_sql_is_recorded_in_the_lock_and_embedded(self) -> None:
        self._module_with_sql()
        synced = self.ws.run("sync")
        self.assertEqual(synced.returncode, 0, synced.stderr)
        sql = self._lock()["module"][0]["sql"]
        self.assertEqual(sql["min_core_schema"], "2026.08.02.00")
        self.assertEqual(sql["source"], "modules/demo_greeter/data/sql")
        migration = sql["migration"][0]
        self.assertEqual(
            (migration["database"], migration["version"], migration["file"]),
            ("characters", "2026.10.21.00", "characters/1.sql"),
        )
        # CRLF is normalized before hashing, exactly like rustycore-db does.
        import hashlib  # noqa: PLC0415
        expected = hashlib.sha256(
            b"CREATE TABLE mod_demo_greeter_counts (guid BIGINT UNSIGNED PRIMARY KEY);\n"
        ).hexdigest()
        self.assertEqual(migration["sha256"], expected)
        self.assertEqual(sql["purge"][0]["file"], "purge/drop.sql")
        main = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("world_server::run_with_composition(", main)
        self.assertIn('include_str!("../../../modules.lock.toml")', main)
        self.assertEqual(self.ws.run("check").returncode, 0)

    def test_a_recorded_migration_is_immutable(self) -> None:
        root = self._module_with_sql()
        self.assertEqual(self.ws.run("sync").returncode, 0)
        (root / "data/sql/characters/1.sql").write_text("CREATE TABLE mod_demo_greeter_x (a INT);\n")
        changed = self.ws.run("sync")
        self.assertNotEqual(changed.returncode, 0)
        self.assertIn("add a new migration file", changed.stderr)
        self.assertNotEqual(self.ws.run("check").returncode, 0)

    def test_a_module_with_sql_cannot_vanish_without_a_tombstone(self) -> None:
        root = self._module_with_sql()
        self.assertEqual(self.ws.run("sync").returncode, 0)
        lock = (self.ws.root / "modules.lock.toml").read_text(encoding="utf-8")
        shutil.rmtree(root)
        refused = self.ws.run("sync")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("rustycore-db module remove demo.greeter", refused.stderr)

        # The tombstone block rustycore-db writes is kept byte for byte.
        sys.path.insert(0, str(REPO_ROOT / "tools/modules"))
        import compose  # noqa: PLC0415
        entry = lock[lock.index("[[module]]"):]
        block = (
            compose.TOMBSTONE_MARKER + "\n"
            + entry.replace("[[module]]", "[[tombstone]]").replace("[module.", "[tombstone.")
            .replace("[[module.", "[[tombstone.")
        )
        (self.ws.root / "modules.lock.toml").write_text(lock + "\n" + block, encoding="utf-8")
        synced = self.ws.run("sync")
        self.assertEqual(synced.returncode, 0, synced.stderr)
        text = (self.ws.root / "modules.lock.toml").read_text(encoding="utf-8")
        self.assertTrue(text.endswith(block), "the tombstone block is preserved verbatim")
        self.assertEqual([t["id"] for t in self._lock()["tombstone"]], ["demo.greeter"])
        self.assertNotIn("module", self._lock())
        main = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("run_with_composition", main, "tombstoned history stays accepted")
        self.assertEqual(self.ws.run("check").returncode, 0)

    def test_module_sql_is_limited_to_characters_and_world(self) -> None:
        for database in ("auth", "hotfixes"):
            with self.subTest(database=database):
                root = self._module_with_sql(database=database)
                refused = self.ws.run("sync")
                self.assertNotEqual(refused.returncode, 0)
                self.assertIn("a module may change only characters and world", refused.stderr)
                shutil.rmtree(root)

    def test_min_core_schema_must_exist_in_this_core(self) -> None:
        self._module_with_sql(minimum="2999.01.01.00")
        refused = self.ws.run("sync")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("newer than this server's core schema", refused.stderr)

    def test_a_missing_or_escaping_sql_file_is_refused(self) -> None:
        root = self._module_with_sql()
        manifest = root / "data/sql/manifest.toml"
        text = manifest.read_text(encoding="utf-8")
        for bad in ("characters/missing.sql", "../module.toml.sql", "/etc/x.sql"):
            with self.subTest(file=bad):
                manifest.write_text(text.replace('file = "characters/1.sql"', f'file = "{bad}"'))
                self.assertNotEqual(self.ws.run("sync").returncode, 0)

    def test_two_modules_cannot_share_a_table_prefix(self) -> None:
        self._module_with_sql("demo.a_b")
        self._module_with_sql("demo_a.b", directory="second")
        refused = self.ws.run("sync")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("share the table prefix", refused.stderr)

    def test_lock_records_migrations_in_numeric_version_order(self) -> None:
        root = self._module_with_sql()
        sql = root / "data/sql"
        (sql / "characters/9.sql").write_text("CREATE TABLE mod_demo_greeter_nine (a INT);\n")
        (sql / "characters/10.sql").write_text("CREATE TABLE mod_demo_greeter_ten (a INT);\n")
        manifest = sql / "manifest.toml"
        manifest.write_text(
            manifest.read_text(encoding="utf-8")
            + '\n[[migrations]]\ndatabase = "characters"\nversion = "2026.10.10"\n'
            'description = "ten"\nfile = "characters/10.sql"\n'
            '\n[[migrations]]\ndatabase = "characters"\nversion = "2026.10.9"\n'
            'description = "nine"\nfile = "characters/9.sql"\n',
            encoding="utf-8",
        )
        self.assertEqual(self.ws.run("sync").returncode, 0)
        versions = [m["version"] for m in self._lock()["module"][0]["sql"]["migration"]]
        self.assertEqual(versions, ["2026.10.9", "2026.10.10", "2026.10.21.00"])

    def test_a_description_with_a_newline_or_control_character_is_refused(self) -> None:
        root = self._module_with_sql()
        manifest = root / "data/sql/manifest.toml"
        text = manifest.read_text(encoding="utf-8")
        for bad in ('"counts\\nmore"', "'counts\tmore'", '"""counts\nmore"""'):
            with self.subTest(description=bad):
                manifest.write_text(text.replace('description = "counts"', f"description = {bad}"))
                refused = self.ws.run("sync")
                self.assertNotEqual(refused.returncode, 0, bad)

    def test_the_tombstone_block_may_hold_only_tombstones(self) -> None:
        self.assertEqual(self.ws.run("sync").returncode, 0)
        sys.path.insert(0, str(REPO_ROOT / "tools/modules"))
        import compose  # noqa: PLC0415
        lock = self.ws.root / "modules.lock.toml"
        base = lock.read_text(encoding="utf-8")
        for block in (
            "[[module]]\nid = \"smuggled.module\"\n",
            "source_api = \"9\"\n",
            "[[tombstone]]\nid = \"no.sql\"\n",
        ):
            with self.subTest(block=block):
                lock.write_text(base + "\n" + compose.TOMBSTONE_MARKER + "\n" + block, encoding="utf-8")
                refused = self.ws.run("sync")
                self.assertNotEqual(refused.returncode, 0, refused.stdout)

    def test_the_sql_guard_matches_the_shared_vectors(self) -> None:
        sys.path.insert(0, str(REPO_ROOT / "tools/modules"))
        import module_sql  # noqa: PLC0415
        vectors = json.loads((REPO_ROOT / "tools/modules/sql_guard_vectors.json").read_text())
        prefix = vectors["prefix"]
        self.assertEqual(module_sql.table_prefix("example.milestones"), prefix)
        for kind, purge in (("migration", False), ("purge", True)):
            for statement in vectors[kind]["allow"]:
                with self.subTest(kind=kind, allow=statement):
                    self.assertEqual(module_sql.check_script(statement, prefix, purge), [])
            for statement in vectors[kind]["deny"]:
                with self.subTest(kind=kind, deny=statement):
                    self.assertNotEqual(module_sql.check_script(statement, prefix, purge), [])

    def test_split_statements_skips_backtick_identifiers(self) -> None:
        sys.path.insert(0, str(REPO_ROOT / "tools/modules"))
        import module_sql  # noqa: PLC0415
        self.assertEqual(
            module_sql.split_statements("SELECT `a;b`, `c``;d` FROM t; SELECT 2;"),
            ["SELECT `a;b`, `c``;d` FROM t", "SELECT 2"],
        )
        self.assertEqual(
            module_sql.split_statements("CREATE TABLE `unterminated; DROP TABLE x"),
            ["CREATE TABLE `unterminated; DROP TABLE x"],
        )

    def test_compose_refuses_sql_on_core_tables(self) -> None:
        root = self._module_with_sql()
        (root / "data/sql/characters/1.sql").write_text(
            "CREATE TABLE mod_demo_greeter_counts (guid INT PRIMARY KEY);\n"
            "ALTER TABLE characters ADD COLUMN x INT;\n",
            encoding="utf-8",
        )
        refused = self.ws.run("sync")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("refused by the module SQL guard", refused.stderr)
        self.assertIn("statement 2", refused.stderr)
        (root / "data/sql/purge/drop.sql").write_text("DROP TABLE characters;\n")
        (root / "data/sql/characters/1.sql").write_text(
            "CREATE TABLE mod_demo_greeter_counts (guid INT PRIMARY KEY);\n"
        )
        refused = self.ws.run("sync")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("purge/drop.sql", refused.stderr)

    def test_remove_keeps_recorded_sql_acceptable(self) -> None:
        self._module_with_sql()
        self.assertEqual(self.ws.run("sync").returncode, 0)
        refused = self.ws.run("remove", "demo.greeter")
        self.assertEqual(refused.returncode, 4, refused.stderr)
        self.assertIn("rustycore-db module remove demo.greeter", refused.stderr)
        self.assertTrue((self.ws.root / "modules/demo_greeter").is_dir())

    def test_a_description_quoting_the_tombstone_marker_is_harmless(self) -> None:
        sys.path.insert(0, str(REPO_ROOT / "tools/modules"))
        import compose  # noqa: PLC0415
        root = self._module_with_sql()
        manifest = root / "data/sql/manifest.toml"
        manifest.write_text(
            manifest.read_text(encoding="utf-8").replace(
                'description = "counts"', f'description = "counts {compose.TOMBSTONE_MARKER} x"'
            ),
            encoding="utf-8",
        )
        for _ in range(2):
            synced = self.ws.run("sync")
            self.assertEqual(synced.returncode, 0, synced.stderr)
        self.assertEqual(self.ws.run("check").returncode, 0)
        self.assertNotIn("tombstone", self._lock())

    def test_nested_table_prefixes_are_refused(self) -> None:
        self._module_with_sql("demo.x")
        self._module_with_sql("demo.x.y", directory="nested")
        refused = self.ws.run("sync")
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn("one prefix contains the other", refused.stderr)

    def test_zero_modules_keep_the_plain_compositor(self) -> None:
        self.assertEqual(self.ws.run("sync").returncode, 0)
        main = (self.ws.root / "crates/world-modules/src/main.rs").read_text(encoding="utf-8")
        self.assertIn("world_server::run_with_modules(", main)
        self.assertNotIn("run_with_composition", main)



class SqlCompositorCheckTests(unittest.TestCase):
    """#1468 item 3: the SQL-mode compositor check restores the checkout."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.ws = Workspace(pathlib.Path(self._tmp.name))
        root = self.ws.root
        shutil.copy2(REPO_ROOT / "tools/modules/check_sql_compositor.py",
                     root / "tools/modules/check_sql_compositor.py")
        shutil.copytree(REPO_ROOT / "tools/modules/examples/milestones",
                        root / "tools/modules/examples/milestones")
        (root / "modules/.gitignore").write_text("*\n!.gitignore\n", encoding="utf-8")
        (root / ".gitignore").write_text("__pycache__/\n", encoding="utf-8")
        self.cargo_log = root.parent / f"{root.name}-cargo.log"
        self.cargo = root.parent / f"{root.name}-cargo"
        for command in (["init", "-q"], ["config", "user.email", "t@example.invalid"],
                        ["config", "user.name", "t"], ["add", "."], ["commit", "-qm", "base"]):
            subprocess.run(["git", *command], cwd=root, check=True)

    def tearDown(self) -> None:
        self._tmp.cleanup()
        self.cargo_log.unlink(missing_ok=True)
        self.cargo.unlink(missing_ok=True)

    def stub_cargo(self, fail_on: str | None = None) -> None:
        """Record each call; the workspace member must be there when it runs."""
        failing = f'[ "$1" = "{fail_on}" ] && exit 3\n' if fail_on else ""
        self.cargo.write_text(
            "#!/bin/sh\n"
            f'echo "$*" >> "{self.cargo_log}"\n'
            'grep -q \'"modules/milestones",\' Cargo.toml || exit 9\n'
            'grep -q run_with_composition crates/world-modules/src/main.rs || exit 8\n'
            f"{failing}exit 0\n",
            encoding="utf-8",
        )
        self.cargo.chmod(0o755)

    def snapshot(self) -> dict[str, bytes]:
        return {
            str(path.relative_to(self.ws.root)): path.read_bytes()
            for path in sorted(self.ws.root.rglob("*"))
            if path.is_file() and ".git" not in path.relative_to(self.ws.root).parts[:1]
            and "__pycache__" not in path.parts
        }

    def check(self) -> subprocess.CompletedProcess:
        return subprocess.run(
            [sys.executable, str(self.ws.root / "tools/modules/check_sql_compositor.py"),
             "--cargo", str(self.cargo), "--jobs", "1"],
            cwd=self.ws.root, capture_output=True, text=True, check=False,
        )

    def test_a_passing_check_compiles_sql_mode_and_restores_everything(self) -> None:
        self.stub_cargo()
        before = self.snapshot()
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("sql compositor check: PASS", result.stdout)
        self.assertEqual(
            self.cargo_log.read_text(encoding="utf-8").splitlines(),
            ["metadata --offline --format-version 1",
             "test --offline -p example-milestones --jobs 1",
             "check --offline -p world-modules --jobs 1"],
        )
        self.assertEqual(self.snapshot(), before)
        self.assertFalse((self.ws.root / ".git/rustycore-sql-compositor-backup").exists())

    def test_a_failing_compile_still_restores_and_fails(self) -> None:
        self.stub_cargo(fail_on="check")
        before = self.snapshot()
        result = self.check()
        self.assertEqual(result.returncode, 1)
        self.assertIn("cargo", result.stderr)
        self.assertIn("exited 3", result.stderr)
        self.assertEqual(self.snapshot(), before)

    def checker(self):
        sys.path.insert(0, str(self.ws.root / "tools/modules"))
        try:
            import check_sql_compositor  # noqa: PLC0415
        finally:
            sys.path.pop(0)
        return check_sql_compositor

    def interrupt_after_compose(self) -> pathlib.Path:
        """What a SIGKILL after the composed state was recorded leaves behind."""
        checker = self.checker()
        backup = checker.backup_directory(self.ws.root)
        state = checker.save(self.ws.root, backup)
        self.assertEqual(self.ws.run("install", "--path", checker.EXAMPLE).returncode, 0)
        self.assertEqual(self.ws.run("sync").returncode, 0)
        checker.add_member(self.ws.root)
        checker.record_composed(self.ws.root, backup, state)
        return backup

    def git(self, *args: str) -> None:
        subprocess.run(["git", *args], cwd=self.ws.root, check=True, capture_output=True)

    def test_an_interrupted_run_is_restored_by_the_next_one(self) -> None:
        self.stub_cargo()
        before = self.snapshot()
        backup = self.interrupt_after_compose()
        self.assertNotEqual(self.snapshot(), before)
        result = self.check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("interrupted run", result.stdout)
        self.assertEqual(self.snapshot(), before)
        self.assertFalse(backup.exists())

    def test_a_stale_backup_never_reverts_a_later_commit(self) -> None:
        """#1468 review B2: the operator restored by hand, then committed a
        Cargo.toml change; the stale backup must not revert it."""
        self.stub_cargo()
        backup = self.interrupt_after_compose()
        self.git("checkout", "--", "Cargo.toml")
        shutil.rmtree(self.ws.root / "modules/milestones")
        manifest = self.ws.root / "Cargo.toml"
        manifest.write_text(manifest.read_text(encoding="utf-8") + "# later work\n", encoding="utf-8")
        self.git("commit", "-qam", "later work")
        before = self.snapshot()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("could overwrite newer work", result.stderr)
        self.assertIn("HEAD is", result.stderr)
        self.assertEqual(self.snapshot(), before)
        self.assertIn("# later work", manifest.read_text(encoding="utf-8"))
        self.assertTrue(backup.exists(), "the backup stays for a manual restore")
        self.assertFalse(self.cargo_log.exists())

    def test_a_stale_backup_never_removes_the_operators_own_checkout(self) -> None:
        """#1468 review B2: a user's new modules/milestones survives."""
        self.stub_cargo()
        self.interrupt_after_compose()
        own = self.ws.root / "modules/milestones"
        shutil.rmtree(own)
        own.mkdir()
        (own / "mine.txt").write_text("operator work\n", encoding="utf-8")
        before = self.snapshot()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("is not the example the interrupted run installed", result.stderr)
        self.assertEqual(self.snapshot(), before)
        self.assertEqual((own / "mine.txt").read_text(encoding="utf-8"), "operator work\n")

    def test_an_uncommitted_edit_after_the_interruption_is_refused(self) -> None:
        self.stub_cargo()
        self.interrupt_after_compose()
        main_rs = self.ws.root / "crates/world-modules/src/main.rs"
        main_rs.write_text(main_rs.read_text(encoding="utf-8") + "// edited\n", encoding="utf-8")
        before = self.snapshot()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("crates/world-modules/src/main.rs changed", result.stderr)
        self.assertEqual(self.snapshot(), before)

    def test_an_interruption_before_the_composed_state_is_refused(self) -> None:
        self.stub_cargo()
        checker = self.checker()
        checker.save(self.ws.root, checker.backup_directory(self.ws.root))
        self.assertEqual(self.ws.run("install", "--path", checker.EXAMPLE).returncode, 0)
        before = self.snapshot()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("before it recorded the composed state", result.stderr)
        self.assertEqual(self.snapshot(), before)

    def test_a_backup_without_state_never_removes_an_existing_checkout(self) -> None:
        self.stub_cargo()
        checker = self.checker()
        checker.backup_directory(self.ws.root).mkdir(parents=True)  # killed inside save
        own = self.ws.root / "modules/milestones"
        own.mkdir()
        (own / "mine.txt").write_text("operator work\n", encoding="utf-8")
        before = self.snapshot()
        result = self.check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("already exists", result.stderr)
        self.assertEqual(self.snapshot(), before)

    def test_an_existing_checkout_is_refused_untouched(self) -> None:
        self.stub_cargo()
        (self.ws.root / "modules/milestones").mkdir()
        before = self.snapshot()
        result = self.check()
        self.assertEqual(result.returncode, 1)
        self.assertIn("already exists", result.stderr)
        self.assertEqual(self.snapshot(), before)
        self.assertFalse(self.cargo_log.exists())


class EcosystemTemplateAndWasmBuildTests(unittest.TestCase):
    """#99 multi-template scaffolding (native-v2, rust-wasm, c-wasm) and build-wasm CLI."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.ws = Workspace(pathlib.Path(self._tmp.name))

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def test_native_v2_template_scaffolds_and_composes_api_2(self) -> None:
        created = self.ws.run("new", "demo.seasonal", "--template", "native-v2", "--json")
        self.assertEqual(created.returncode, 0, created.stderr)
        payload = json.loads(created.stdout)
        self.assertEqual(payload["template"], "native-v2")
        self.assertEqual(payload["path"], "modules/demo_seasonal")

        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("check").returncode, 0)
        lock = (self.ws.root / "modules.lock.toml").read_text(encoding="utf-8")
        self.assertIn('id = "demo.seasonal"', lock)
        self.assertIn('source_api = "2"', lock)

    def test_c_wasm_template_header_matches_canonical_abi_header(self) -> None:
        canonical = (REPO_ROOT / "crates/wow-module-wasm/include/rustycore_module_abi.h").read_bytes()
        template = (REPO_ROOT / "tools/modules/skeleton_c_wasm/include/rustycore_module_abi.h").read_bytes()
        self.assertEqual(template, canonical)

    def test_rust_and_c_wasm_templates_build_and_keep_native_compositor_neutral(self) -> None:
        rust_new = self.ws.run("new", "wasm.rust_demo", "--template", "rust-wasm", "--json")
        self.assertEqual(rust_new.returncode, 0, rust_new.stderr)
        self.assertEqual(json.loads(rust_new.stdout)["template"], "rust-wasm")

        c_new = self.ws.run("new", "wasm.c_demo", "--template", "c-wasm", "--json")
        self.assertEqual(c_new.returncode, 0, c_new.stderr)
        self.assertEqual(json.loads(c_new.stdout)["template"], "c-wasm")

        # Wasm guest checkouts carry wasm-module.toml (not module.toml), so native sync/check stays neutral.
        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("check").returncode, 0)
        self.assertEqual(json.loads(self.ws.run("list", "--json").stdout)["modules"], [])

        if shutil.which("rustc"):
            built_rust = self.ws.run("build-wasm", "wasm_rust_demo", "--json")
            self.assertEqual(built_rust.returncode, 0, built_rust.stderr)
            rust_info = json.loads(built_rust.stdout)
            self.assertEqual(rust_info["id"], "wasm.rust_demo")
            self.assertEqual(rust_info["language"], "rust")
            self.assertEqual(rust_info["abi_version"], 1)
            artifact = self.ws.root / rust_info["artifact"]
            self.assertTrue(artifact.is_file())
            self.assertTrue(artifact.read_bytes().startswith(b"\0asm"))

        if shutil.which("clang") and shutil.which("wasm-ld"):
            built_c = self.ws.run("build-wasm", "wasm_c_demo", "--json")
            self.assertEqual(built_c.returncode, 0, built_c.stderr)
            c_info = json.loads(built_c.stdout)
            self.assertEqual(c_info["id"], "wasm.c_demo")
            self.assertEqual(c_info["language"], "c")
            self.assertEqual(c_info["abi_version"], 1)
            artifact = self.ws.root / c_info["artifact"]
            self.assertTrue(artifact.is_file())
            self.assertTrue(artifact.read_bytes().startswith(b"\0asm"))

    def test_standalone_out_dir_scaffolds_outside_modules_and_builds(self) -> None:
        with tempfile.TemporaryDirectory() as external_tmp:
            out_dir = pathlib.Path(external_tmp) / "ext_rust_wasm"
            created = self.ws.run(
                "new", "ext.rust_wasm", "--template", "rust-wasm", "--out-dir", str(out_dir), "--json"
            )
            self.assertEqual(created.returncode, 0, created.stderr)
            self.assertTrue((out_dir / "wasm-module.toml").is_file())
            if shutil.which("rustc"):
                built = self.ws.run("build-wasm", str(out_dir), "--json")
                self.assertEqual(built.returncode, 0, built.stderr)
                info = json.loads(built.stdout)
                self.assertTrue(pathlib.Path(info["artifact"]).read_bytes().startswith(b"\0asm"))

    def test_build_wasm_rejects_missing_or_unsupported_abi(self) -> None:
        missing = self.ws.run("build-wasm", "no_such_guest")
        self.assertEqual(missing.returncode, 2)

        bad_dir = self.ws.root / "modules/bad_abi"
        bad_dir.mkdir(parents=True)
        (bad_dir / "wasm-module.toml").write_text(
            '[module]\nid = "bad.abi"\nversion = "0.1.0"\ndisplay_name = "Bad"\n\n'
            '[wasm]\nabi_version = 99\nlanguage = "rust"\nsource = "src/lib.rs"\nartifact = "dist/a.wasm"\n',
            encoding="utf-8",
        )
        bad = self.ws.run("build-wasm", "bad_abi")
        self.assertEqual(bad.returncode, 1)
        self.assertIn("unsupported wasm abi_version", bad.stderr)

    def test_wider_ecosystem_headers_and_wit_match_canonical_sources(self) -> None:
        pairs = [
            (
                "crates/wow-module-wasm/include/rustycore_module_abi.h",
                "tools/modules/skeleton_cpp_wasm/include/rustycore_module_abi.h",
            ),
            (
                "crates/wow-module-wasm/include/rustycore_module_sdk.hpp",
                "tools/modules/skeleton_cpp_wasm/include/rustycore_module_sdk.hpp",
            ),
            (
                "crates/wow-module-wasm/wit/rustycore-module.wit",
                "tools/modules/skeleton_wat_component/wit/rustycore-module.wit",
            ),
            (
                "crates/wow-module-wasm/include/rustycore_native_abi.h",
                "tools/modules/skeleton_native_cdylib/include/rustycore_native_abi.h",
            ),
        ]
        for canonical_rel, template_rel in pairs:
            with self.subTest(template=template_rel):
                self.assertEqual(
                    (REPO_ROOT / template_rel).read_bytes(),
                    (REPO_ROOT / canonical_rel).read_bytes(),
                )

    def test_cpp_wasm_wat_component_and_native_cdylib_templates_build_end_to_end(self) -> None:
        cpp_new = self.ws.run("new", "wasm.cpp_demo", "--template", "cpp-wasm", "--json")
        self.assertEqual(cpp_new.returncode, 0, cpp_new.stderr)
        self.assertEqual(json.loads(cpp_new.stdout)["template"], "cpp-wasm")

        wit_new = self.ws.run("new", "wasm.wit_demo", "--template", "wat-component", "--json")
        self.assertEqual(wit_new.returncode, 0, wit_new.stderr)
        self.assertEqual(json.loads(wit_new.stdout)["template"], "wat-component")

        dyn_new = self.ws.run("new", "dyn.native_demo", "--template", "native-cdylib", "--json")
        self.assertEqual(dyn_new.returncode, 0, dyn_new.stderr)
        self.assertEqual(json.loads(dyn_new.stdout)["template"], "native-cdylib")

        # Non-linked module checkouts keep native compose.py sync/check neutral.
        self.assertEqual(self.ws.run("sync").returncode, 0)
        self.assertEqual(self.ws.run("check").returncode, 0)

        # 1. WIT Component stages and validates with zero external compiler needed.
        built_wit = self.ws.run("build-wasm", "wasm_wit_demo", "--json")
        self.assertEqual(built_wit.returncode, 0, built_wit.stderr)
        wit_info = json.loads(built_wit.stdout)
        self.assertEqual(wit_info["language"], "wat-component")
        self.assertIn("(component", (self.ws.root / wit_info["artifact"]).read_text(encoding="utf-8"))

        # 2. C++20 freestanding Wasm SDK builds via clang++/wasm-ld.
        if shutil.which("clang++") and shutil.which("wasm-ld"):
            built_cpp = self.ws.run("build-wasm", "wasm_cpp_demo", "--json")
            self.assertEqual(built_cpp.returncode, 0, built_cpp.stderr)
            cpp_info = json.loads(built_cpp.stdout)
            self.assertEqual(cpp_info["language"], "cpp")
            self.assertTrue((self.ws.root / cpp_info["artifact"]).read_bytes().startswith(b"\0asm"))

        # 3. Dynamic Native C-ABI v1 .so builds via clang/cc.
        if shutil.which("clang") or shutil.which("cc"):
            built_native = self.ws.run("build-native", "dyn_native_demo", "--json")
            self.assertEqual(built_native.returncode, 0, built_native.stderr)
            native_info = json.loads(built_native.stdout)
            self.assertEqual(native_info["abi_version"], 1)
            self.assertTrue((self.ws.root / native_info["artifact"]).is_file())
            self.assertIn("--native-module dyn.native_demo=", native_info["cli_flag"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
