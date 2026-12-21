#!/usr/bin/env python3
"""Schema and rollback-safe round-trip QA verifier for Part-2 durability tables (P2.66/P2.150).

Checks the seven Part-2 MariaDB tables in the isolated `qa_*` characters schema against the
exact WoW 3.4.3 (`woltk-trinity-legacy/sql/base/characters_database.sql`) and `wow-database`
contracts:
  - `guild_achievement` (trailing-comma `guids` CSV)
  - `guild_achievement_progress` (unconditional `counter = 0` row retention)
  - `guild_bank_tab` (`TabName <= 16` chars, `TabIcon`, `TabText`)
  - `arena_team` (`varchar(24)` name, emblem/rating/stats columns)
  - `arena_team_member`
  - `instance` (`data`, `completedEncountersMask`, `entranceWorldSafeLocId`)
  - `character_battleground_data` (`guid`, `instanceId`, `team`, `joinX..joinO`, `joinMapId`, `taxiStart`, `taxiEnd`, `mountSpell`, `queueId`)

All round-trip writes run inside `START TRANSACTION; ... ROLLBACK;` using high sentinel IDs
(`999900001`) so the QA database is left unmodified. Live schemas (`auth`, `characters`,
`world`, `hotfixes`) and non-QA schema names are strictly rejected. Never prints credentials.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess
import sys
from typing import Callable, Mapping, Sequence

_QA_DIR = str(Path(__file__).resolve().parent)
if _QA_DIR not in sys.path:
    sys.path.insert(0, _QA_DIR)

from qa_lib.config import ConfigError, validate_sandbox_schema  # noqa: E402

DEFAULT_QA_CHARACTERS_SCHEMA = "qa_characters"
SENTINEL_ID = 999_900_001
SENTINEL_ACHIEVEMENT_ID = 5_001
SENTINEL_CRITERIA_ID = 10_001
SENTINEL_UNIX_DATE = 1_700_000_000
SENTINEL_TEAM_NAME = "QA_SENTINEL_P266"  # <= 24 chars (`arena_team.name` varchar(24))
SENTINEL_INSTANCE_DATA = "IC 2 0 2 0"
SENTINEL_INSTANCE_MASK = 5
SENTINEL_SAFE_LOC_ID = 1_700
SENTINEL_GUILD_TAB_ID = 0
SENTINEL_GUILD_TAB_NAME = "QA_TAB_P2150"  # <= 16 chars (`guild_bank_tab.TabName` varchar(16))
SENTINEL_GUILD_TAB_ICON = "INV_Misc_Bag_08"
SENTINEL_GUILD_TAB_TEXT = "QA rollback sentinel"
SENTINEL_BG_TEAM = 469
SENTINEL_BG_JOIN_X = "123.5"
SENTINEL_BG_JOIN_Y = "-45.25"
SENTINEL_BG_JOIN_Z = "10"
SENTINEL_BG_JOIN_O = "1.5"
SENTINEL_BG_JOIN_MAP_ID = 1
SENTINEL_BG_TAXI_START = 11
SENTINEL_BG_TAXI_END = 22
SENTINEL_BG_MOUNT_SPELL = 32_242
SENTINEL_BG_QUEUE_ID = 555
SENTINEL_GLYPH_TALENT_GROUP = 0
SENTINEL_GLYPH_SLOT = 1
SENTINEL_GLYPH_ID = 412
SENTINEL_PET_SPELL_ID = 17_253
SENTINEL_PET_SPELL_ACTIVE = 129

EXPECTED_TABLE_COLUMNS: Mapping[str, tuple[str, ...]] = {
    "guild_achievement": ("guildId", "achievement", "date", "guids"),
    "guild_achievement_progress": ("guildId", "criteria", "counter", "date", "completedGuid"),
    "guild_bank_tab": ("guildid", "TabId", "TabName", "TabIcon", "TabText"),
    "arena_team": (
        "arenaTeamId",
        "name",
        "captainGuid",
        "type",
        "rating",
        "seasonGames",
        "seasonWins",
        "weekGames",
        "weekWins",
        "rank",
        "backgroundColor",
        "emblemStyle",
        "emblemColor",
        "borderStyle",
        "borderColor",
    ),
    "arena_team_member": (
        "arenaTeamId",
        "guid",
        "weekGames",
        "weekWins",
        "seasonGames",
        "seasonWins",
        "personalRating",
    ),
    "instance": ("instanceId", "data", "completedEncountersMask", "entranceWorldSafeLocId"),
    "character_battleground_data": (
        "guid",
        "instanceId",
        "team",
        "joinX",
        "joinY",
        "joinZ",
        "joinO",
        "joinMapId",
        "taxiStart",
        "taxiEnd",
        "mountSpell",
        "queueId",
    ),
    "character_achievement": ("guid", "achievement", "date"),
    "character_achievement_progress": ("guid", "criteria", "counter", "date"),
    "character_glyphs": ("guid", "talentGroup", "glyphSlot", "glyphId"),
    "pet_spell": ("guid", "spell", "active"),
}

SqlRunner = Callable[[str], str]


@dataclass(frozen=True)
class DurabilityCheckReport:
    schema: str
    mode: str
    passed: bool
    missing_columns: dict[str, list[str]]
    mismatches: list[str]

    def to_dict(self) -> dict[str, object]:
        return {
            "schema": self.schema,
            "mode": self.mode,
            "passed": self.passed,
            "missing_columns": self.missing_columns,
            "mismatches": self.mismatches,
        }


def build_schema_check_sql(schema: str) -> str:
    safe_schema = validate_sandbox_schema(schema, "characters schema")
    tables_csv = ", ".join(f"'{t}'" for t in sorted(EXPECTED_TABLE_COLUMNS))
    return (
        "SELECT TABLE_NAME, COLUMN_NAME "
        "FROM INFORMATION_SCHEMA.COLUMNS "
        f"WHERE TABLE_SCHEMA = '{safe_schema}' "
        f"AND TABLE_NAME IN ({tables_csv}) "
        "ORDER BY TABLE_NAME, ORDINAL_POSITION;\n"
    )


def build_roundtrip_sql(schema: str, sentinel_id: int = SENTINEL_ID) -> str:
    safe_schema = validate_sandbox_schema(schema, "characters schema")
    if sentinel_id <= 0:
        raise ConfigError(f"sentinel_id must be positive, got {sentinel_id}")
    guids_csv = f"{sentinel_id},"
    lines = [
        f"USE `{safe_schema}`;",
        "SET SESSION innodb_lock_wait_timeout = 5;",
        "START TRANSACTION;",
        (
            "SELECT 'PRECHECK', "
            f"(SELECT COUNT(*) FROM guild_achievement WHERE guildId = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM guild_achievement_progress WHERE guildId = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM arena_team WHERE arenaTeamId = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM arena_team_member WHERE arenaTeamId = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM instance WHERE instanceId = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM guild_bank_tab WHERE guildid = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM character_battleground_data WHERE guid = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM character_achievement WHERE guid = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM character_achievement_progress WHERE guid = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM character_glyphs WHERE guid = {sentinel_id}) + "
            f"(SELECT COUNT(*) FROM pet_spell WHERE guid = {sentinel_id});"
        ),
        (
            "INSERT INTO guild_achievement (guildId, achievement, date, guids) "
            f"VALUES ({sentinel_id}, {SENTINEL_ACHIEVEMENT_ID}, {SENTINEL_UNIX_DATE}, '{guids_csv}');"
        ),
        (
            "INSERT INTO guild_achievement_progress (guildId, criteria, counter, date, completedGuid) "
            f"VALUES ({sentinel_id}, {SENTINEL_CRITERIA_ID}, 0, {SENTINEL_UNIX_DATE}, 0);"
        ),
        (
            "INSERT INTO arena_team (arenaTeamId, name, captainGuid, type, rating, "
            "backgroundColor, emblemStyle, emblemColor, borderStyle, borderColor) "
            f"VALUES ({sentinel_id}, '{SENTINEL_TEAM_NAME}', {sentinel_id}, 2, 1500, 0, 1, 0, 1, 0);"
        ),
        (
            "INSERT INTO arena_team_member (arenaTeamId, guid, personalRating) "
            f"VALUES ({sentinel_id}, {sentinel_id}, 1500);"
        ),
        (
            "INSERT INTO instance (instanceId, data, completedEncountersMask, entranceWorldSafeLocId) "
            f"VALUES ({sentinel_id}, '{SENTINEL_INSTANCE_DATA}', "
            f"{SENTINEL_INSTANCE_MASK}, {SENTINEL_SAFE_LOC_ID});"
        ),
        (
            "INSERT INTO guild_bank_tab (guildid, TabId, TabName, TabIcon, TabText) "
            f"VALUES ({sentinel_id}, {SENTINEL_GUILD_TAB_ID}, '{SENTINEL_GUILD_TAB_NAME}', "
            f"'{SENTINEL_GUILD_TAB_ICON}', '{SENTINEL_GUILD_TAB_TEXT}');"
        ),
        (
            "INSERT INTO character_battleground_data "
            "(guid, instanceId, team, joinX, joinY, joinZ, joinO, joinMapId, taxiStart, taxiEnd, mountSpell, queueId) "
            f"VALUES ({sentinel_id}, 0, {SENTINEL_BG_TEAM}, {SENTINEL_BG_JOIN_X}, {SENTINEL_BG_JOIN_Y}, "
            f"{SENTINEL_BG_JOIN_Z}, {SENTINEL_BG_JOIN_O}, {SENTINEL_BG_JOIN_MAP_ID}, "
            f"{SENTINEL_BG_TAXI_START}, {SENTINEL_BG_TAXI_END}, {SENTINEL_BG_MOUNT_SPELL}, {SENTINEL_BG_QUEUE_ID});"
        ),
        (
            "INSERT INTO character_achievement (guid, achievement, date) "
            f"VALUES ({sentinel_id}, {SENTINEL_ACHIEVEMENT_ID}, {SENTINEL_UNIX_DATE});"
        ),
        (
            "INSERT INTO character_achievement_progress (guid, criteria, counter, date) "
            f"VALUES ({sentinel_id}, {SENTINEL_CRITERIA_ID}, 7, {SENTINEL_UNIX_DATE});"
        ),
        (
            "INSERT INTO character_glyphs (guid, talentGroup, glyphSlot, glyphId) "
            f"VALUES ({sentinel_id}, {SENTINEL_GLYPH_TALENT_GROUP}, {SENTINEL_GLYPH_SLOT}, {SENTINEL_GLYPH_ID});"
        ),
        (
            "INSERT INTO pet_spell (guid, spell, active) "
            f"VALUES ({sentinel_id}, {SENTINEL_PET_SPELL_ID}, {SENTINEL_PET_SPELL_ACTIVE});"
        ),
        (
            "SELECT 'GA', guildId, achievement, date, guids FROM guild_achievement "
            f"WHERE guildId = {sentinel_id} AND achievement = {SENTINEL_ACHIEVEMENT_ID};"
        ),
        (
            "SELECT 'GAP', guildId, criteria, counter, date, completedGuid "
            "FROM guild_achievement_progress "
            f"WHERE guildId = {sentinel_id} AND criteria = {SENTINEL_CRITERIA_ID};"
        ),
        (
            "SELECT 'AT', arenaTeamId, name, captainGuid, type, rating FROM arena_team "
            f"WHERE arenaTeamId = {sentinel_id};"
        ),
        (
            "SELECT 'ATM', arenaTeamId, guid, personalRating FROM arena_team_member "
            f"WHERE arenaTeamId = {sentinel_id} AND guid = {sentinel_id};"
        ),
        (
            "SELECT 'INST', instanceId, data, completedEncountersMask, entranceWorldSafeLocId "
            f"FROM instance WHERE instanceId = {sentinel_id};"
        ),
        (
            "SELECT 'GBT', guildid, TabId, TabName, TabIcon, TabText "
            f"FROM guild_bank_tab WHERE guildid = {sentinel_id} AND TabId = {SENTINEL_GUILD_TAB_ID};"
        ),
        (
            "SELECT 'BGDATA', guid, instanceId, team, joinX, joinY, joinZ, joinO, "
            "joinMapId, taxiStart, taxiEnd, mountSpell, queueId "
            f"FROM character_battleground_data WHERE guid = {sentinel_id};"
        ),
        (
            "SELECT 'CA', guid, achievement, date FROM character_achievement "
            f"WHERE guid = {sentinel_id} AND achievement = {SENTINEL_ACHIEVEMENT_ID};"
        ),
        (
            "SELECT 'CAP', guid, criteria, counter, date FROM character_achievement_progress "
            f"WHERE guid = {sentinel_id} AND criteria = {SENTINEL_CRITERIA_ID};"
        ),
        (
            "SELECT 'CGLYPH', guid, talentGroup, glyphSlot, glyphId FROM character_glyphs "
            f"WHERE guid = {sentinel_id} AND talentGroup = {SENTINEL_GLYPH_TALENT_GROUP} "
            f"AND glyphSlot = {SENTINEL_GLYPH_SLOT};"
        ),
        (
            "SELECT 'PETSP', guid, spell, active FROM pet_spell "
            f"WHERE guid = {sentinel_id} AND spell = {SENTINEL_PET_SPELL_ID};"
        ),
        "ROLLBACK;",
    ]
    return "\n".join(lines) + "\n"


def evaluate_schema_output(stdout: str) -> dict[str, list[str]]:
    present: dict[str, set[str]] = {t: set() for t in EXPECTED_TABLE_COLUMNS}
    for raw in stdout.splitlines():
        line = raw.strip()
        if not line:
            continue
        parts = line.split("\t")
        if len(parts) == 2 and parts[0] in present:
            present[parts[0]].add(parts[1])
    missing: dict[str, list[str]] = {}
    for table, cols in sorted(EXPECTED_TABLE_COLUMNS.items()):
        absent = [c for c in cols if c not in present[table]]
        if absent:
            missing[table] = absent
    return missing


def evaluate_roundtrip_output(stdout: str, sentinel_id: int = SENTINEL_ID) -> list[str]:
    rows: dict[str, list[str]] = {}
    for raw in stdout.splitlines():
        if not raw.strip():
            continue
        parts = raw.split("\t")
        rows[parts[0]] = parts[1:]
    expected: dict[str, list[str]] = {
        "PRECHECK": ["0"],
        "GA": [str(sentinel_id), str(SENTINEL_ACHIEVEMENT_ID), str(SENTINEL_UNIX_DATE), f"{sentinel_id},"],
        "GAP": [str(sentinel_id), str(SENTINEL_CRITERIA_ID), "0", str(SENTINEL_UNIX_DATE), "0"],
        "AT": [str(sentinel_id), SENTINEL_TEAM_NAME, str(sentinel_id), "2", "1500"],
        "ATM": [str(sentinel_id), str(sentinel_id), "1500"],
        "INST": [
            str(sentinel_id),
            SENTINEL_INSTANCE_DATA,
            str(SENTINEL_INSTANCE_MASK),
            str(SENTINEL_SAFE_LOC_ID),
        ],
        "GBT": [
            str(sentinel_id),
            str(SENTINEL_GUILD_TAB_ID),
            SENTINEL_GUILD_TAB_NAME,
            SENTINEL_GUILD_TAB_ICON,
            SENTINEL_GUILD_TAB_TEXT,
        ],
        "BGDATA": [
            str(sentinel_id),
            "0",
            str(SENTINEL_BG_TEAM),
            SENTINEL_BG_JOIN_X,
            SENTINEL_BG_JOIN_Y,
            SENTINEL_BG_JOIN_Z,
            SENTINEL_BG_JOIN_O,
            str(SENTINEL_BG_JOIN_MAP_ID),
            str(SENTINEL_BG_TAXI_START),
            str(SENTINEL_BG_TAXI_END),
            str(SENTINEL_BG_MOUNT_SPELL),
            str(SENTINEL_BG_QUEUE_ID),
        ],
        "CA": [str(sentinel_id), str(SENTINEL_ACHIEVEMENT_ID), str(SENTINEL_UNIX_DATE)],
        "CAP": [str(sentinel_id), str(SENTINEL_CRITERIA_ID), "7", str(SENTINEL_UNIX_DATE)],
        "CGLYPH": [
            str(sentinel_id),
            str(SENTINEL_GLYPH_TALENT_GROUP),
            str(SENTINEL_GLYPH_SLOT),
            str(SENTINEL_GLYPH_ID),
        ],
        "PETSP": [
            str(sentinel_id),
            str(SENTINEL_PET_SPELL_ID),
            str(SENTINEL_PET_SPELL_ACTIVE),
        ],
    }
    mismatches: list[str] = []
    for tag, want in expected.items():
        got = rows.get(tag)
        if got != want:
            mismatches.append(f"{tag}: expected {want!r}, got {got!r}")
    return mismatches


def run_mariadb_sql(sql: str) -> str:
    proc = subprocess.run(
        ["sudo", "-n", "mariadb", "-BN"],
        input=sql,
        text=True,
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip()
        raise RuntimeError(f"mariadb exited with {proc.returncode}: {detail}")
    return proc.stdout


def run_verification(
    schema: str,
    *,
    schema_only: bool = False,
    runner: SqlRunner = run_mariadb_sql,
) -> DurabilityCheckReport:
    safe_schema = validate_sandbox_schema(schema, "characters schema")
    missing = evaluate_schema_output(runner(build_schema_check_sql(safe_schema)))
    mismatches: list[str] = []
    if not schema_only and not missing:
        mismatches = evaluate_roundtrip_output(runner(build_roundtrip_sql(safe_schema)))
    mode = "schema-only" if schema_only else "schema+roundtrip"
    return DurabilityCheckReport(
        schema=safe_schema,
        mode=mode,
        passed=(not missing and not mismatches),
        missing_columns=missing,
        mismatches=mismatches,
    )


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--schema", default=DEFAULT_QA_CHARACTERS_SCHEMA, help="Target QA schema (default: qa_characters)")
    parser.add_argument("--schema-only", action="store_true", help="Only verify INFORMATION_SCHEMA columns")
    parser.add_argument("--dry-run", action="store_true", help="Print SQL without invoking mariadb")
    parser.add_argument("--json", action="store_true", help="Emit JSON verdict")
    args = parser.parse_args(argv)

    safe_schema = validate_sandbox_schema(args.schema, "characters schema")
    if args.dry_run:
        sys.stdout.write(build_schema_check_sql(safe_schema))
        if not args.schema_only:
            sys.stdout.write(build_roundtrip_sql(safe_schema))
        return 0

    report = run_verification(safe_schema, schema_only=args.schema_only)
    if args.json:
        print(json.dumps(report.to_dict(), indent=2, sort_keys=True))
    elif report.passed:
        print(f"PASS ({report.mode}) on {report.schema}")
    else:
        print(f"FAIL ({report.mode}) on {report.schema}: missing={report.missing_columns} mismatches={report.mismatches}")
    return 0 if report.passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
