#!/usr/bin/env python3
"""Offline unit tests for #486 CMSG_QUERY_PLAYER_NAMES plan builder and verifier."""

from __future__ import annotations

import struct
import sys
import tempfile
import unittest
from pathlib import Path

_QA_DIR = str(Path(__file__).resolve().parent)
if _QA_DIR not in sys.path:
    sys.path.insert(0, _QA_DIR)

from verify_query_player_names import (
    CMSG_QUERY_PLAYER_NAMES,
    SMSG_QUERY_PLAYER_NAMES_RESPONSE,
    NameLookupResult,
    PlayerLookupData,
    QueryPlayerNamesVerificationError,
    build_querier_plan,
    build_target_online_plan,
    compare_rust_and_cpp_responses,
    decode_query_player_names_body,
    decode_query_player_names_response_body,
    encode_query_player_names_body,
    encode_query_player_names_response_body,
    make_bnet_account_guid,
    make_player_guid,
    make_wow_account_guid,
    verify_capture_dir,
)


def _write_frame(
    directory: Path,
    *,
    seq: int,
    direction: str,
    connection_id: int,
    opcode: int,
    name: str,
    addr: str,
    body: bytes,
) -> None:
    raw = struct.pack("<H", opcode) + body
    stem = f"rust-{direction}-{seq:08d}-counter{seq}-0x{opcode:04X}-{name}-len{len(raw)}"
    (directory / f"{stem}.bin").write_bytes(raw)
    (directory / f"{stem}.meta").write_text(
        "\n".join(
            [
                f"seq={seq}",
                f"direction={direction}",
                f"connection_id={connection_id}",
                f"opcode=0x{opcode:04X}",
                f"name={name}",
                f"len={len(raw)}",
                f"addr={addr}",
            ]
        )
        + "\n"
    )


