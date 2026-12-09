#!/usr/bin/env python3
"""Live QA verification for `example.milestones` against the persistent `qa_*` sandbox (#1464).

Exercises:
  1. `chat-veto`: greeting received, allowed say echoed by the bot's own sender GUID,
     and a blocked say line not echoed (when `blocked_words` includes the word).
  2. `chat-control`: control run without `blocked_words` proving the exact same line
     is echoed back to the sender when not blocked (#1463 review follow-up).
  3. `quest-levelup`: guarded quest turn-in (Quest 783 "A Threat Within" at Marshal
     McBride, entry 197) with the disposable TESTBOT seeded at level 1, XP 399 (one
     XP short of level 2), verifying:
       - `SMSG_QUEST_GIVER_QUEST_COMPLETE` + `character_queststatus_rewarded`,
       - `SMSG_LEVEL_UP_INFO` (level 2) + DB level advance,
       - module `SMSG_CHAT` system messages:
         * `Quest 783 done: 1 this session.`
         * `Milestone reached: level 2!`
       - post-run restore of `characters` (`level`, `xp`, `money`, position) and
         quest tables back to their pre-run snapshot.

Never touches live services, live ports, or live schemas.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
import subprocess
import sys
from typing import Any

_QA_DIR = str(Path(__file__).resolve().parent)
if _QA_DIR not in sys.path:
    sys.path.insert(0, _QA_DIR)

import sandbox  # noqa: E402
from qa_lib.config import (  # noqa: E402
    DEFAULT_BOT_ENV_LOCAL,
    DEFAULT_QA_BNET_CONF,
    DEFAULT_QA_WORLD_CONF,
    SandboxConfig,
    load_sandbox_config,
)

DEFAULT_ACCOUNT = "TESTBOT2@bot.local"
DEFAULT_QUEST_CREATURE_ENTRY = 197
DEFAULT_QUEST_ID = 783
DEFAULT_SEED_LEVEL = 1
DEFAULT_SEED_XP = 399
DEFAULT_ALLOWED_SAY = "milestones live hello"
DEFAULT_BLOCKED_SAY = "this contains a forbidden word"


@dataclass(frozen=True)
class MilestonesVerdict:
    phase: str
    passed: bool
    details: dict[str, Any]


def evaluate_chat_report(
    report: dict[str, Any],
    *,
    expect_allowed: str | None,
    expect_blocked: str | None,
    expect_system: list[str],
) -> MilestonesVerdict:
    """Validate a `wow-test-bot` JSON report from a `chat-check` run."""
    results = report.get("results") or []
    if not results:
        return MilestonesVerdict("chat", False, {"error": "empty results"})
    bot = results[0]
    chat_say = bot.get("chat_say") or {}
    echoed = set(chat_say.get("echoed") or [])
    blocked_echoed = set(chat_say.get("blocked_echoed") or [])
    missing_system = list(chat_say.get("missing_system") or [])

    ok = bool(bot.get("player_login_verified")) and bool(chat_say.get("passed"))
    if expect_allowed is not None and expect_allowed not in echoed:
        ok = False
    if expect_blocked is not None and expect_blocked in blocked_echoed:
        ok = False
    if missing_system:
        ok = False
    for needle in expect_system:
        if needle not in (chat_say.get("expected_system") or []):
            ok = False

    return MilestonesVerdict(
        phase="chat-control" if expect_blocked is None else "chat-veto",
        passed=ok,
        details={
            "character_guid": bot.get("character_guid"),
            "echoed": sorted(echoed),
            "blocked_echoed": sorted(blocked_echoed),
            "missing_system": missing_system,
            "chat_received_count": len(bot.get("chat_received") or []),
        },
    )


def evaluate_quest_levelup_report(
    report: dict[str, Any],
    *,
    quest_id: int,
    expected_level: int,
    expected_system: list[str],
) -> MilestonesVerdict:
    """Validate a `wow-test-bot` JSON report from a guarded `quest-turnin` + level-up run."""
    results = report.get("results") or []
    if not results:
        return MilestonesVerdict("quest-levelup", False, {"error": "empty results"})
    bot = results[0]
    chat_say = bot.get("chat_say") or {}
    missing_system = list(chat_say.get("missing_system") or [])
    system_texts = [
        entry.get("text", "")
        for entry in (bot.get("chat_received") or [])
        if entry.get("msg_type") == 0
    ]
    all_expected_seen = all(
        any(needle in text for text in system_texts) for needle in expected_system
    )

    ok = (
        bool(bot.get("player_login_verified"))
        and bool(bot.get("quest_smoke_passed"))
        and bool(bot.get("quest_complete_sent"))
        and bool(bot.get("quest_offer_reward_seen"))
        and bool(bot.get("quest_choose_reward_sent"))
        and bool(bot.get("quest_reward_complete_seen"))
        and bool(bot.get("quest_rewarded_db_verified"))
        and bot.get("quest_level_up_seen") == expected_level
        and bot.get("quest_db_level_after") == expected_level
        and bot.get("quest_character_restored") is True
        and bool(chat_say.get("passed"))
        and not missing_system
        and all_expected_seen
        and quest_id in (bot.get("quest_ids_seen") or [])
    )
    return MilestonesVerdict(
        phase="quest-levelup",
        passed=ok,
        details={
            "character_guid": bot.get("character_guid"),
            "quest_id": quest_id,
            "quest_reward_xp_seen": bot.get("quest_reward_xp_seen"),
            "quest_level_up_seen": bot.get("quest_level_up_seen"),
            "quest_db_level_after": bot.get("quest_db_level_after"),
            "quest_character_restored": bot.get("quest_character_restored"),
            "quest_failure": bot.get("quest_failure"),
            "quest_restore_failure": bot.get("quest_restore_failure"),
            "system_messages": system_texts,
            "missing_system": missing_system,
        },
    )


def _run_sandbox_cmd(cmd: list[str], env: dict[str, str], report_path: Path, timeout: float) -> tuple[int, dict[str, Any]]:
    report_path.parent.mkdir(parents=True, exist_ok=True)
    proc = subprocess.run(cmd, env=env, timeout=timeout, check=False)
    report: dict[str, Any] = {}
    if report_path.is_file():
        report = json.loads(report_path.read_text(encoding="utf-8"))
    return proc.returncode, report


def run_phase(
    cfg: SandboxConfig,
    *,
    phase: str,
    account: str,
    state_dir: Path,
    bot_exec: Path,
    bot_config: Path,
    env_file: Path | None,
    allowed_say: str,
    blocked_say: str,
    creature_entry: int,
    quest_id: int,
    seed_level: int,
    seed_xp: int,
    timeout: float,
    dry_run: bool,
) -> MilestonesVerdict:
    report_dir = state_dir / "reports"
    if phase == "chat-veto":
        report_path = report_dir / "milestones-chat-veto.json"
        expect_system = ["Welcome"]
        cmd, env = sandbox.build_chat_check_invocation(
            cfg,
            account=account,
            report=report_path,
            bot_exec=bot_exec,
            bot_config=bot_config,
            env_file=env_file,
            say_lines=[allowed_say],
            blocked_lines=[blocked_say],
            expect_system_chat=expect_system,
        )
        if dry_run:
            return MilestonesVerdict(phase, True, {"cmd": cmd, "report": str(report_path)})
        rc, report = _run_sandbox_cmd(cmd, env, report_path, timeout)
        verdict = evaluate_chat_report(
            report,
            expect_allowed=allowed_say,
            expect_blocked=blocked_say,
            expect_system=expect_system,
        )
        return MilestonesVerdict(
            phase,
            verdict.passed and rc == 0,
            {**verdict.details, "rc": rc, "report": str(report_path)},
        )

    if phase == "chat-control":
        report_path = report_dir / "milestones-chat-control.json"
        expect_system = ["Welcome"]
        cmd, env = sandbox.build_chat_check_invocation(
            cfg,
            account=account,
            report=report_path,
            bot_exec=bot_exec,
            bot_config=bot_config,
            env_file=env_file,
            say_lines=[blocked_say],
            blocked_lines=[],
            expect_system_chat=expect_system,
        )
        if dry_run:
            return MilestonesVerdict(phase, True, {"cmd": cmd, "report": str(report_path)})
        rc, report = _run_sandbox_cmd(cmd, env, report_path, timeout)
        verdict = evaluate_chat_report(
            report,
            expect_allowed=blocked_say,
            expect_blocked=None,
            expect_system=expect_system,
        )
        return MilestonesVerdict(
            phase,
            verdict.passed and rc == 0,
            {**verdict.details, "rc": rc, "report": str(report_path)},
        )

    if phase == "quest-levelup":
        report_path = report_dir / "milestones-quest-levelup.json"
        expected_level = seed_level + 1
        expect_system = [
            f"Quest {quest_id} done: 1 this session.",
            f"Milestone reached: level {expected_level}!",
        ]
        cmd, env = sandbox.build_quest_turnin_invocation(
            cfg,
            account=account,
            creature_entry=creature_entry,
            quest_id=quest_id,
            report=report_path,
            bot_exec=bot_exec,
            bot_config=bot_config,
            env_file=env_file,
            level=seed_level,
            xp=seed_xp,
            expect_level_up=True,
            expect_system_chat=expect_system,
            relocate=True,
            quest_timeout_secs=20,
        )
        if dry_run:
            return MilestonesVerdict(phase, True, {"cmd": cmd, "report": str(report_path)})
        rc, report = _run_sandbox_cmd(cmd, env, report_path, timeout)
        verdict = evaluate_quest_levelup_report(
            report,
            quest_id=quest_id,
            expected_level=expected_level,
            expected_system=expect_system,
        )
        return MilestonesVerdict(
            phase,
            verdict.passed and rc == 0,
            {**verdict.details, "rc": rc, "report": str(report_path)},
        )

    raise ValueError(f"unknown phase: {phase}")


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="verify_milestones_live.py",
        description="Verify example.milestones live hooks (chat veto + control, quest_rewarded, level_changed) on the qa_* sandbox.",
    )
    parser.add_argument(
        "--phase",
        choices=("chat-veto", "chat-control", "quest-levelup"),
        required=True,
        help="Verification phase to run against the active sandbox world-server",
    )
    parser.add_argument("--bnet-conf", type=Path, default=DEFAULT_QA_BNET_CONF)
    parser.add_argument("--world-conf", type=Path, default=DEFAULT_QA_WORLD_CONF)
    parser.add_argument("--state-dir", type=Path, default=sandbox.DEFAULT_STATE_DIR)
    parser.add_argument("--account", default=DEFAULT_ACCOUNT)
    parser.add_argument("--bot-exec", type=Path)
    parser.add_argument("--config", type=Path)
    parser.add_argument("--env-file", type=Path, default=DEFAULT_BOT_ENV_LOCAL)
    parser.add_argument("--allowed-say", default=DEFAULT_ALLOWED_SAY)
    parser.add_argument("--blocked-say", default=DEFAULT_BLOCKED_SAY)
    parser.add_argument("--creature-entry", type=int, default=DEFAULT_QUEST_CREATURE_ENTRY)
    parser.add_argument("--quest-id", type=int, default=DEFAULT_QUEST_ID)
    parser.add_argument("--seed-level", type=int, default=DEFAULT_SEED_LEVEL)
    parser.add_argument("--seed-xp", type=int, default=DEFAULT_SEED_XP)
    parser.add_argument("--timeout", type=float, default=60.0)
    parser.add_argument("--dry-run", action="store_true")
    return parser


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    cfg = load_sandbox_config(args.bnet_conf, args.world_conf)
    bot_exec = sandbox._resolve_bot_exec(args.bot_exec)
    bot_config = sandbox._resolve_bot_config(args.config)
    verdict = run_phase(
        cfg,
        phase=args.phase,
        account=args.account,
        state_dir=args.state_dir,
        bot_exec=bot_exec,
        bot_config=bot_config,
        env_file=args.env_file,
        allowed_say=args.allowed_say,
        blocked_say=args.blocked_say,
        creature_entry=args.creature_entry,
        quest_id=args.quest_id,
        seed_level=args.seed_level,
        seed_xp=args.seed_xp,
        timeout=args.timeout,
        dry_run=args.dry_run,
    )
    print(json.dumps({"phase": verdict.phase, "passed": verdict.passed, "details": verdict.details}, indent=2, sort_keys=True))
    return 0 if verdict.passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
