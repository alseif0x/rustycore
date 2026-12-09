#!/usr/bin/env python3
"""Offline unit tests for `qa_lib/{wire,capture,config}`, `sandbox.py`, and `reset_qa_sandbox.sh`."""

from __future__ import annotations

import io
import json
import os
from pathlib import Path
import socket
import stat
import struct
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout

_QA_DIR = str(Path(__file__).resolve().parent)
if _QA_DIR not in sys.path:
    sys.path.insert(0, _QA_DIR)

from qa_lib import capture, config, wire  # noqa: E402
import sandbox  # noqa: E402


def _free_loopback_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def _write_sandbox_confs(
    tmp: Path,
    *,
    bnet_rpc_port: int,
    bnet_rest_port: int,
    world_port: int,
    instance_port: int,
    auth_db: str = "qa_auth",
    world_db: str = "qa_world",
    char_db: str = "qa_characters",
    hotfix_db: str = "qa_hotfixes",
    bnet_auth_db: str | None = None,
    password: str = "S3cr3tPass!",
) -> tuple[Path, Path]:
    bnet_conf = tmp / "qa-bnetserver.conf"
    world_conf = tmp / "qa-worldserver.conf"
    bnet_conf.write_text(
        "\n".join(
            [
                "# Synthetic QA bnet config",
                'BindIP = "127.0.0.1"',
                f"BattlenetPort = {bnet_rpc_port}",
                f"LoginREST.Port = {bnet_rest_port}",
                f'LoginDatabaseInfo = "127.0.0.1;3306;trinity;{password};{bnet_auth_db or auth_db}"',
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    world_conf.write_text(
        "\n".join(
            [
                "# Synthetic QA world config",
                "RealmID = 1",
                'BindIP = "127.0.0.1"',
                f'LogsDir = "{tmp / "logs"}"',
                'DataDir = "/tmp/fake-data"',
                f"WorldServerPort = {world_port}",
                f"InstanceServerPort = {instance_port}",
                f'LoginDatabaseInfo = "127.0.0.1;3306;trinity;{password};{auth_db}"',
                f'WorldDatabaseInfo = "127.0.0.1;3306;trinity;{password};{world_db}"',
                f'CharacterDatabaseInfo = "127.0.0.1;3306;trinity;{password};{char_db}"',
                f'HotfixDatabaseInfo = "127.0.0.1;3306;trinity;{password};{hotfix_db}"',
            ]
        )
        + "\n",
        encoding="utf-8",
    )
    return bnet_conf, world_conf


def _write_fake_listener_script(path: Path, port: int) -> Path:
    """Create a tiny Python executable that binds `127.0.0.1:<port>` until SIGTERM."""
    path.write_text(
        f"""#!/usr/bin/env python3
import json, os, signal, socket, sys, time
from pathlib import Path

stop = False
def _handle(_sig, _frame):
    global stop
    stop = True

signal.signal(signal.SIGTERM, _handle)
signal.signal(signal.SIGINT, _handle)

marker = os.environ.get("FAKE_DAEMON_MARKER")
if marker:
    Path(marker).write_text(json.dumps({{
        "argv": sys.argv[1:],
        "dump_dir": os.environ.get("RUSTYCORE_PACKET_DUMP_DIR", ""),
    }}))

sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
sock.bind(("127.0.0.1", {port}))
sock.listen(5)
sock.settimeout(0.1)
while not stop:
    try:
        conn, _ = sock.accept()
        conn.close()
    except socket.timeout:
        pass
sock.close()
""",
        encoding="utf-8",
    )
    path.chmod(path.stat().st_mode | stat.S_IXUSR)
    return path


class WireTests(unittest.TestCase):
    def test_guid_constructors_and_pack_unpack_roundtrip(self) -> None:
        player = wire.make_player_guid(1, 42)
        wow_acc = wire.make_wow_account_guid(9)
        bnet_acc = wire.make_bnet_account_guid(101)
        empty = (0, 0)
        full = (0x0102_0304_0506_0708, 0x1112_1314_1516_1718)

        self.assertEqual(player[0], 42)
        self.assertEqual(player[1] >> 58, wire.HIGH_GUID_PLAYER)
        self.assertEqual((player[1] >> 42) & 0x1FFF, 1)
        self.assertEqual(wow_acc[1] >> 58, wire.HIGH_GUID_WOW_ACCOUNT)
        self.assertEqual(bnet_acc[1] >> 58, wire.HIGH_GUID_BNET_ACCOUNT)

        for guid in (empty, player, wow_acc, bnet_acc, full):
            packed = wire.pack_guid(*guid)
            decoded, next_off = wire.unpack_guid(packed)
            self.assertEqual(decoded, guid)
            self.assertEqual(next_off, len(packed))

        self.assertEqual(wire.pack_guid(0, 0), b"\x00\x00")
        self.assertEqual(len(wire.pack_guid(*full)), 18)

    def test_guid_errors(self) -> None:
        with self.assertRaises(wire.WireError):
            wire.make_player_guid(0x2000, 1)
        with self.assertRaises(wire.WireError):
            wire.unpack_guid(b"\x01")  # truncated header
        with self.assertRaises(wire.WireError):
            wire.unpack_guid(b"\x03\x00\x2a")  # claims 2 low bytes, only 1 present

    def test_bitwriter_bitreader_msb_first_matches_cpp_layout(self) -> None:
        # Matches QueryPackets.cpp:209-229 exact MSB-first bit sequence:
        # is_deleted=1, name_len=10 (6 bits), 5 declined lengths of 3 (7 bits each)
        w = wire.BitWriter()
        w.write_bit(True)
        w.write_bits(10, 6)
        for _ in range(5):
            w.write_bits(3, 7)
        w.flush_bits()
        guid = wire.make_player_guid(1, 15)
        w.write_guid(guid)
        w.write_bytes(b"OK")
        raw = w.to_bytes()

        self.assertEqual(raw[:6], bytes([0x94, 0x0C, 0x18, 0x30, 0x60, 0xC0]))

        r = wire.BitReader(raw)
        self.assertTrue(r.read_bit())
        self.assertEqual(r.read_bits(6), 10)
        self.assertEqual([r.read_bits(7) for _ in range(5)], [3, 3, 3, 3, 3])
        r.align()
        self.assertEqual(r.read_guid(), guid)
        self.assertEqual(r.read_bytes(2), b"OK")
        self.assertEqual(r.remaining, 0)

        with self.assertRaises(wire.WireError):
            r.read_bit()
        with self.assertRaises(wire.WireError):
            w.write_bits(8, 3)


class CaptureTests(unittest.TestCase):
    def _write_rust_pair(
        self,
        directory: Path,
        *,
        seq: int,
        direction: str,
        connection_id: int,
        opcode: int,
        name: str,
        body: bytes,
        meta_len_override: int | None = None,
    ) -> None:
        raw = struct.pack("<H", opcode) + body
        stem = f"rust-{direction}-{seq:08d}-counter{seq}-0x{opcode:04X}-{name}-len{len(raw)}"
        (directory / f"{stem}.bin").write_bytes(raw)
        (directory / f"{stem}.meta").write_text(
            "\n".join(
                [
                    f"direction={direction}",
                    f"connection_id={connection_id}",
                    "addr=127.0.0.1:50001",
                    f"seq={seq}",
                    f"counter={seq}",
                    f"opcode=0x{opcode:04X}",
                    f"name={name}",
                    f"len={len(raw) if meta_len_override is None else meta_len_override}",
                ]
            )
            + "\n",
            encoding="utf-8",
        )

    def test_load_rust_capture_and_routing_validation(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            d = Path(td)
            self._write_rust_pair(
                d, seq=1, direction="s2c-unencrypted", connection_id=0, opcode=0x3049, name="AuthChallenge", body=b"\x01"
            )
            self._write_rust_pair(
                d, seq=5, direction="s2c", connection_id=1, opcode=0x2C36, name="SpellGo", body=b"\xAA\xBB"
            )
            self._write_rust_pair(
                d, seq=2, direction="s2c", connection_id=0, opcode=0x301B, name="QueryPlayerNamesResponse", body=b"\x00\x00\x00\x00"
            )

            encrypted = capture.load_rust_capture(d)
            self.assertEqual([p.seq for p in encrypted], [2, 5])
            self.assertEqual(encrypted[0].body, b"\x00\x00\x00\x00")
            self.assertEqual(encrypted[1].connection_id, capture.CONNECTION_INSTANCE)

            all_pkts = capture.load_rust_capture(d, include_unencrypted=True)
            self.assertEqual([p.seq for p in all_pkts], [1, 2, 5])
            self.assertFalse(all_pkts[0].encrypted)

            expected_routes = {
                0x301B: "realm",
                0x2C36: "CONNECTION_TYPE_INSTANCE",
            }
            self.assertEqual(capture.validate_connection_routing(encrypted, expected_routes), [])
            capture.assert_connection_routing(encrypted, expected_routes)

            wrong_routes = {0x301B: capture.CONNECTION_INSTANCE}
            mismatches = capture.validate_connection_routing(encrypted, wrong_routes)
            self.assertEqual(len(mismatches), 1)
            self.assertEqual(mismatches[0].opcode, 0x301B)
            with self.assertRaises(capture.CaptureError):
                capture.assert_connection_routing(encrypted, wrong_routes)

    def test_load_rust_capture_rejects_length_mismatch(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            d = Path(td)
            self._write_rust_pair(
                d, seq=1, direction="s2c", connection_id=0, opcode=0x2684, name="LogoutComplete", body=b"", meta_len_override=99
            )
            with self.assertRaises(capture.CaptureError):
                capture.load_rust_capture(d)

    def test_pkt_3_1_roundtrip_and_errors(self) -> None:
        samples = [
            capture.CapturedPacket("c2s", capture.CONNECTION_REALM, 0x3772, b"\x01\x00\x00\x00"),
            capture.CapturedPacket("s2c", capture.CONNECTION_REALM, 0x301B, b"\xDE\xAD\xBE\xEF"),
            capture.CapturedPacket("s2c", capture.CONNECTION_INSTANCE, 0x2C36, b""),
        ]
        blob = capture.write_pkt_bytes(samples, build=54261, locale="enUS")
        header, parsed = capture.parse_pkt_bytes(blob)

        self.assertEqual(header.version, capture.PKT_VERSION_3_1)
        self.assertEqual(header.build, 54261)
        self.assertEqual(header.locale, "enUS")
        self.assertEqual(len(parsed), 3)
        for orig, got in zip(samples, parsed):
            self.assertEqual((got.direction, got.connection_id, got.opcode, got.body), (orig.direction, orig.connection_id, orig.opcode, orig.body))

        with tempfile.TemporaryDirectory() as td:
            pkt_path = Path(td) / "sample.pkt"
            pkt_path.write_bytes(blob)
            _, from_disk = capture.load_pkt_file(pkt_path)
            self.assertEqual(len(from_disk), 3)

        with self.assertRaises(capture.CaptureError):
            capture.parse_pkt_bytes(b"BAD" + blob[3:])
        with self.assertRaises(capture.CaptureError):
            capture.parse_pkt_bytes(b"PKT\x00\x03" + blob[5:])
        with self.assertRaises(capture.CaptureError):
            capture.parse_pkt_bytes(blob[:-1])


class ConfigTests(unittest.TestCase):
    def test_load_sandbox_config_redacts_secrets(self) -> None:
        secret = "SuperSecretDbPassword_999"
        with tempfile.TemporaryDirectory() as td:
            bnet_conf, world_conf = _write_sandbox_confs(
                Path(td),
                bnet_rpc_port=16819,
                bnet_rest_port=16881,
                world_port=16885,
                instance_port=16886,
                password=secret,
            )
            cfg = config.load_sandbox_config(bnet_conf, world_conf)
            self.assertEqual(cfg.world_port, 16885)
            self.assertEqual(cfg.instance_port, 16886)
            self.assertEqual(cfg.login_db.database, "qa_auth")
            self.assertTrue(cfg.login_db.has_password)

            # Password must NEVER appear in repr, str, or redacted_summary JSON!
            for text in (
                repr(cfg),
                str(cfg),
                repr(cfg.login_db),
                str(cfg.login_db),
                json.dumps(cfg.redacted_summary()),
                json.dumps(cfg.login_db.redacted_summary()),
            ):
                self.assertNotIn(secret, text)

    def test_refuses_live_ports_schemas_and_deploy_paths(self) -> None:
        for live_port in (1119, 8081, 8085, 8086):
            with self.assertRaises(config.ConfigError):
                config.validate_sandbox_port(live_port)
        for live_schema in ("auth", "characters", "world", "hotfixes"):
            with self.assertRaises(config.ConfigError):
                config.validate_sandbox_schema(live_schema)

        with self.assertRaises(config.ConfigError):
            config.validate_sandbox_exec_path(Path("/home/server/rustycore/target/deploy/live/world-server"))

        with tempfile.TemporaryDirectory() as td:
            bnet_conf, world_conf = _write_sandbox_confs(
                Path(td),
                bnet_rpc_port=16819,
                bnet_rest_port=8081,  # live!
                world_port=16885,
                instance_port=16886,
            )
            with self.assertRaises(config.ConfigError):
                config.load_sandbox_config(bnet_conf, world_conf)

        with tempfile.TemporaryDirectory() as td:
            bnet_conf, world_conf = _write_sandbox_confs(
                Path(td),
                bnet_rpc_port=16819,
                bnet_rest_port=16881,
                world_port=16885,
                instance_port=16886,
                char_db="characters",  # live!
            )
            with self.assertRaises(config.ConfigError):
                config.load_sandbox_config(bnet_conf, world_conf)

    def test_parse_env_file_and_redaction(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            env_path = Path(td) / ".env.local"
            env_path.write_text(
                "# comment\n"
                'export WOW_BOT_PASSWORD="BotSecret123"\n'
                "WOW_BOT_PASSWORD_TESTBOT1_BOT_LOCAL='PerAccSecret'\n"
                "WORLD_PORT=16885\n",
                encoding="utf-8",
            )
            parsed = config.parse_env_file(env_path)
            self.assertEqual(parsed["WOW_BOT_PASSWORD"], "BotSecret123")
            self.assertEqual(parsed["WORLD_PORT"], "16885")
            redacted = config.redact_mapping(parsed)
            self.assertEqual(redacted["WOW_BOT_PASSWORD"], "<REDACTED>")
            self.assertEqual(redacted["WOW_BOT_PASSWORD_TESTBOT1_BOT_LOCAL"], "<REDACTED>")
            self.assertEqual(redacted["WORLD_PORT"], "16885")
            self.assertEqual(
                config.account_password_env_key("TESTBOT1@bot.local"),
                "WOW_BOT_PASSWORD_TESTBOT1_BOT_LOCAL",
            )


class SandboxCliTests(unittest.TestCase):
    def _run_main(self, argv: list[str]) -> tuple[int, str, str]:
        out = io.StringIO()
        err = io.StringIO()
        with redirect_stdout(out), redirect_stderr(err):
            rc = sandbox.main(argv)
        return rc, out.getvalue(), err.getvalue()

    def test_reset_refuses_when_world_port_is_listening_and_dry_run_succeeds_when_free(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            bnet_rpc = _free_loopback_port()
            bnet_rest = _free_loopback_port()
            inst_port = _free_loopback_port()

            with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
                listener.bind(("127.0.0.1", 0))
                listener.listen(1)
                busy_world_port = int(listener.getsockname()[1])

                bnet_conf, world_conf = _write_sandbox_confs(
                    tmp,
                    bnet_rpc_port=bnet_rpc,
                    bnet_rest_port=bnet_rest,
                    world_port=busy_world_port,
                    instance_port=inst_port,
                )
                rc, _, err = self._run_main(
                    [
                        "--bnet-conf",
                        str(bnet_conf),
                        "--world-conf",
                        str(world_conf),
                        "--state-dir",
                        str(tmp / "state"),
                        "reset",
                        "--dry-run",
                    ]
                )
                self.assertEqual(rc, 2)
                self.assertIn("listening", err)

            # Once closed, dry-run reset succeeds and emits safe SQL.
            rc, out, err = self._run_main(
                [
                    "--bnet-conf",
                    str(bnet_conf),
                    "--world-conf",
                    str(world_conf),
                    "--state-dir",
                    str(tmp / "state"),
                    "reset",
                    "--dry-run",
                ]
            )
            self.assertEqual(rc, 0, err)
            self.assertIn("`qa_characters`.characters", out)
            self.assertIn(f"port = {busy_world_port}", out)

    def test_reset_qa_sandbox_sh_refuses_live_world_listener_and_live_schema(self) -> None:
        script = Path(__file__).resolve().parent / "reset_qa_sandbox.sh"
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as listener:
            listener.bind(("127.0.0.1", 0))
            listener.listen(1)
            busy_port = int(listener.getsockname()[1])

            proc = subprocess.run(
                [str(script)],
                env={
                    **os.environ,
                    "QA_WORLD_PORT": str(busy_port),
                    "QA_INSTANCE_PORT": str(_free_loopback_port()),
                },
                text=True,
                capture_output=True,
                check=False,
            )
            self.assertEqual(proc.returncode, 2)
            self.assertIn("listening", proc.stderr)

        proc_live = subprocess.run(
            [str(script)],
            env={**os.environ, "QA_AUTH_DB": "auth"},
            text=True,
            capture_output=True,
            check=False,
        )
        self.assertEqual(proc_live.returncode, 2)
        self.assertIn("non-QA auth schema", proc_live.stderr)

    def test_start_status_stop_lifecycle_with_declined_names_and_dump_dir(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            bnet_rpc = _free_loopback_port()
            bnet_rest = _free_loopback_port()
            world_port = _free_loopback_port()
            inst_port = _free_loopback_port()
            state_dir = tmp / "state"
            dump_dir = tmp / "dumps"
            bnet_conf, world_conf = _write_sandbox_confs(
                tmp,
                bnet_rpc_port=bnet_rpc,
                bnet_rest_port=bnet_rest,
                world_port=world_port,
                instance_port=inst_port,
            )
            fake_bnet = _write_fake_listener_script(tmp / "fake-bnet", bnet_rest)
            fake_world = _write_fake_listener_script(tmp / "fake-world", world_port)
            marker = tmp / "world-marker.json"

            common = [
                "--bnet-conf",
                str(bnet_conf),
                "--world-conf",
                str(world_conf),
                "--state-dir",
                str(state_dir),
            ]
            old_marker = os.environ.get("FAKE_DAEMON_MARKER")
            os.environ["FAKE_DAEMON_MARKER"] = str(marker)
            try:
                rc_down, out_down, _ = self._run_main(common + ["status", "--json"])
                self.assertEqual(rc_down, 1)
                self.assertFalse(json.loads(out_down)["ready"])

                rc_start, out_start, err_start = self._run_main(
                    common
                    + [
                        "start",
                        "--bnet-exec",
                        str(fake_bnet),
                        "--world-exec",
                        str(fake_world),
                        "--dump-dir",
                        str(dump_dir),
                        "--declined-names",
                        "--timeout",
                        "5",
                        "--json",
                    ]
                )
                self.assertEqual(rc_start, 0, err_start)
                started = json.loads(out_start)
                self.assertTrue(started["ready"])
                self.assertTrue(started["bnet"]["alive"])
                self.assertTrue(started["world"]["alive"])
                self.assertTrue(started["world"]["declined_names"])
                self.assertEqual(started["world"]["dump_dir"], str(dump_dir.resolve()))

                # Verify overlay config & RUSTYCORE_PACKET_DUMP_DIR reached world-server
                world_meta = json.loads(marker.read_text(encoding="utf-8"))
                self.assertEqual(world_meta["dump_dir"], str(dump_dir.resolve()))
                self.assertIn("--config-dir", world_meta["argv"])
                overlay_file = state_dir / "world-conf.d" / "99-qa-declined-names.conf"
                self.assertIn("DeclinedNames = 1", overlay_file.read_text(encoding="utf-8"))

                # Second start without --reuse-running must fail closed.
                rc_dup, _, err_dup = self._run_main(
                    common + ["start", "--bnet-exec", str(fake_bnet), "--world-exec", str(fake_world)]
                )
                self.assertEqual(rc_dup, 2)
                self.assertIn("already listening", err_dup)

                # Status returns 0 when ready for reuse.
                rc_stat, out_stat, _ = self._run_main(common + ["status", "--json"])
                self.assertEqual(rc_stat, 0)
                self.assertTrue(json.loads(out_stat)["ready"])
            finally:
                if old_marker is None:
                    os.environ.pop("FAKE_DAEMON_MARKER", None)
                else:
                    os.environ["FAKE_DAEMON_MARKER"] = old_marker
                rc_stop, out_stop, err_stop = self._run_main(common + ["stop", "--json"])

            self.assertEqual(rc_stop, 0, err_stop)
            stopped = json.loads(out_stop)
            self.assertEqual(stopped["still_listening_ports"], [])
            self.assertFalse((state_dir / "world.pid").exists())
            self.assertFalse((state_dir / "bnet.pid").exists())

    def test_run_bot_dry_run_sets_sandbox_ports_and_redacts_passwords(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            bnet_conf, world_conf = _write_sandbox_confs(
                tmp,
                bnet_rpc_port=16819,
                bnet_rest_port=16881,
                world_port=16885,
                instance_port=16886,
            )
            plan = tmp / "plan.json"
            plan.write_text('{"actions": [], "expect": [], "finish_policy": "logout"}\n', encoding="utf-8")
            env_file = tmp / ".env.local"
            env_file.write_text('WOW_BOT_PASSWORD="TopSecretBotPassword"\n', encoding="utf-8")
            bot_exec = tmp / "wow-test-bot"
            bot_exec.write_text("", encoding="utf-8")

            rc, out, err = self._run_main(
                [
                    "--bnet-conf",
                    str(bnet_conf),
                    "--world-conf",
                    str(world_conf),
                    "--state-dir",
                    str(tmp / "state"),
                    "run-bot",
                    "--account",
                    "TESTBOT1@bot.local",
                    "--plan",
                    str(plan),
                    "--report",
                    str(tmp / "report.json"),
                    "--bot-exec",
                    str(bot_exec),
                    "--env-file",
                    str(env_file),
                    "--dry-run",
                ]
            )
            self.assertEqual(rc, 0, err)
            self.assertNotIn("TopSecretBotPassword", out)
            payload = json.loads(out)
            self.assertEqual(payload["env"]["BNET_PORT"], "16881")
            self.assertEqual(payload["env"]["WORLD_PORT"], "16885")
            self.assertEqual(payload["env"]["INSTANCE_PORT"], "16886")
            self.assertEqual(payload["env"]["WOW_BOT_DB_CONF"], str(world_conf))
            self.assertEqual(payload["env"]["WOW_BOT_PASSWORD"], "<REDACTED>")
            self.assertIn("--cast-lifecycle-plan", payload["cmd"])

            # Reject live deployment bot path.
            rc_live, _, err_live = self._run_main(
                [
                    "--bnet-conf",
                    str(bnet_conf),
                    "--world-conf",
                    str(world_conf),
                    "run-bot",
                    "--account",
                    "TESTBOT1@bot.local",
                    "--plan",
                    str(plan),
                    "--bot-exec",
                    "/home/server/rustycore/target/deploy/live/wow-test-bot",
                    "--dry-run",
                ]
            )
            self.assertEqual(rc_live, 2)
            self.assertIn("live deployment", err_live)

    def test_quest_turnin_and_chat_check_dry_run_pin_sandbox_and_redact(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            bnet_conf, world_conf = _write_sandbox_confs(
                tmp,
                bnet_rpc_port=16819,
                bnet_rest_port=16881,
                world_port=16885,
                instance_port=16886,
            )
            env_file = tmp / ".env.local"
            env_file.write_text('WOW_BOT_PASSWORD="TopSecretBotPassword"\n', encoding="utf-8")
            bot_exec = tmp / "wow-test-bot"
            bot_exec.write_text("", encoding="utf-8")

            rc, out, err = self._run_main(
                [
                    "--bnet-conf",
                    str(bnet_conf),
                    "--world-conf",
                    str(world_conf),
                    "--state-dir",
                    str(tmp / "state"),
                    "quest-turnin",
                    "--account",
                    "TESTBOT2@bot.local",
                    "--creature-entry",
                    "197",
                    "--quest-id",
                    "783",
                    "--level",
                    "1",
                    "--xp",
                    "399",
                    "--expect-level-up",
                    "--expect-system-chat",
                    "Quest 783 done: 1 this session.",
                    "--expect-system-chat",
                    "Milestone reached: level 2!",
                    "--bot-exec",
                    str(bot_exec),
                    "--env-file",
                    str(env_file),
                    "--dry-run",
                ]
            )
            self.assertEqual(rc, 0, err)
            self.assertNotIn("TopSecretBotPassword", out)
            payload = json.loads(out)
            self.assertEqual(payload["env"]["WORLD_PORT"], "16885")
            self.assertEqual(payload["env"]["WOW_BOT_PASSWORD"], "<REDACTED>")
            self.assertEqual(
                payload["env"]["WOW_BOT_EXPECT_SYSTEM_CHAT"],
                "Quest 783 done: 1 this session.|Milestone reached: level 2!",
            )
            for flag in (
                "--quest-smoke",
                "--quest-turn-in",
                "--quest-relocate",
                "--quest-expect-level-up",
                "--quest-set-level",
                "--quest-set-xp",
            ):
                self.assertIn(flag, payload["cmd"])

            rc_chat, out_chat, err_chat = self._run_main(
                [
                    "--bnet-conf",
                    str(bnet_conf),
                    "--world-conf",
                    str(world_conf),
                    "--state-dir",
                    str(tmp / "state"),
                    "chat-check",
                    "--account",
                    "TESTBOT2@bot.local",
                    "--say",
                    "hello world",
                    "--blocked",
                    "forbidden word",
                    "--expect-system-chat",
                    "Welcome back",
                    "--bot-exec",
                    str(bot_exec),
                    "--env-file",
                    str(env_file),
                    "--dry-run",
                ]
            )
            self.assertEqual(rc_chat, 0, err_chat)
            self.assertNotIn("TopSecretBotPassword", out_chat)
            chat_payload = json.loads(out_chat)
            self.assertIn("--login-only", chat_payload["cmd"])
            self.assertEqual(chat_payload["env"]["WOW_BOT_CHAT_SAY"], "hello world")
            self.assertEqual(chat_payload["env"]["WOW_BOT_CHAT_SAY_BLOCKED"], "forbidden word")
            self.assertEqual(chat_payload["env"]["WOW_BOT_EXPECT_SYSTEM_CHAT"], "Welcome back")
            self.assertEqual(chat_payload["env"]["WOW_BOT_PASSWORD"], "<REDACTED>")


if __name__ == "__main__":
    unittest.main()