class TestQueryPlayerNamesVerifier(unittest.TestCase):
    def test_wire_roundtrip_matches_cpp_bit_layout(self) -> None:
        p1 = make_player_guid(1, 42)
        p_missing = make_player_guid(1, 99)
        entries = [
            NameLookupResult(
                player=p1,
                result=0,
                data=PlayerLookupData(
                    is_deleted=True,
                    account_id=make_wow_account_guid(22),
                    bnet_account_id=make_bnet_account_guid(77),
                    guid_actual=p1,
                    virtual_realm_address=0x0100_0001,
                    race=10,
                    sex=1,
                    class_id=3,
                    level=80,
                    name="TestPlayer",
                    declined_names=("Gen", "Dat", "Acc", "Ins", "Pre"),
                ),
            ),
            NameLookupResult(player=p_missing, result=1, data=None),
        ]
        body = encode_query_player_names_response_body(entries)
        # Verify exact MSB-first bit block from QueryPackets.cpp:209-229
        # (matches Rust unit test query_player_names_response_found_matches_cpp_exact_wire_bytes).
        self.assertIn(bytes([0x94, 0x0C, 0x18, 0x30, 0x60, 0xC0]), body)
        decoded = decode_query_player_names_response_body(body)
        self.assertEqual(decoded, entries)

    def test_request_roundtrip_and_cap(self) -> None:
        guids = [make_player_guid(1, 15), make_player_guid(1, 16)]
        raw = encode_query_player_names_body(guids)
        self.assertEqual(decode_query_player_names_body(raw), guids)
        with self.assertRaises(QueryPlayerNamesVerificationError):
            encode_query_player_names_body([make_player_guid(1, i) for i in range(51)])

    def test_verify_capture_dir_accepts_realm_cross_account_mixed_order(self) -> None:
        connected = make_player_guid(1, 16)
        offline = make_player_guid(1, 17)
        deleted = make_player_guid(1, 18)
        missing = make_player_guid(1, 99999)
        req_guids = [connected, offline, deleted, missing]
        vra = 0x0100_0001
        expected = [
            NameLookupResult(
                player=connected,
                result=0,
                data=PlayerLookupData(
                    is_deleted=False,
                    account_id=make_wow_account_guid(2),
                    bnet_account_id=make_bnet_account_guid(902),
                    guid_actual=connected,
                    virtual_realm_address=vra,
                    race=1,
                    sex=1,
                    class_id=1,
                    level=1,
                    name="TargetOnline",
                    declined_names=("G", "D", "A", "I", "P"),
                ),
            ),
            NameLookupResult(
                player=offline,
                result=0,
                data=PlayerLookupData(
                    is_deleted=False,
                    account_id=make_wow_account_guid(3),
                    bnet_account_id=make_bnet_account_guid(903),
                    guid_actual=offline,
                    virtual_realm_address=vra,
                    race=2,
                    sex=0,
                    class_id=4,
                    level=10,
                    name="TargetOffline",
                ),
            ),
            NameLookupResult(
                player=deleted,
                result=0,
                data=PlayerLookupData(
                    is_deleted=True,
                    account_id=make_wow_account_guid(4),
                    bnet_account_id=make_bnet_account_guid(904),
                    guid_actual=deleted,
                    virtual_realm_address=vra,
                    race=4,
                    sex=1,
                    class_id=11,
                    level=5,
                    name="TargetDeleted",
                ),
            ),
            NameLookupResult(player=missing, result=1, data=None),
        ]
        with tempfile.TemporaryDirectory() as tmp:
            cap_dir = Path(tmp)
            _write_frame(
                cap_dir,
                seq=10,
                direction="c2s",
                connection_id=0,
                opcode=CMSG_QUERY_PLAYER_NAMES,
                name="QueryPlayerNames",
                addr="127.0.0.1:50001",
                body=encode_query_player_names_body(req_guids),
            )
            _write_frame(
                cap_dir,
                seq=11,
                direction="s2c",
                connection_id=0,
                opcode=SMSG_QUERY_PLAYER_NAMES_RESPONSE,
                name="QueryPlayerNamesResponse",
                addr="127.0.0.1:50001",
                body=encode_query_player_names_response_body(expected),
            )
            report = verify_capture_dir(
                cap_dir,
                req_guids,
                expected,
                querier_account_id=1,
                querier_bnet_account_id=101,
                expected_vra=vra,
            )
        self.assertTrue(report["passed"])
        self.assertEqual(report["connection_id"], 0)
        self.assertEqual(report["success_count"], 3)
        self.assertEqual(report["failure_count"], 1)
        self.assertEqual(report["cross_account_distinct_targets"], 3)

    def test_verify_capture_dir_rejects_instance_routing_and_account_leak(self) -> None:
        target = make_player_guid(1, 16)
        vra = 0x0100_0001
        leaked = [
            NameLookupResult(
                player=target,
                result=0,
                data=PlayerLookupData(
                    is_deleted=False,
                    account_id=make_wow_account_guid(2),
                    bnet_account_id=make_bnet_account_guid(101),  # leaked querier bnet!
                    guid_actual=target,
                    virtual_realm_address=vra,
                    race=1,
                    sex=0,
                    class_id=1,
                    level=1,
                    name="Leaked",
                ),
            )
        ]
        with tempfile.TemporaryDirectory() as tmp:
            cap_dir = Path(tmp)
            _write_frame(
                cap_dir,
                seq=1,
                direction="c2s",
                connection_id=0,
                opcode=CMSG_QUERY_PLAYER_NAMES,
                name="QueryPlayerNames",
                addr="127.0.0.1:50001",
                body=encode_query_player_names_body([target]),
            )
            _write_frame(
                cap_dir,
                seq=2,
                direction="s2c",
                connection_id=1,  # wrong: Instance instead of Realm
                opcode=SMSG_QUERY_PLAYER_NAMES_RESPONSE,
                name="QueryPlayerNamesResponse",
                addr="127.0.0.1:50001",
                body=encode_query_player_names_response_body(leaked),
            )
            with self.assertRaises(QueryPlayerNamesVerificationError):
                verify_capture_dir(
                    cap_dir,
                    [target],
                    leaked,
                    querier_account_id=1,
                    querier_bnet_account_id=101,
                    expected_vra=vra,
                )

        # Also reject leaked querier bnet_account_id even on Realm connection.
        with tempfile.TemporaryDirectory() as tmp:
            cap_dir = Path(tmp)
            _write_frame(
                cap_dir,
                seq=1,
                direction="c2s",
                connection_id=0,
                opcode=CMSG_QUERY_PLAYER_NAMES,
                name="QueryPlayerNames",
                addr="127.0.0.1:50001",
                body=encode_query_player_names_body([target]),
            )
            _write_frame(
                cap_dir,
                seq=2,
                direction="s2c",
                connection_id=0,
                opcode=SMSG_QUERY_PLAYER_NAMES_RESPONSE,
                name="QueryPlayerNamesResponse",
                addr="127.0.0.1:50001",
                body=encode_query_player_names_response_body(leaked),
            )
            with self.assertRaises(QueryPlayerNamesVerificationError):
                verify_capture_dir(
                    cap_dir,
                    [target],
                    leaked,
                    querier_account_id=1,
                    querier_bnet_account_id=101,
                    expected_vra=vra,
                )

    def test_compare_rust_and_cpp_reports_failure_has_data_difference(self) -> None:
        found = make_player_guid(1, 16)
        missing = make_player_guid(1, 99999)
        ok_data = PlayerLookupData(
            is_deleted=False,
            account_id=make_wow_account_guid(2),
            bnet_account_id=make_bnet_account_guid(902),
            guid_actual=found,
            virtual_realm_address=0x0100_0001,
            race=1,
            sex=0,
            class_id=1,
            level=1,
            name="Target",
        )
        rust_body = encode_query_player_names_response_body(
            [
                NameLookupResult(player=found, result=0, data=ok_data),
                NameLookupResult(player=missing, result=1, data=None),
            ]
        )
        cpp_body = encode_query_player_names_response_body(
            [
                NameLookupResult(player=found, result=0, data=ok_data),
                NameLookupResult(
                    player=missing,
                    result=1,
                    data=PlayerLookupData(
                        is_deleted=False,
                        account_id=(0, 0),
                        bnet_account_id=(0, 0),
                        guid_actual=(0, 0),
                        virtual_realm_address=0,
                        race=0,
                        sex=2,  # GENDER_NONE
                        class_id=0,
                        level=0,
                        name="",
                    ),
                ),
            ]
        )
        diff = compare_rust_and_cpp_responses(rust_body, cpp_body)
        self.assertFalse(diff["exact_byte_match"])
        self.assertEqual(
            diff["failure_has_data_diffs"],
            [
                {
                    "index": 1,
                    "player_low": 99999,
                    "result": 1,
                    "rust_has_data": False,
                    "cpp_has_data": True,
                }
            ],
        )

    def test_plan_builders_match_bot_schema(self) -> None:
        target_plan = build_target_online_plan(16, hold_ms=5_000)
        self.assertEqual(target_plan["character_guid"], 16)
        self.assertEqual(target_plan["finish_policy"], "logout")

        guids = [make_player_guid(1, 16), make_player_guid(1, 99)]
        querier_plan = build_querier_plan(15, guids, "deadbeef")
        self.assertEqual(querier_plan["actions"][1]["action"], "query_player_names")
        self.assertEqual(len(querier_plan["actions"][1]["players"]), 2)
        self.assertEqual(querier_plan["expect"][0]["opcode"], SMSG_QUERY_PLAYER_NAMES_RESPONSE)
        self.assertEqual(querier_plan["expect"][0]["connection"], "realm")
        self.assertEqual(querier_plan["expect"][0]["body_hex"], "deadbeef")


if __name__ == "__main__":
    unittest.main()
