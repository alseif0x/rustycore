#!/usr/bin/env python3
"""Lean sandbox-first QA CLI for the persistent RustyCore `qa_*` MariaDB sandbox.

Targets `/home/server/trinity-legacy-install/etc/qa-{bnetserver,worldserver}.conf`
(ports 16819/16881/16885/16886, schemas `qa_auth`/`qa_characters`/`qa_world`/`qa_hotfixes`,
PID/state dir `/tmp/rustycore-qa-sandbox/`).

Never touches live systemd units, `target/deploy/live/*`, live ports (1119/8081/8085/8086),
or live schemas (`auth`/`characters`/`world`/`hotfixes`).
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import signal
import socket
import subprocess
import sys
import time
from typing import Any

_QA_DIR = str(Path(__file__).resolve().parent)
if _QA_DIR not in sys.path:
    sys.path.insert(0, _QA_DIR)

from qa_lib.config import (  # noqa: E402
    ConfigError,
    DEFAULT_BOT_ENV_LOCAL,
    DEFAULT_QA_BNET_CONF,
    DEFAULT_QA_WORLD_CONF,
    SandboxConfig,
    account_password_env_key,
    load_sandbox_config,
    parse_env_file,
    redact_mapping,
    validate_sandbox_exec_path,
    validate_sandbox_port,
    validate_sandbox_schema,
)

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_STATE_DIR = Path(os.environ.get("QA_SANDBOX_STATE_DIR", "/tmp/rustycore-qa-sandbox"))
DEFAULT_WORLD_EXEC = REPO_ROOT / "target" / "debug" / "world-server"
DEFAULT_BNET_EXEC = REPO_ROOT / "target" / "debug" / "bnet-server"
DEFAULT_BOT_CONFIG = REPO_ROOT / "tools" / "wow-test-bot" / "config.json"
DEFAULT_BOT_CONFIG_EXAMPLE = REPO_ROOT / "tools" / "wow-test-bot" / "config.example.json"
TEST_BOT_CHARACTER_GUIDS = (14, 15, 16, 17, 18)


class SandboxError(RuntimeError):
    """Raised when a sandbox safety guard or lifecycle operation fails."""


@dataclass(frozen=True)
class ProcessRecord:
    """Tracked sandbox daemon PID + Linux procfs start time to guard against PID reuse."""

    name: str
    pid: int
    starttime: int | None
    executable: str
    log_path: str


def port_is_listening(host: str, port: int, timeout: float = 0.25) -> bool:
    """Return True if a TCP listener accepts connections on `(host, port)`."""
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.settimeout(timeout)
    try:
        return sock.connect_ex((host, port)) == 0
    finally:
        sock.close()


def _read_proc_stat_info(pid: int) -> tuple[str, int] | None:
    """Read Linux `/proc/<pid>/stat` `(state, starttime_ticks)`, or None if absent."""
    stat_path = Path(f"/proc/{pid}/stat")
    try:
        raw = stat_path.read_text(encoding="utf-8")
    except OSError:
        return None
    rparen = raw.rfind(")")
    if rparen < 0:
        return None
    fields = raw[rparen + 2 :].split()
    # After ') ': fields[0] is state (field 3), fields[19] is starttime (field 22).
    if len(fields) <= 19:
        return None
    try:
        return fields[0], int(fields[19])
    except ValueError:
        return None


def read_proc_starttime(pid: int) -> int | None:
    """Read Linux `/proc/<pid>/stat` field 22 (process start ticks), or None if absent."""
    info = _read_proc_stat_info(pid)
    return None if info is None else info[1]


def pid_is_alive(pid: int, expected_starttime: int | None = None) -> bool:
    """Check whether `pid` is live (non-zombie) and still has the expected procfs starttime."""
    if pid <= 0:
        return False
    # Reap if `pid` is a terminated direct child of the current process (e.g., in-process tests).
    try:
        waited_pid, _ = os.waitpid(pid, os.WNOHANG)
        if waited_pid == pid:
            return False
    except ChildProcessError:
        pass
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    info = _read_proc_stat_info(pid)
    if info is not None:
        state, actual_starttime = info
        if state in ("Z", "X"):
            return False
        if expected_starttime is not None and actual_starttime != expected_starttime:
            return False
    return True


def build_reset_sql(
    auth_db: str,
    char_db: str,
    world_port: int,
    realm_id: int,
    character_guids: tuple[int, ...] = TEST_BOT_CHARACTER_GUIDS,
) -> str:
    """Build the fast SQL statements resetting test-bot state in `qa_auth` + `qa_characters`."""
    safe_auth = validate_sandbox_schema(auth_db, "auth_db")
    safe_char = validate_sandbox_schema(char_db, "char_db")
    safe_port = validate_sandbox_port(world_port, "world_port")
    if realm_id <= 0:
        raise ConfigError(f"realm_id must be positive, got {realm_id}")
    guid_list = ", ".join(str(int(g)) for g in character_guids)
    return "\n".join(
        [
            f"UPDATE `{safe_char}`.characters SET online = 0;",
            f"UPDATE `{safe_char}`.characters SET deleteDate = NULL WHERE guid IN ({guid_list});",
            f"DELETE FROM `{safe_char}`.character_declinedname WHERE guid IN ({guid_list});",
            f"DELETE FROM `{safe_char}`.group_member WHERE memberGuid IN ({guid_list});",
            f"UPDATE `{safe_auth}`.account SET online = 0;",
            f"UPDATE `{safe_auth}`.realmlist",
            "   SET address = '127.0.0.1',",
            "       localAddress = '127.0.0.1',",
            f"       port = {safe_port}",
            f" WHERE id = {realm_id};",
        ]
    )


def _state_file(state_dir: Path) -> Path:
    return state_dir / "state.json"


def load_state(state_dir: Path) -> dict[str, Any]:
    path = _state_file(state_dir)
    if not path.is_file():
        return {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, json.JSONDecodeError):
        return {}


def save_state(state_dir: Path, data: dict[str, Any]) -> None:
    state_dir.mkdir(parents=True, exist_ok=True)
    tmp = state_dir / "state.json.tmp"
    tmp.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    tmp.replace(_state_file(state_dir))


def _write_pid_file(state_dir: Path, name: str, pid: int) -> None:
    state_dir.mkdir(parents=True, exist_ok=True)
    (state_dir / f"{name}.pid").write_text(f"{pid}\n", encoding="utf-8")


def _remove_pid_file(state_dir: Path, name: str) -> None:
    try:
        (state_dir / f"{name}.pid").unlink()
    except FileNotFoundError:
        pass


def _resolve_bnet_exec(explicit: Path | None) -> Path:
    if explicit is not None:
        return validate_sandbox_exec_path(explicit, "bnet-exec")
    candidates = [
        DEFAULT_BNET_EXEC,
        REPO_ROOT / "target" / "release" / "bnet-server",
    ]
    for candidate in candidates:
        if candidate.is_file():
            return validate_sandbox_exec_path(candidate, "bnet-exec")
    return validate_sandbox_exec_path(DEFAULT_BNET_EXEC, "bnet-exec")


def _resolve_bot_exec(explicit: Path | None) -> Path:
    if explicit is not None:
        return validate_sandbox_exec_path(explicit, "bot-exec")
    candidates = [
        REPO_ROOT / "target" / "debug" / "wow-test-bot",
        REPO_ROOT / "tools" / "wow-test-bot" / "target" / "debug" / "wow-test-bot",
        REPO_ROOT / "target" / "release" / "wow-test-bot",
        REPO_ROOT / "tools" / "wow-test-bot" / "target" / "release" / "wow-test-bot",
    ]
    for candidate in candidates:
        if candidate.is_file():
            return validate_sandbox_exec_path(candidate, "bot-exec")
    return validate_sandbox_exec_path(candidates[0], "bot-exec")


def _resolve_bot_config(explicit: Path | None) -> Path:
    if explicit is not None:
        return explicit
    if DEFAULT_BOT_CONFIG.is_file():
        return DEFAULT_BOT_CONFIG
    return DEFAULT_BOT_CONFIG_EXAMPLE


def _wait_for_port(
    host: str,
    port: int,
    *,
    timeout: float,
    proc: subprocess.Popen[bytes] | None = None,
    label: str = "service",
    log_path: Path | None = None,
) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if port_is_listening(host, port):
            return
        if proc is not None and proc.poll() is not None:
            hint = f" (see {log_path})" if log_path else ""
            raise SandboxError(
                f"{label} exited prematurely with code {proc.returncode} before listening on {host}:{port}{hint}"
            )
        time.sleep(0.2)
    hint = f" (see {log_path})" if log_path else ""
    raise SandboxError(f"timed out after {timeout:.1f}s waiting for {label} on {host}:{port}{hint}")


def _terminate_recorded_process(
    state_dir: Path,
    name: str,
    record: dict[str, Any] | None,
    *,
    timeout: float = 15.0,
) -> dict[str, Any]:
    pid: int | None = None
    starttime: int | None = None
    if isinstance(record, dict) and isinstance(record.get("pid"), int):
        pid = record["pid"]
        st = record.get("starttime")
        starttime = st if isinstance(st, int) else None
    else:
        pid_file = state_dir / f"{name}.pid"
        if pid_file.is_file():
            try:
                pid = int(pid_file.read_text(encoding="utf-8").strip())
            except ValueError:
                pid = None

    if pid is None:
        _remove_pid_file(state_dir, name)
        return {"name": name, "status": "not-tracked"}

    if not pid_is_alive(pid, starttime):
        _remove_pid_file(state_dir, name)
        return {"name": name, "pid": pid, "status": "already-stopped"}

    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        _remove_pid_file(state_dir, name)
        return {"name": name, "pid": pid, "status": "already-stopped"}

    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not pid_is_alive(pid, starttime):
            _remove_pid_file(state_dir, name)
            return {"name": name, "pid": pid, "status": "stopped"}
        time.sleep(0.15)

    try:
        os.kill(pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    time.sleep(0.2)
    _remove_pid_file(state_dir, name)
    return {"name": name, "pid": pid, "status": "killed"}


def cmd_reset(args: argparse.Namespace) -> int:
    cfg = load_sandbox_config(args.bnet_conf, args.world_conf)
    auth_db = validate_sandbox_schema(args.auth_db or cfg.login_db.database, "auth_db")
    char_db = validate_sandbox_schema(args.char_db or cfg.character_db.database, "char_db")
    world_port = validate_sandbox_port(
        args.world_port if args.world_port is not None else cfg.world_port, "world_port"
    )
    instance_port = validate_sandbox_port(
        args.instance_port if args.instance_port is not None else cfg.instance_port,
        "instance_port",
    )
    realm_id = args.realm_id if args.realm_id is not None else cfg.realm_id

    if port_is_listening(cfg.bind_ip, world_port):
        raise SandboxError(
            f"refusing to reset {auth_db}/{char_db}: sandbox world-server is listening on "
            f"{cfg.bind_ip}:{world_port} (run `tools/qa/sandbox.py stop` first)"
        )
    if port_is_listening(cfg.bind_ip, instance_port):
        raise SandboxError(
            f"refusing to reset {auth_db}/{char_db}: sandbox instance listener is active on "
            f"{cfg.bind_ip}:{instance_port} (run `tools/qa/sandbox.py stop` first)"
        )

    sql = build_reset_sql(auth_db, char_db, world_port, realm_id)
    if args.dry_run:
        print(sql)
        return 0

    t0 = time.monotonic()
    proc = subprocess.run(
        ["sudo", "-n", "mariadb", "-BN"],
        input=sql,
        text=True,
        capture_output=True,
        check=False,
    )
    if proc.returncode != 0:
        detail = (proc.stderr or proc.stdout).strip()
        raise SandboxError(f"mariadb reset failed (exit {proc.returncode}): {detail}")
    elapsed_ms = (time.monotonic() - t0) * 1000.0
    print(
        f"qa-sandbox: reset {auth_db} + {char_db} "
        f"(realm {realm_id} -> 127.0.0.1:{world_port}) in {elapsed_ms:.0f}ms"
    )
    return 0


def build_world_command(
    world_exec: Path,
    world_conf: Path,
    *,
    state_dir: Path,
    declined_names: bool = False,
) -> tuple[list[str], Path | None]:
    """Assemble the `world-server` command line and optional `DeclinedNames=1` overlay dir."""
    safe_exec = validate_sandbox_exec_path(world_exec, "world-exec")
    cmd = [str(safe_exec), "--config", str(world_conf)]
    overlay_dir: Path | None = None
    if declined_names:
        overlay_dir = state_dir / "world-conf.d"
        overlay_dir.mkdir(parents=True, exist_ok=True)
        (overlay_dir / "99-qa-declined-names.conf").write_text(
            "DeclinedNames = 1\n", encoding="utf-8"
        )
        cmd.extend(["--config-dir", str(overlay_dir)])
    return cmd, overlay_dir


def cmd_start(args: argparse.Namespace) -> int:
    cfg = load_sandbox_config(args.bnet_conf, args.world_conf)
    state_dir: Path = args.state_dir
    state_dir.mkdir(parents=True, exist_ok=True)
    Path(cfg.logs_dir).mkdir(parents=True, exist_ok=True)

    world_exec = validate_sandbox_exec_path(args.world_exec or DEFAULT_WORLD_EXEC, "world-exec")
    bnet_exec = _resolve_bnet_exec(args.bnet_exec)
    state = load_state(state_dir)

    bnet_already_up = port_is_listening(cfg.bind_ip, cfg.bnet_rest_port)
    world_already_up = port_is_listening(cfg.bind_ip, cfg.world_port)

    if world_already_up and not args.reuse_running:
        raise SandboxError(
            f"sandbox world-server is already listening on {cfg.bind_ip}:{cfg.world_port}; "
            "pass --reuse-running to keep it or run `tools/qa/sandbox.py stop` first"
        )

    bnet_proc: subprocess.Popen[bytes] | None = None
    bnet_log = state_dir / "bnet.log"
    if not bnet_already_up and not args.skip_bnet:
        if not bnet_exec.is_file():
            raise SandboxError(f"bnet-server binary not found: {bnet_exec}")
        with bnet_log.open("wb") as log_handle:
            bnet_proc = subprocess.Popen(
                [str(bnet_exec), "--config", str(cfg.bnet_conf)],
                stdout=log_handle,
                stderr=subprocess.STDOUT,
                start_new_session=True,
                cwd=str(REPO_ROOT),
            )
        _write_pid_file(state_dir, "bnet", bnet_proc.pid)
        state["bnet"] = {
            "pid": bnet_proc.pid,
            "starttime": read_proc_starttime(bnet_proc.pid),
            "executable": str(bnet_exec),
            "log_path": str(bnet_log),
            "rpc_port": cfg.bnet_rpc_port,
            "rest_port": cfg.bnet_rest_port,
        }
        save_state(state_dir, state)
        _wait_for_port(
            cfg.bind_ip,
            cfg.bnet_rest_port,
            timeout=min(args.timeout, 30.0),
            proc=bnet_proc,
            label="bnet-server",
            log_path=bnet_log,
        )

    world_proc: subprocess.Popen[bytes] | None = None
    world_log = state_dir / "world.log"
    if not world_already_up:
        if not world_exec.is_file():
            raise SandboxError(f"world-server binary not found: {world_exec}")
        world_cmd, overlay_dir = build_world_command(
            world_exec,
            cfg.world_conf,
            state_dir=state_dir,
            declined_names=args.declined_names,
        )
        world_env = os.environ.copy()
        dump_dir_str = ""
        if args.dump_dir is not None:
            dump_dir: Path = args.dump_dir.expanduser().resolve()
            dump_dir.mkdir(parents=True, exist_ok=True)
            world_env["RUSTYCORE_PACKET_DUMP_DIR"] = str(dump_dir)
            dump_dir_str = str(dump_dir)
        else:
            world_env.pop("RUSTYCORE_PACKET_DUMP_DIR", None)

        with world_log.open("wb") as log_handle:
            world_proc = subprocess.Popen(
                world_cmd,
                stdout=log_handle,
                stderr=subprocess.STDOUT,
                env=world_env,
                start_new_session=True,
                cwd=str(REPO_ROOT),
            )
        _write_pid_file(state_dir, "world", world_proc.pid)
        state["world"] = {
            "pid": world_proc.pid,
            "starttime": read_proc_starttime(world_proc.pid),
            "executable": str(world_exec),
            "log_path": str(world_log),
            "world_port": cfg.world_port,
            "instance_port": cfg.instance_port,
            "dump_dir": dump_dir_str,
            "declined_names": bool(args.declined_names),
            "config_dir": str(overlay_dir) if overlay_dir else "",
        }
        save_state(state_dir, state)
        _wait_for_port(
            cfg.bind_ip,
            cfg.world_port,
            timeout=args.timeout,
            proc=world_proc,
            label="world-server",
            log_path=world_log,
        )

    summary = collect_status(cfg, state_dir)
    if args.json:
        print(json.dumps(summary, indent=2, sort_keys=True))
    else:
        print(
            f"qa-sandbox: ready "
            f"(bnet={cfg.bind_ip}:{cfg.bnet_rest_port} {'reused' if bnet_already_up else 'started'}, "
            f"world={cfg.bind_ip}:{cfg.world_port}/{cfg.instance_port} "
            f"{'reused' if world_already_up else 'started'})"
        )
    return 0


def cmd_stop(args: argparse.Namespace) -> int:
    cfg = load_sandbox_config(args.bnet_conf, args.world_conf)
    state_dir: Path = args.state_dir
    state = load_state(state_dir)

    targets = ["world"] if args.world_only else ["world", "bnet"]
    results = []
    for name in targets:
        res = _terminate_recorded_process(
            state_dir, name, state.get(name), timeout=args.timeout
        )
        results.append(res)
        state.pop(name, None)

    if state:
        save_state(state_dir, state)
    else:
        try:
            _state_file(state_dir).unlink()
        except FileNotFoundError:
            pass

    still_listening = []
    check_ports = [cfg.world_port, cfg.instance_port]
    if not args.world_only:
        check_ports.append(cfg.bnet_rest_port)
    for port in check_ports:
        if port_is_listening(cfg.bind_ip, port):
            still_listening.append(port)

    payload = {
        "stopped": results,
        "still_listening_ports": still_listening,
    }
    if args.json:
        print(json.dumps(payload, indent=2, sort_keys=True))
    else:
        summary = ", ".join(f"{r['name']}={r['status']}" for r in results)
        print(f"qa-sandbox: stop ({summary})")
        if still_listening:
            print(
                f"warning: untracked listener still active on {cfg.bind_ip} ports {still_listening}",
                file=sys.stderr,
            )
    return 1 if still_listening else 0


def collect_status(cfg: SandboxConfig, state_dir: Path) -> dict[str, Any]:
    """Gather current sandbox daemon PIDs and live port readiness without secrets."""
    state = load_state(state_dir)

    def _service_info(name: str) -> dict[str, Any]:
        rec = state.get(name) if isinstance(state.get(name), dict) else {}
        pid = rec.get("pid") if isinstance(rec.get("pid"), int) else None
        starttime = rec.get("starttime") if isinstance(rec.get("starttime"), int) else None
        alive = pid_is_alive(pid, starttime) if pid is not None else False
        return {
            "pid": pid,
            "alive": alive,
            "executable": rec.get("executable", ""),
            "log_path": rec.get("log_path", ""),
            **(
                {
                    "dump_dir": rec.get("dump_dir", ""),
                    "declined_names": bool(rec.get("declined_names", False)),
                }
                if name == "world"
                else {}
            ),
        }

    ports = {
        "bnet_rpc": {
            "port": cfg.bnet_rpc_port,
            "listening": port_is_listening(cfg.bind_ip, cfg.bnet_rpc_port),
        },
        "bnet_rest": {
            "port": cfg.bnet_rest_port,
            "listening": port_is_listening(cfg.bind_ip, cfg.bnet_rest_port),
        },
        "world": {
            "port": cfg.world_port,
            "listening": port_is_listening(cfg.bind_ip, cfg.world_port),
        },
        "instance": {
            "port": cfg.instance_port,
            "listening": port_is_listening(cfg.bind_ip, cfg.instance_port),
        },
    }
    ready = bool(ports["bnet_rest"]["listening"] and ports["world"]["listening"])
    return {
        "ready": ready,
        "bind_ip": cfg.bind_ip,
        "state_dir": str(state_dir),
        "config": cfg.redacted_summary(),
        "ports": ports,
        "bnet": _service_info("bnet"),
        "world": _service_info("world"),
    }


def cmd_status(args: argparse.Namespace) -> int:
    cfg = load_sandbox_config(args.bnet_conf, args.world_conf)
    status = collect_status(cfg, args.state_dir)
    if args.json:
        print(json.dumps(status, indent=2, sort_keys=True))
    else:
        p = status["ports"]
        print(
            f"qa-sandbox: {'READY' if status['ready'] else 'STOPPED'} "
            f"(bind={cfg.bind_ip} "
            f"bnet_rpc:{p['bnet_rpc']['port']}={'up' if p['bnet_rpc']['listening'] else 'down'} "
            f"bnet_rest:{p['bnet_rest']['port']}={'up' if p['bnet_rest']['listening'] else 'down'} "
            f"world:{p['world']['port']}={'up' if p['world']['listening'] else 'down'} "
            f"instance:{p['instance']['port']}={'up' if p['instance']['listening'] else 'down'})"
        )
        for svc in ("bnet", "world"):
            info = status[svc]
            if info["pid"] is not None:
                print(
                    f"  {svc}: pid={info['pid']} alive={info['alive']} "
                    f"exec={info['executable'] or '<unknown>'}"
                )
    return 0 if status["ready"] else 1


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
        raise SandboxError("--account must be non-empty")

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
            raise SandboxError(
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
        raise SandboxError(f"plan file does not exist: {plan}")
    try:
        json.loads(plan.read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise SandboxError(f"plan file {plan} is not valid JSON: {exc}") from exc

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
        raise SandboxError(f"--creature-entry must be positive, got {creature_entry}")
    if quest_id <= 0:
        raise SandboxError(f"--quest-id must be positive, got {quest_id}")
    if level is not None and not (1 <= level <= 80):
        raise SandboxError(f"--level must be in 1..80, got {level}")
    if xp is not None and xp < 0:
        raise SandboxError(f"--xp must be non-negative, got {xp}")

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
        raise SandboxError(f"wow-test-bot binary not found: {bot_exec}")
    if not port_is_listening(cfg.bind_ip, cfg.world_port):
        raise SandboxError(
            f"sandbox world-server is not listening on {cfg.bind_ip}:{cfg.world_port} "
            "(run `tools/qa/sandbox.py start` first)"
        )
    report_path.parent.mkdir(parents=True, exist_ok=True)
    proc = subprocess.run(cmd, env=env, timeout=timeout, check=False)
    return proc.returncode


def cmd_run_bot(args: argparse.Namespace) -> int:
    cfg = load_sandbox_config(args.bnet_conf, args.world_conf)
    bot_exec = _resolve_bot_exec(args.bot_exec)
    bot_config = _resolve_bot_config(args.config)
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
    cfg = load_sandbox_config(args.bnet_conf, args.world_conf)
    bot_exec = _resolve_bot_exec(args.bot_exec)
    bot_config = _resolve_bot_config(args.config)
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
    cfg = load_sandbox_config(args.bnet_conf, args.world_conf)
    bot_exec = _resolve_bot_exec(args.bot_exec)
    bot_config = _resolve_bot_config(args.config)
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


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="sandbox.py",
        description="Manage the persistent local RustyCore qa_* sandbox (16819/16881/16885/16886).",
    )
    parser.add_argument(
        "--bnet-conf",
        type=Path,
        default=DEFAULT_QA_BNET_CONF,
        help=f"Sandbox bnetserver.conf (default: {DEFAULT_QA_BNET_CONF})",
    )
    parser.add_argument(
        "--world-conf",
        type=Path,
        default=DEFAULT_QA_WORLD_CONF,
        help=f"Sandbox worldserver.conf (default: {DEFAULT_QA_WORLD_CONF})",
    )
    parser.add_argument(
        "--state-dir",
        type=Path,
        default=DEFAULT_STATE_DIR,
        help=f"PID/state directory (default: {DEFAULT_STATE_DIR})",
    )

    sub = parser.add_subparsers(dest="command", required=True)

    p_reset = sub.add_parser("reset", help="Reset qa_auth + qa_characters test-bot rows (<0.1s)")
    p_reset.add_argument("--auth-db", help="Override QA auth schema (default from qa-worldserver.conf)")
    p_reset.add_argument("--char-db", help="Override QA characters schema (default from qa-worldserver.conf)")
    p_reset.add_argument("--world-port", type=int, help="Override sandbox world port check/realmlist port")
    p_reset.add_argument("--instance-port", type=int, help="Override sandbox instance port check")
    p_reset.add_argument("--realm-id", type=int, help="Override realm ID in realmlist")
    p_reset.add_argument("--dry-run", action="store_true", help="Print SQL without executing mariadb")
    p_reset.set_defaults(func=cmd_reset)

    p_start = sub.add_parser("start", help="Start sandbox bnet-server + world-server")
    p_start.add_argument("--world-exec", type=Path, help=f"world-server binary (default: {DEFAULT_WORLD_EXEC})")
    p_start.add_argument("--bnet-exec", type=Path, help=f"bnet-server binary (default: {DEFAULT_BNET_EXEC})")
    p_start.add_argument("--dump-dir", type=Path, help="Enable RUSTYCORE_PACKET_DUMP_DIR into this directory")
    p_start.add_argument(
        "--declined-names",
        action="store_true",
        help="Enable DeclinedNames = 1 via a temporary --config-dir overlay",
    )
    p_start.add_argument("--skip-bnet", action="store_true", help="Do not spawn bnet-server")
    p_start.add_argument("--reuse-running", action="store_true", help="Reuse an already-running sandbox world-server")
    p_start.add_argument("--timeout", type=float, default=120.0, help="Readiness timeout in seconds (default: 120)")
    p_start.add_argument("--json", action="store_true", help="Print JSON status output")
    p_start.set_defaults(func=cmd_start)

    p_stop = sub.add_parser("stop", help="Stop tracked sandbox daemons")
    p_stop.add_argument("--world-only", action="store_true", help="Stop only world-server and keep bnet-server")
    p_stop.add_argument("--timeout", type=float, default=15.0, help="Graceful SIGTERM wait in seconds")
    p_stop.add_argument("--json", action="store_true", help="Print JSON stop output")
    p_stop.set_defaults(func=cmd_stop)

    p_status = sub.add_parser("status", help="Inspect sandbox PIDs and listening ports")
    p_status.add_argument("--json", action="store_true", help="Print JSON status output")
    p_status.set_defaults(func=cmd_status)

    p_bot = sub.add_parser("run-bot", help="Run wow-test-bot against the qa_* sandbox")
    p_bot.add_argument("--account", required=True, help="Bot account email (e.g. TESTBOT1@bot.local)")
    p_bot.add_argument("--plan", type=Path, required=True, help="JSON --cast-lifecycle-plan file")
    p_bot.add_argument("--report", type=Path, help="Output JSON report path")
    p_bot.add_argument("--bot-exec", type=Path, help="wow-test-bot binary path")
    p_bot.add_argument("--config", type=Path, help="Bot config JSON (default: tools/wow-test-bot/config.json)")
    p_bot.add_argument(
        "--env-file",
        type=Path,
        default=DEFAULT_BOT_ENV_LOCAL,
        help=f"Dotenv credentials file (default: {DEFAULT_BOT_ENV_LOCAL})",
    )
    p_bot.add_argument("--timeout", type=float, help="Subprocess timeout in seconds")
    p_bot.add_argument("--extra-arg", action="append", default=[], help="Extra flag passed to wow-test-bot")
    p_bot.add_argument("--dry-run", action="store_true", help="Print redacted invocation without executing")
    p_bot.set_defaults(func=cmd_run_bot)

    p_quest = sub.add_parser(
        "quest-turnin",
        help="Run a guarded quest turn-in (and optional level-up) on a disposable sandbox TESTBOT",
    )
    p_quest.add_argument("--account", required=True, help="Bot account email (e.g. TESTBOT2@bot.local)")
    p_quest.add_argument("--creature-entry", type=int, required=True, help="Questgiver creature entry")
    p_quest.add_argument("--quest-id", type=int, required=True, help="Quest ID to seed and turn in")
    p_quest.add_argument("--level", type=int, help="Optional level to seed before login (restored afterwards)")
    p_quest.add_argument("--xp", type=int, help="Optional XP to seed before login (restored afterwards)")
    p_quest.add_argument(
        "--expect-level-up",
        action="store_true",
        help="Assert SMSG_LEVEL_UP_INFO and DB level increment before restore",
    )
    p_quest.add_argument("--objectives", help="Optional comma-separated storage:data objective rows")
    p_quest.add_argument("--reward-choice-item", type=int, default=0, help="Optional reward choice item ID")
    p_quest.add_argument(
        "--expect-system-chat",
        action="append",
        default=[],
        help="Required SMSG_CHAT system message substring (repeatable)",
    )
    p_quest.add_argument("--no-relocate", action="store_true", help="Do not relocate character near questgiver")
    p_quest.add_argument("--quest-timeout", type=int, default=20, help="Quest interaction timeout seconds")
    p_quest.add_argument("--report", type=Path, help="Output JSON report path")
    p_quest.add_argument("--bot-exec", type=Path, help="wow-test-bot binary path")
    p_quest.add_argument("--config", type=Path, help="Bot config JSON (default: tools/wow-test-bot/config.json)")
    p_quest.add_argument(
        "--env-file",
        type=Path,
        default=DEFAULT_BOT_ENV_LOCAL,
        help=f"Dotenv credentials file (default: {DEFAULT_BOT_ENV_LOCAL})",
    )
    p_quest.add_argument("--timeout", type=float, help="Subprocess timeout in seconds")
    p_quest.add_argument("--extra-arg", action="append", default=[], help="Extra flag passed to wow-test-bot")
    p_quest.add_argument("--dry-run", action="store_true", help="Print redacted invocation without executing")
    p_quest.set_defaults(func=cmd_quest_turnin)

    p_chat = sub.add_parser(
        "chat-check",
        help="Run a sandbox login-only chat say/veto and system-message verification",
    )
    p_chat.add_argument("--account", required=True, help="Bot account email (e.g. TESTBOT2@bot.local)")
    p_chat.add_argument("--say", action="append", default=[], help="Line to say that must echo back (repeatable)")
    p_chat.add_argument(
        "--blocked",
        action="append",
        default=[],
        help="Line to say that must NOT echo back (repeatable)",
    )
    p_chat.add_argument(
        "--expect-system-chat",
        action="append",
        default=[],
        help="Required SMSG_CHAT system message substring (repeatable)",
    )
    p_chat.add_argument("--report", type=Path, help="Output JSON report path")
    p_chat.add_argument("--bot-exec", type=Path, help="wow-test-bot binary path")
    p_chat.add_argument("--config", type=Path, help="Bot config JSON (default: tools/wow-test-bot/config.json)")
    p_chat.add_argument(
        "--env-file",
        type=Path,
        default=DEFAULT_BOT_ENV_LOCAL,
        help=f"Dotenv credentials file (default: {DEFAULT_BOT_ENV_LOCAL})",
    )
    p_chat.add_argument("--timeout", type=float, help="Subprocess timeout in seconds")
    p_chat.add_argument("--extra-arg", action="append", default=[], help="Extra flag passed to wow-test-bot")
    p_chat.add_argument("--dry-run", action="store_true", help="Print redacted invocation without executing")
    p_chat.set_defaults(func=cmd_chat_check)

    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        return int(args.func(args))
    except (ConfigError, SandboxError) as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
