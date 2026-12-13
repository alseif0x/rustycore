"""Bot invocation builders and QA bot CLI commands for `tools/qa/sandbox.py`."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys

from qa_lib.config import (
    SandboxConfig,
    account_password_env_key,
    load_sandbox_config,
    parse_env_file,
    redact_mapping,
    validate_sandbox_exec_path,
)


def _sandbox():
    import sandbox  # late import preserves test monkeypatches on `sandbox.*`
    return sandbox


def _build_bot_base_env(
    cfg: SandboxConfig,
    *,
    account: str,
    bot_config: Path,
    env_file: Path | None,
    base_env: dict[str, str] | None = None,
) -> dict[str, str]:
    """Assemble sandbox-pinned env vars for `wow-test-bot` without echoing secrets."""
    if not account or not account.strip():
        raise _sandbox().SandboxError("--account must be non-empty")

    env = dict(os.environ if base_env is None else base_env)
    # Load passwords from `.env.local` if present, without clobbering caller-set env vars.
    if env_file is not None and env_file.is_file():
        for k, v in parse_env_file(env_file).items():
            env.setdefault(k, v)

    # Always pin sandbox endpoints and sandbox worldserver.conf (never live defaults!).
    env["BNET_HOST"] = cfg.bind_ip
    env["BNET_PORT"] = str(cfg.bnet_rest_port)
    env["WORLD_HOST"] = cfg.bind_ip
    env["WORLD_PORT"] = str(cfg.world_port)
    env["INSTANCE_PORT"] = str(cfg.instance_port)
    env["REALM_ID"] = str(cfg.realm_id)
    env["WOW_BOT_DB_CONF"] = str(cfg.world_conf)

    # Ensure password key exists either in env or in bot config (do not leak value).
    per_acc_key = account_password_env_key(account)
    if not env.get("WOW_BOT_PASSWORD") and not env.get(per_acc_key):
        if not bot_config.is_file():
            raise _sandbox().SandboxError(
                f"no bot password in env ({per_acc_key} / WOW_BOT_PASSWORD) "
                f"and config not found: {bot_config}"
            )
    return env


def build_bot_invocation(
    cfg: SandboxConfig,
    *,
    account: str,
    plan: Path,
    report: Path,
    bot_exec: Path,
    bot_config: Path,
    env_file: Path | None,
    base_env: dict[str, str] | None = None,
    extra_args: list[str] | None = None,
) -> tuple[list[str], dict[str, str]]:
    """Build sandbox-targeted `wow-test-bot` argv and env without echoing secrets."""
    safe_bot = validate_sandbox_exec_path(bot_exec, "bot-exec")
    if not plan.is_file():
        raise _sandbox().SandboxError(f"plan file does not exist: {plan}")
    try:
        json.loads(plan.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise _sandbox().SandboxError(f"plan file {plan} is not valid JSON: {exc}") from exc

    env = _build_bot_base_env(
        cfg,
        account=account,
        bot_config=bot_config,
        env_file=env_file,
        base_env=base_env,
    )

    cmd = [
        str(safe_bot),
        "--config",
        str(bot_config),
        "--single",
        account,
        "--cast-lifecycle",
        "--cast-lifecycle-plan",
        str(plan),
        "--report",
        str(report),
    ]
    if extra_args:
        cmd.extend(extra_args)
    return cmd, env


def build_quest_turnin_invocation(
    cfg: SandboxConfig,
    *,
    account: str,
    creature_entry: int,
    quest_id: int,
    report: Path,
    bot_exec: Path,
    bot_config: Path,
    env_file: Path | None,
    level: int | None = None,
    xp: int | None = None,
    expect_level_up: bool = False,
    objectives: str | None = None,
    reward_choice_item: int = 0,
    expect_system_chat: list[str] | None = None,
    relocate: bool = True,
    quest_timeout_secs: int = 20,
    base_env: dict[str, str] | None = None,
    extra_args: list[str] | None = None,
) -> tuple[list[str], dict[str, str]]:
    """Build a guarded sandbox `wow-test-bot` quest turn-in (and optional level-up) run.

    The bot snapshots `characters` (including level, xp, money, position) and
    quest tables before pre-login seeding and restores them after logout/disconnect.
    """
    safe_bot = validate_sandbox_exec_path(bot_exec, "bot-exec")
    if creature_entry <= 0:
        raise _sandbox().SandboxError(f"--creature-entry must be positive, got {creature_entry}")
    if quest_id <= 0:
        raise _sandbox().SandboxError(f"--quest-id must be positive, got {quest_id}")
    if level is not None and not (1 <= level <= 80):
        raise _sandbox().SandboxError(f"--level must be in 1..80, got {level}")
    if xp is not None and xp < 0:
        raise _sandbox().SandboxError(f"--xp must be non-negative, got {xp}")

    env = _build_bot_base_env(
        cfg,
        account=account,
        bot_config=bot_config,
        env_file=env_file,
        base_env=base_env,
    )
    if expect_system_chat:
        env["WOW_BOT_EXPECT_SYSTEM_CHAT"] = "|".join(expect_system_chat)

    cmd = [
        str(safe_bot),
        "--config",
        str(bot_config),
        "--single",
        account,
        "--quest-smoke",
        "--quest-creature-entry",
        str(creature_entry),
        "--expect-quest",
        str(quest_id),
        "--quest-turn-in",
        "--quest-timeout",
        str(quest_timeout_secs),
        "--report",
        str(report),
    ]
    if relocate:
        cmd.append("--quest-relocate")
    if level is not None:
        cmd.extend(["--quest-set-level", str(level)])
    if xp is not None:
        cmd.extend(["--quest-set-xp", str(xp)])
    if expect_level_up:
        cmd.append("--quest-expect-level-up")
    if objectives:
        cmd.extend(["--quest-objectives", objectives])
    if reward_choice_item > 0:
        cmd.extend(["--quest-reward-choice-item", str(reward_choice_item)])
    if extra_args:
        cmd.extend(extra_args)
    return cmd, env


def build_chat_check_invocation(
    cfg: SandboxConfig,
    *,
    account: str,
    report: Path,
    bot_exec: Path,
    bot_config: Path,
    env_file: Path | None,
    say_lines: list[str] | None = None,
    blocked_lines: list[str] | None = None,
    expect_system_chat: list[str] | None = None,
    base_env: dict[str, str] | None = None,
    extra_args: list[str] | None = None,
) -> tuple[list[str], dict[str, str]]:
    """Build a sandbox login-only chat/system-message verification run."""
    safe_bot = validate_sandbox_exec_path(bot_exec, "bot-exec")
    env = _build_bot_base_env(
        cfg,
        account=account,
        bot_config=bot_config,
        env_file=env_file,
        base_env=base_env,
    )
    if say_lines:
        env["WOW_BOT_CHAT_SAY"] = "|".join(say_lines)
    else:
        env.pop("WOW_BOT_CHAT_SAY", None)
    if blocked_lines:
        env["WOW_BOT_CHAT_SAY_BLOCKED"] = "|".join(blocked_lines)
    else:
        env.pop("WOW_BOT_CHAT_SAY_BLOCKED", None)
    if expect_system_chat:
        env["WOW_BOT_EXPECT_SYSTEM_CHAT"] = "|".join(expect_system_chat)
    else:
        env.pop("WOW_BOT_EXPECT_SYSTEM_CHAT", None)

    cmd = [
        str(safe_bot),
        "--config",
        str(bot_config),
        "--single",
        account,
        "--login-only",
        "--report",
        str(report),
    ]
    if extra_args:
        cmd.extend(extra_args)
    return cmd, env


def _execute_or_dry_run_bot(
    cfg: SandboxConfig,
    *,
    account: str,
    cmd: list[str],
    env: dict[str, str],
    report_path: Path,
    bot_exec: Path,
    dry_run: bool,
    timeout: float | None,
) -> int:
    if dry_run:
        preview_keys = (
            "BNET_HOST",
            "BNET_PORT",
            "WORLD_HOST",
            "WORLD_PORT",
            "INSTANCE_PORT",
            "REALM_ID",
            "WOW_BOT_DB_CONF",
            "WOW_BOT_CHAT_SAY",
            "WOW_BOT_CHAT_SAY_BLOCKED",
            "WOW_BOT_EXPECT_SYSTEM_CHAT",
            "WOW_BOT_PASSWORD",
            account_password_env_key(account),
        )
        sandbox_env_preview = redact_mapping({k: env[k] for k in preview_keys if k in env})
        print(
            json.dumps(
                {"cmd": cmd, "env": sandbox_env_preview, "report": str(report_path)},
                indent=2,
                sort_keys=True,
            )
        )
        return 0

    if not bot_exec.is_file():
        raise _sandbox().SandboxError(f"wow-test-bot binary not found: {bot_exec}")
    if not _sandbox().port_is_listening(cfg.bind_ip, cfg.world_port):
        raise _sandbox().SandboxError(
            f"sandbox world-server is not listening on {cfg.bind_ip}:{cfg.world_port} "
            "(run `tools/qa/sandbox.py start` first)"
        )
    report_path.parent.mkdir(parents=True, exist_ok=True)
    proc = subprocess.run(cmd, env=env, timeout=timeout, check=False)
    return proc.returncode


def cmd_run_bot(args: argparse.Namespace) -> int:
    cfg = _sandbox().load_sandbox_config(args.bnet_conf, args.world_conf)
    bot_exec = _sandbox()._resolve_bot_exec(args.bot_exec)
    bot_config = _sandbox()._resolve_bot_config(args.config)
    state_dir: Path = args.state_dir

    if args.report is not None:
        report_path = args.report.expanduser()
    else:
        safe_name = re.sub(r"[^A-Za-z0-9_.-]+", "_", args.account)
        report_path = state_dir / "reports" / f"{safe_name}.json"

    cmd, env = build_bot_invocation(
        cfg,
        account=args.account,
        plan=args.plan.expanduser(),
        report=report_path,
        bot_exec=bot_exec,
        bot_config=bot_config,
        env_file=args.env_file,
        extra_args=args.extra_arg,
    )
    return _execute_or_dry_run_bot(
        cfg,
        account=args.account,
        cmd=cmd,
        env=env,
        report_path=report_path,
        bot_exec=bot_exec,
        dry_run=args.dry_run,
        timeout=args.timeout,
    )


def cmd_quest_turnin(args: argparse.Namespace) -> int:
    cfg = _sandbox().load_sandbox_config(args.bnet_conf, args.world_conf)
    bot_exec = _sandbox()._resolve_bot_exec(args.bot_exec)
    bot_config = _sandbox()._resolve_bot_config(args.config)
    state_dir: Path = args.state_dir

    if args.report is not None:
        report_path = args.report.expanduser()
    else:
        safe_name = re.sub(r"[^A-Za-z0-9_.-]+", "_", args.account)
        report_path = state_dir / "reports" / f"quest-turnin-{args.quest_id}-{safe_name}.json"

    cmd, env = build_quest_turnin_invocation(
        cfg,
        account=args.account,
        creature_entry=args.creature_entry,
        quest_id=args.quest_id,
        report=report_path,
        bot_exec=bot_exec,
        bot_config=bot_config,
        env_file=args.env_file,
        level=args.level,
        xp=args.xp,
        expect_level_up=args.expect_level_up,
        objectives=args.objectives,
        reward_choice_item=args.reward_choice_item,
        expect_system_chat=args.expect_system_chat,
        relocate=not args.no_relocate,
        quest_timeout_secs=args.quest_timeout,
        extra_args=args.extra_arg,
    )
    return _execute_or_dry_run_bot(
        cfg,
        account=args.account,
        cmd=cmd,
        env=env,
        report_path=report_path,
        bot_exec=bot_exec,
        dry_run=args.dry_run,
        timeout=args.timeout,
    )


def cmd_chat_check(args: argparse.Namespace) -> int:
    cfg = _sandbox().load_sandbox_config(args.bnet_conf, args.world_conf)
    bot_exec = _sandbox()._resolve_bot_exec(args.bot_exec)
    bot_config = _sandbox()._resolve_bot_config(args.config)
    state_dir: Path = args.state_dir

    if args.report is not None:
        report_path = args.report.expanduser()
    else:
        safe_name = re.sub(r"[^A-Za-z0-9_.-]+", "_", args.account)
        report_path = state_dir / "reports" / f"chat-check-{safe_name}.json"

    cmd, env = build_chat_check_invocation(
        cfg,
        account=args.account,
        report=report_path,
        bot_exec=bot_exec,
        bot_config=bot_config,
        env_file=args.env_file,
        say_lines=args.say,
        blocked_lines=args.blocked,
        expect_system_chat=args.expect_system_chat,
        extra_args=args.extra_arg,
    )
    return _execute_or_dry_run_bot(
        cfg,
        account=args.account,
        cmd=cmd,
        env=env,
        report_path=report_path,
        bot_exec=bot_exec,
        dry_run=args.dry_run,
        timeout=args.timeout,
    )
