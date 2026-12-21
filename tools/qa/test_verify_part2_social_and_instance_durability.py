"""Offline unit tests for `tools/qa/verify_part2_social_and_instance_durability.py` (P2.66)."""

from __future__ import annotations

import contextlib
import io
import sys
import unittest
from pathlib import Path

_QA_DIR = str(Path(__file__).resolve().parent)
if _QA_DIR not in sys.path:
    sys.path.insert(0, _QA_DIR)

from qa_lib.config import ConfigError  # noqa: E402
import verify_part2_social_and_instance_durability as vpd  # noqa: E402


class VerifyPart2DurabilityTests(unittest.TestCase):
    def test_rejects_live_and_non_qa_schemas(self) -> None:
        for bad in ("characters", "auth", "world", "hotfixes", "CHARACTERS", "prod_chars", ""):
            with self.assertRaises(ConfigError, msg=f"expected rejection for {bad!r}"):
                vpd.build_schema_check_sql(bad)
            with self.assertRaises(ConfigError, msg=f"expected rejection for {bad!r}"):
                vpd.build_roundtrip_sql(bad)

    def test_roundtrip_sql_contract_and_rollback(self) -> None:
        self.assertLessEqual(len(vpd.SENTINEL_TEAM_NAME), 24)
        self.assertLessEqual(len(vpd.SENTINEL_GUILD_TAB_NAME), 16)
        sql = vpd.build_roundtrip_sql("qa_characters")
        self.assertIn("USE `qa_characters`;", sql)
        self.assertIn("START TRANSACTION;", sql)
        self.assertIn("ROLLBACK;", sql)
        self.assertNotIn("COMMIT;", sql)
        self.assertIn(f"'{vpd.SENTINEL_ID},'", sql)
        self.assertIn(f"VALUES ({vpd.SENTINEL_ID}, {vpd.SENTINEL_CRITERIA_ID}, 0,", sql)
        for table in vpd.EXPECTED_TABLE_COLUMNS:
            self.assertIn(f"INSERT INTO {table}", sql)

    def test_run_verification_passes_and_detects_drift(self) -> None:
        schema_lines = [
            f"{table}\t{col}"
            for table, cols in vpd.EXPECTED_TABLE_COLUMNS.items()
            for col in cols
        ]
        roundtrip_lines = [
            "PRECHECK\t0",
            f"GA\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_ACHIEVEMENT_ID}\t{vpd.SENTINEL_UNIX_DATE}\t{vpd.SENTINEL_ID},",
            f"GAP\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_CRITERIA_ID}\t0\t{vpd.SENTINEL_UNIX_DATE}\t0",
            f"AT\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_TEAM_NAME}\t{vpd.SENTINEL_ID}\t2\t1500",
            f"ATM\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_ID}\t1500",
            f"INST\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_INSTANCE_DATA}\t{vpd.SENTINEL_INSTANCE_MASK}\t{vpd.SENTINEL_SAFE_LOC_ID}",
            f"GBT\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_GUILD_TAB_ID}\t{vpd.SENTINEL_GUILD_TAB_NAME}\t{vpd.SENTINEL_GUILD_TAB_ICON}\t{vpd.SENTINEL_GUILD_TAB_TEXT}",
            (
                f"BGDATA\t{vpd.SENTINEL_ID}\t0\t{vpd.SENTINEL_BG_TEAM}\t"
                f"{vpd.SENTINEL_BG_JOIN_X}\t{vpd.SENTINEL_BG_JOIN_Y}\t"
                f"{vpd.SENTINEL_BG_JOIN_Z}\t{vpd.SENTINEL_BG_JOIN_O}\t"
                f"{vpd.SENTINEL_BG_JOIN_MAP_ID}\t{vpd.SENTINEL_BG_TAXI_START}\t"
                f"{vpd.SENTINEL_BG_TAXI_END}\t{vpd.SENTINEL_BG_MOUNT_SPELL}\t{vpd.SENTINEL_BG_QUEUE_ID}"
            ),
            f"CA\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_ACHIEVEMENT_ID}\t{vpd.SENTINEL_UNIX_DATE}",
            f"CAP\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_CRITERIA_ID}\t7\t{vpd.SENTINEL_UNIX_DATE}",
            f"CGLYPH\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_GLYPH_TALENT_GROUP}\t{vpd.SENTINEL_GLYPH_SLOT}\t{vpd.SENTINEL_GLYPH_ID}",
            f"PETSP\t{vpd.SENTINEL_ID}\t{vpd.SENTINEL_PET_SPELL_ID}\t{vpd.SENTINEL_PET_SPELL_ACTIVE}",
        ]
        calls = iter(["\n".join(schema_lines), "\n".join(roundtrip_lines)])
        ok = vpd.run_verification("qa_characters", runner=lambda _sql: next(calls))
        self.assertTrue(ok.passed)
        self.assertEqual(ok.missing_columns, {})
        self.assertEqual(ok.mismatches, [])

        # Missing column short-circuits round-trip and fails cleanly.
        trimmed = [ln for ln in schema_lines if ln != "instance\tcompletedEncountersMask"]
        invoked = 0

        def failing_schema_runner(_sql: str) -> str:
            nonlocal invoked
            invoked += 1
            return "\n".join(trimmed)

        bad_schema = vpd.run_verification("qa_characters", runner=failing_schema_runner)
        self.assertFalse(bad_schema.passed)
        self.assertEqual(invoked, 1)
        self.assertEqual(bad_schema.missing_columns, {"instance": ["completedEncountersMask"]})

        # Mismatched trailing comma fails round-trip.
        bad_rt = [ln.replace(f"{vpd.SENTINEL_ID},", str(vpd.SENTINEL_ID)) if ln.startswith("GA\t") else ln for ln in roundtrip_lines]
        calls2 = iter(["\n".join(schema_lines), "\n".join(bad_rt)])
        bad = vpd.run_verification("qa_characters", runner=lambda _sql: next(calls2))
        self.assertFalse(bad.passed)
        self.assertTrue(any(m.startswith("GA:") for m in bad.mismatches))

    def test_dry_run_cli_prints_sql_without_db(self) -> None:
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = vpd.main(["--schema", "qa_characters", "--dry-run"])
        self.assertEqual(rc, 0)
        out = buf.getvalue()
        self.assertIn("INFORMATION_SCHEMA.COLUMNS", out)
        self.assertIn("ROLLBACK;", out)

        buf2 = io.StringIO()
        with contextlib.redirect_stdout(buf2):
            rc2 = vpd.main(["--schema", "qa_characters", "--schema-only", "--dry-run"])
        self.assertEqual(rc2, 0)
        self.assertNotIn("ROLLBACK;", buf2.getvalue())


if __name__ == "__main__":
    unittest.main()
