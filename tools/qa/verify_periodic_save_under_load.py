#!/usr/bin/env python3
"""Plan builder and artifact verifier for #47 multi-client online periodic-save QA.

Validates that multiple authenticated build-54261 clients stay online while
`Player::SaveToDB` periodic autosaves fire staggered across
`[interval / 2, interval * 3 / 2]` (`Player.cpp:17628-17630`), persist updated
positions and played time while `characters.online == 1`, and restore those
exact coordinates after an abrupt `world-server` restart without client logout.
"""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import json
import math
from pathlib import Path
import re
import sys
from typing import Any

CHARACTERS = (15, 16, 17, 18)
NORTHSHIRE_ORIGIN = (-8948.0, -80.0, 88.78)
NORTHSHIRE_LANE_GAP = 2.5
INSTANCE_INFO = 0x2634
LOGOUT_COMPLETE = 0x2684
POSITION_TOLERANCE = 0.05

ANSI_ESCAPE_RE = re.compile(r"\x1b\[[0-9;]*m")
SAVE_COMMIT_RE = re.compile(
    r"(?P<ts>\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z).*?"
    r"(?:"
    r"Player::SaveToDB represented save committed in one CharacterDatabase transaction.*?"
    r"guid=(?P<guid_after>\d+)\s+statement_count=(?P<stmts_after>\d+)"
    r"|"
    r"guid=(?P<guid_before>\d+)\s+statement_count=(?P<stmts_before>\d+).*?"
    r"Player::SaveToDB represented save committed in one CharacterDatabase transaction"
    r")"
)
QUEUE_RE = re.compile(
    r"command_full=(?P<command_full>\d+)\s+"
    r"command_disconnected=(?P<command_disconnected>\d+)\s+"
    r"command_stale=(?P<command_stale>\d+)\s+"
    r"retry_full=(?P<retry_full>\d+)"
)
TICK_ABANDON_MARKER = "Abandoning the canonical map tick"


class PeriodicSaveVerificationError(RuntimeError):
    """Raised when a periodic-save-under-load QA invariant is violated."""


def _parse_utc(value: str) -> datetime:
    normalized = value[:-1] + "+00:00" if value.endswith("Z") else value
    parsed = datetime.fromisoformat(normalized)
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return parsed.astimezone(timezone.utc)


def target_position(
    character_guid: int,
    origin: tuple[float, float, float] = NORTHSHIRE_ORIGIN,
    *,
    step_x: float = 4.0,
) -> tuple[float, float, float]:
    """Deterministic distinct Northshire target coordinates per QA character."""
    try:
        lane = CHARACTERS.index(character_guid)
    except ValueError as exc:
        raise PeriodicSaveVerificationError(
            f"unsupported character_guid {character_guid}; expected one of {CHARACTERS}"
        ) from exc
    x, y, z = origin
    return (round(x + step_x, 4), round(y + lane * NORTHSHIRE_LANE_GAP, 4), round(z, 4))


def build_online_periodic_save_plan(
    character_guid: int,
    interval_ms: int,
    origin: tuple[float, float, float] = NORTHSHIRE_ORIGIN,
    *,
    hold_intervals: float = 2.5,
) -> dict[str, Any]:
    """Build Phase-1 bot plan: move to target and hold online past periodic saves.

    The bot deliberately expects an abrupt server disconnect (no logout save)
    after the periodic-save hold window so only online periodic saves can
    persist the moved coordinates.
    """
    if interval_ms <= 0:
        raise PeriodicSaveVerificationError("interval_ms must be positive")
    hold_ms = max(1_000, int(round(interval_ms * hold_intervals)))
    tx, ty, tz = target_position(character_guid, origin)
    return {
        "character_guid": character_guid,
        "actions": [
            {"action": "wait", "milliseconds": 1_500},
            {
                "action": "movement",
                "kind": "heartbeat",
                "time_ms": 1_500,
                "x": tx,
                "y": ty,
                "z": tz,
                "orientation": 0.0,
            },
            {"action": "request_raid_info"},
            {"action": "wait", "milliseconds": hold_ms},
        ],
        "expect": [
            {
                "event": "packet",
                "connection": "realm",
                "opcode": INSTANCE_INFO,
                "body_hex": "00000000",
            }
        ],
        "finish_policy": "disconnect",
        "timeout_ms": hold_ms + 30_000,
    }


def build_post_restart_verify_plan(
    character_guid: int,
    expected_pos: tuple[float, float, float],
) -> dict[str, Any]:
    """Build Phase-2 bot plan: log back in after restart and confirm logout."""
    del expected_pos  # Verified against LoginVerifyWorld / movement_state in bot report.
    return {
        "character_guid": character_guid,
        "actions": [
            {"action": "wait", "milliseconds": 1_000},
        ],
        "finish_policy": "logout",
        "expect": [
            {
                "event": "packet",
                "connection": "realm",
                "opcode": LOGOUT_COMPLETE,
                "body_hex": "",
            }
        ],
        "timeout_ms": 30_000,
    }


def parse_periodic_save_log(log_text: str) -> dict[str, Any]:
    """Extract timestamped periodic save commits, queue totals, and tick errors."""
    saves_by_guid: dict[int, list[dict[str, Any]]] = {}
    queue_samples: list[dict[str, int]] = []
    abandoned_ticks = 0

    for raw_line in log_text.splitlines():
        line = ANSI_ESCAPE_RE.sub("", raw_line)
        if TICK_ABANDON_MARKER in line:
            abandoned_ticks += 1
        match = SAVE_COMMIT_RE.search(line)
        if match:
            guid = int(match.group("guid_after") or match.group("guid_before"))
            stmts = int(match.group("stmts_after") or match.group("stmts_before"))
            saves_by_guid.setdefault(guid, []).append(
                {
                    "timestamp": match.group("ts"),
                    "statement_count": stmts,
                }
            )
        qmatch = QUEUE_RE.search(line)
        if qmatch:
            queue_samples.append({k: int(v) for k, v in qmatch.groupdict().items()})

    return {
        "saves_by_guid": saves_by_guid,
        "queue_samples": queue_samples,
        "abandoned_ticks": abandoned_ticks,
    }


def _distance(a: tuple[float, float, float], b: tuple[float, float, float]) -> float:
    return math.sqrt((a[0] - b[0]) ** 2 + (a[1] - b[1]) ** 2 + (a[2] - b[2]) ** 2)


def verify_periodic_save_run(
    *,
    log_text: str,
    interval_ms: int,
    login_completed_utc: str,
    restart_utc: str,
    baseline_db: dict[int, dict[str, Any]],
    pre_restart_db: dict[int, dict[str, Any]],
    post_restart_login_positions: dict[int, tuple[float, float, float]],
    expected_targets: dict[int, tuple[float, float, float]],
    min_online_saves: int = 1,
    require_stagger: bool = True,
) -> dict[str, Any]:
    """Verify all #47 periodic-save-under-load invariants on a completed run."""
    parsed = parse_periodic_save_log(log_text)
    if parsed["abandoned_ticks"] > 0:
        raise PeriodicSaveVerificationError(
            f"server abandoned {parsed['abandoned_ticks']} canonical map ticks during periodic saves"
        )
    if not parsed["queue_samples"]:
        raise PeriodicSaveVerificationError("no registry queue counter samples found in server log")
    for idx, sample in enumerate(parsed["queue_samples"]):
        nonzero = {k: v for k, v in sample.items() if v != 0}
        if nonzero:
            raise PeriodicSaveVerificationError(
                f"non-zero queue counter in sample #{idx}: {nonzero}"
            )

    login_dt = _parse_utc(login_completed_utc)
    restart_dt = _parse_utc(restart_utc)
    if restart_dt <= login_dt:
        raise PeriodicSaveVerificationError("restart_utc must be strictly after login_completed_utc")

    min_delay_s = max(0.0, (interval_ms / 2.0) / 1000.0 - 1.0)
    max_delay_s = ((interval_ms * 1.5) / 1000.0) + 5.0

    first_save_offsets_s: dict[int, float] = {}
    online_save_counts: dict[int, int] = {}

    for guid, target in sorted(expected_targets.items()):
        commits = parsed["saves_by_guid"].get(guid, [])
        online_commits = [
            row
            for row in commits
            if login_dt <= _parse_utc(row["timestamp"]) < restart_dt
        ]
        online_save_counts[guid] = len(online_commits)
        if len(online_commits) < min_online_saves:
            raise PeriodicSaveVerificationError(
                f"character {guid} recorded {len(online_commits)} online periodic saves "
                f"before restart; expected at least {min_online_saves}"
            )
        first_offset = (_parse_utc(online_commits[0]["timestamp"]) - login_dt).total_seconds()
        first_save_offsets_s[guid] = round(first_offset, 3)
        if not (min_delay_s <= first_offset <= max_delay_s):
            raise PeriodicSaveVerificationError(
                f"character {guid} first periodic save at +{first_offset:.3f}s fell outside "
                f"C++ [interval/2, interval*3/2] window [{min_delay_s:.3f}s, {max_delay_s:.3f}s]"
            )

        base_row = baseline_db.get(guid)
        pre_row = pre_restart_db.get(guid)
        if base_row is None or pre_row is None:
            raise PeriodicSaveVerificationError(f"missing baseline or pre-restart DB row for {guid}")
        if int(pre_row["online"]) != 1:
            raise PeriodicSaveVerificationError(
                f"character {guid} was offline (online={pre_row['online']}) in pre-restart DB snapshot; "
                "must remain online so periodic save, not logout, persists state"
            )
        if int(pre_row["totaltime"]) <= int(base_row["totaltime"]):
            raise PeriodicSaveVerificationError(
                f"character {guid} totaltime did not advance before restart "
                f"({base_row['totaltime']} -> {pre_row['totaltime']})"
            )
        pre_pos = (
            float(pre_row["position_x"]),
            float(pre_row["position_y"]),
            float(pre_row["position_z"]),
        )
        if _distance(pre_pos, target) > POSITION_TOLERANCE:
            raise PeriodicSaveVerificationError(
                f"character {guid} pre-restart DB position {pre_pos} does not match target {target}"
            )

        restored_pos = post_restart_login_positions.get(guid)
        if restored_pos is None:
            raise PeriodicSaveVerificationError(
                f"missing post-restart LoginVerifyWorld position for character {guid}"
            )
        if _distance(restored_pos, target) > POSITION_TOLERANCE:
            raise PeriodicSaveVerificationError(
                f"character {guid} restored position {restored_pos} after abrupt restart "
                f"does not match periodically-saved target {target}"
            )

    if require_stagger and len(first_save_offsets_s) >= 2:
        spread = max(first_save_offsets_s.values()) - min(first_save_offsets_s.values())
        if spread <= 0.0:
            raise PeriodicSaveVerificationError(
                "all characters fired their first periodic save at the exact same instant; "
                "expected C++ Player::LoadFromDB randomization spread"
            )

    return {
        "passed": True,
        "characters": sorted(expected_targets),
        "interval_ms": interval_ms,
        "online_save_counts": online_save_counts,
        "first_save_offsets_s": first_save_offsets_s,
        "queue_sample_count": len(parsed["queue_samples"]),
        "abandoned_ticks": parsed["abandoned_ticks"],
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report-input", type=Path, required=True)
    parser.add_argument("--world-log", type=Path, required=True)
    args = parser.parse_args(argv)

    payload = json.loads(args.report_input.read_text(encoding="utf-8"))
    result = verify_periodic_save_run(
        log_text=args.world_log.read_text(encoding="utf-8"),
        interval_ms=int(payload["interval_ms"]),
        login_completed_utc=payload["login_completed_utc"],
        restart_utc=payload["restart_utc"],
        baseline_db={int(k): v for k, v in payload["baseline_db"].items()},
        pre_restart_db={int(k): v for k, v in payload["pre_restart_db"].items()},
        post_restart_login_positions={
            int(k): tuple(v) for k, v in payload["post_restart_login_positions"].items()
        },
        expected_targets={int(k): tuple(v) for k, v in payload["expected_targets"].items()},
        min_online_saves=int(payload.get("min_online_saves", 1)),
        require_stagger=bool(payload.get("require_stagger", True)),
    )
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
