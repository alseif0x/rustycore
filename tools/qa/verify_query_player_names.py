#!/usr/bin/env python3
"""Plan builder and exact-capture verifier for #486 CMSG_QUERY_PLAYER_NAMES QA.

Verifies `CMSG_QUERY_PLAYER_NAMES` (0x3772) and `SMSG_QUERY_PLAYER_NAMES_RESPONSE`
(0x301B) against C++ `QueryHandler.cpp:36-55` and `QueryPackets.cpp:167-271`:
- Realm connection routing (`connection_id == 0`, never Instance `1`);
- exact per-target ordering and wire bytes;
- cross-account target identity where `game_account != bnet_account` with zero
  leakage of the querying session's account/bnet IDs;
- connected-target overrides (native gender, declined names) and unconditional
  `IsDeleted` from `CharacterCache`;
- offline, deleted, and missing targets.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass, field
import json
from pathlib import Path
import struct
import sys
from typing import Any

CMSG_QUERY_PLAYER_NAMES = 0x3772
SMSG_QUERY_PLAYER_NAMES_RESPONSE = 0x301B
LOGOUT_COMPLETE = 0x2684
MAX_QUERY_PLAYER_NAMES = 50
MAX_DECLINED_NAME_CASES = 5

HIGH_GUID_PLAYER = 2
HIGH_GUID_WOW_ACCOUNT = 29
HIGH_GUID_BNET_ACCOUNT = 30


class QueryPlayerNamesVerificationError(RuntimeError):
    """Raised when a #486 wire or live-capture invariant fails."""


def require(condition: bool, message: str) -> None:
    if not condition:
        raise QueryPlayerNamesVerificationError(message)


def make_player_guid(realm_id: int, low: int) -> tuple[int, int]:
    """Return `(low, high)` matching `ObjectGuid::create_player(realm_id, low)`."""
    high = (HIGH_GUID_PLAYER << 58) | ((realm_id & 0x1FFF) << 42)
    return (low & 0xFFFF_FFFF_FFFF_FFFF, high)


def make_wow_account_guid(account_id: int) -> tuple[int, int]:
    return (account_id & 0xFFFF_FFFF_FFFF_FFFF, HIGH_GUID_WOW_ACCOUNT << 58)


def make_bnet_account_guid(bnet_account_id: int) -> tuple[int, int]:
    return (bnet_account_id & 0xFFFF_FFFF_FFFF_FFFF, HIGH_GUID_BNET_ACCOUNT << 58)


def pack_guid(low: int, high: int) -> bytes:
    """Encode a 128-bit WoW 3.4.3 packed ObjectGuid `(low, high)`."""
    low_mask = 0
    high_mask = 0
    low_bytes = bytearray()
    high_bytes = bytearray()
    for i in range(8):
        b = (low >> (8 * i)) & 0xFF
        if b:
            low_mask |= 1 << i
            low_bytes.append(b)
    for i in range(8):
        b = (high >> (8 * i)) & 0xFF
        if b:
            high_mask |= 1 << i
            high_bytes.append(b)
    return bytes([low_mask, high_mask]) + bytes(low_bytes) + bytes(high_bytes)


def unpack_guid(data: bytes, offset: int = 0) -> tuple[tuple[int, int], int]:
    """Decode a 128-bit WoW 3.4.3 packed ObjectGuid into `((low, high), next_offset)`."""
    require(offset + 2 <= len(data), "truncated packed guid header")
    low_mask, high_mask = data[offset], data[offset + 1]
    offset += 2
    values = []
    for mask in (low_mask, high_mask):
        val = 0
        for i in range(8):
            if mask & (1 << i):
                require(offset < len(data), "truncated packed guid bytes")
                val |= data[offset] << (8 * i)
                offset += 1
        values.append(val)
    return (values[0], values[1]), offset


class _BitWriter:
    def __init__(self) -> None:
        self._buf = bytearray()
        self._cur = 0
        self._bits = 0

    def write_bit(self, bit: bool) -> None:
        self._cur = (self._cur << 1) | (1 if bit else 0)
        self._bits += 1
        if self._bits == 8:
            self._buf.append(self._cur)
            self._cur = 0
            self._bits = 0

    def write_bits(self, value: int, count: int) -> None:
        for shift in range(count - 1, -1, -1):
            self.write_bit(bool((value >> shift) & 1))

    def flush_bits(self) -> None:
        if self._bits:
            self._buf.append(self._cur << (8 - self._bits))
            self._cur = 0
            self._bits = 0

    def write_bytes(self, raw: bytes) -> None:
        self.flush_bits()
        self._buf.extend(raw)

    def to_bytes(self) -> bytes:
        self.flush_bits()
        return bytes(self._buf)


class _BitReader:
    def __init__(self, data: bytes, offset: int = 0) -> None:
        self._data = data
        self.offset = offset
        self._cur = 0
        self._rem = 0

    def read_bit(self) -> bool:
        if self._rem == 0:
            require(self.offset < len(self._data), "truncated bit stream")
            self._cur = self._data[self.offset]
            self.offset += 1
            self._rem = 8
        self._rem -= 1
        return bool((self._cur >> self._rem) & 1)

    def read_bits(self, count: int) -> int:
        value = 0
        for _ in range(count):
            value = (value << 1) | (1 if self.read_bit() else 0)
        return value

    def align(self) -> None:
        self._rem = 0

    def read_bytes(self, length: int) -> bytes:
        self.align()
        require(self.offset + length <= len(self._data), "truncated byte stream")
        chunk = self._data[self.offset : self.offset + length]
        self.offset += length
        return chunk

    def read_guid(self) -> tuple[int, int]:
        self.align()
        value, self.offset = unpack_guid(self._data, self.offset)
        return value


@dataclass(frozen=True)
class PlayerLookupData:
    is_deleted: bool
    account_id: tuple[int, int]
    bnet_account_id: tuple[int, int]
    guid_actual: tuple[int, int]
    virtual_realm_address: int
    race: int
    sex: int
    class_id: int
    level: int
    name: str
    declined_names: tuple[str, str, str, str, str] = ("", "", "", "", "")
    guild_club_member_id: int = 0
    unused915: int = 0


@dataclass(frozen=True)
class NameLookupResult:
    player: tuple[int, int]
    result: int
    data: PlayerLookupData | None = None
    has_unused920: bool = False


def encode_query_player_names_body(players: list[tuple[int, int]]) -> bytes:
    require(len(players) <= MAX_QUERY_PLAYER_NAMES, "exceeds C++ Array<ObjectGuid, 50> cap")
    out = bytearray(struct.pack("<I", len(players)))
    for low, high in players:
        out.extend(pack_guid(low, high))
    return bytes(out)


def decode_query_player_names_body(body: bytes) -> list[tuple[int, int]]:
    require(len(body) >= 4, "truncated CMSG_QUERY_PLAYER_NAMES count")
    (count,) = struct.unpack_from("<I", body, 0)
    require(count <= MAX_QUERY_PLAYER_NAMES, f"count {count} exceeds C++ cap {MAX_QUERY_PLAYER_NAMES}")
    offset = 4
    players = []
    for _ in range(count):
        guid_val, offset = unpack_guid(body, offset)
        players.append(guid_val)
    require(offset == len(body), "trailing bytes in CMSG_QUERY_PLAYER_NAMES")
    return players


def encode_query_player_names_response_body(entries: list[NameLookupResult]) -> bytes:
    """Encode `SMSG_QUERY_PLAYER_NAMES_RESPONSE` body (excluding 2-byte opcode)."""
    w = _BitWriter()
    w.write_bytes(struct.pack("<I", len(entries)))
    for entry in entries:
        w.write_bytes(bytes([entry.result]))
        w.write_bytes(pack_guid(*entry.player))
        w.write_bit(entry.data is not None)
        w.write_bit(entry.has_unused920)
        w.flush_bits()
        if entry.data is not None:
            d = entry.data
            require(len(d.declined_names) == MAX_DECLINED_NAME_CASES, "expected 5 declined cases")
            name_bytes = d.name.encode("utf-8")
            dn_bytes = [dn.encode("utf-8") for dn in d.declined_names]
            w.write_bit(d.is_deleted)
            w.write_bits(len(name_bytes), 6)
            for raw in dn_bytes:
                w.write_bits(len(raw), 7)
            w.flush_bits()
            for raw in dn_bytes:
                if raw:
                    w.write_bytes(raw)
            w.write_bytes(pack_guid(*d.account_id))
            w.write_bytes(pack_guid(*d.bnet_account_id))
            w.write_bytes(pack_guid(*d.guid_actual))
            w.write_bytes(struct.pack("<Q", d.guild_club_member_id))
            w.write_bytes(struct.pack("<I", d.virtual_realm_address))
            w.write_bytes(bytes([d.race, d.sex, d.class_id, d.level, d.unused915]))
            if name_bytes:
                w.write_bytes(name_bytes)
    return w.to_bytes()


def decode_query_player_names_response_body(body: bytes) -> list[NameLookupResult]:
    """Decode `SMSG_QUERY_PLAYER_NAMES_RESPONSE` body (excluding 2-byte opcode)."""
    r = _BitReader(body)
    (count,) = struct.unpack("<I", r.read_bytes(4))
    entries: list[NameLookupResult] = []
    for _ in range(count):
        result = r.read_bytes(1)[0]
        player = r.read_guid()
        has_data = r.read_bit()
        has_unused920 = r.read_bit()
        r.align()
        data: PlayerLookupData | None = None
        if has_data:
            is_deleted = r.read_bit()
            name_len = r.read_bits(6)
            dn_lens = [r.read_bits(7) for _ in range(MAX_DECLINED_NAME_CASES)]
            r.align()
            declined = tuple(r.read_bytes(length).decode("utf-8") for length in dn_lens)
            account_id = r.read_guid()
            bnet_account_id = r.read_guid()
            guid_actual = r.read_guid()
            (guild_club_member_id,) = struct.unpack("<Q", r.read_bytes(8))
            (vra,) = struct.unpack("<I", r.read_bytes(4))
            race, sex, class_id, level, unused915 = r.read_bytes(5)
            name = r.read_bytes(name_len).decode("utf-8")
            data = PlayerLookupData(
                is_deleted=is_deleted,
                account_id=account_id,
                bnet_account_id=bnet_account_id,
                guid_actual=guid_actual,
                virtual_realm_address=vra,
                race=race,
                sex=sex,
                class_id=class_id,
                level=level,
                name=name,
                declined_names=declined,  # type: ignore[arg-type]
                guild_club_member_id=guild_club_member_id,
                unused915=unused915,
            )
        require(not has_unused920, "unexpected NameCacheUnused920 block in response")
        entries.append(
            NameLookupResult(
                player=player,
                result=result,
                data=data,
                has_unused920=has_unused920,
            )
        )
    require(r.offset == len(body), f"trailing bytes in SMSG_QUERY_PLAYER_NAMES_RESPONSE: {len(body) - r.offset}")
    return entries


def build_target_online_plan(character_guid: int, hold_ms: int = 8_000) -> dict[str, Any]:
    """Build target bot plan: stay online on Account B while Account A queries."""
    require(hold_ms >= 1_000, "hold_ms must be at least 1000 ms")
    return {
        "character_guid": character_guid,
        "actions": [{"action": "wait", "milliseconds": hold_ms}],
        "expect": [
            {
                "event": "packet",
                "connection": "realm",
                "opcode": LOGOUT_COMPLETE,
                "body_hex": "",
            }
        ],
        "finish_policy": "logout",
        "timeout_ms": hold_ms + 30_000,
    }


def build_querier_plan(
    character_guid: int,
    target_guids: list[tuple[int, int]],
    expected_response_body_hex: str,
    *,
    wait_before_query_ms: int = 2_000,
    response_timeout_ms: int = 10_000,
) -> dict[str, Any]:
    """Build querier bot plan: send `CMSG_QUERY_PLAYER_NAMES` and assert exact Realm bytes."""
    require(1 <= len(target_guids) <= MAX_QUERY_PLAYER_NAMES, "invalid target_guids length")
    return {
        "character_guid": character_guid,
        "actions": [
            {"action": "wait", "milliseconds": wait_before_query_ms},
            {
                "action": "query_player_names",
                "players": [{"low": low, "high": high} for low, high in target_guids],
            },
            {
                "action": "wait_for_packet",
                "connection": "realm",
                "opcode": SMSG_QUERY_PLAYER_NAMES_RESPONSE,
                "timeout_ms": response_timeout_ms,
            },
        ],
        "expect": [
            {
                "event": "packet",
                "connection": "realm",
                "opcode": SMSG_QUERY_PLAYER_NAMES_RESPONSE,
                "body_hex": expected_response_body_hex,
            },
            {
                "event": "packet",
                "connection": "realm",
                "opcode": LOGOUT_COMPLETE,
                "body_hex": "",
            },
        ],
        "finish_policy": "logout",
        "timeout_ms": wait_before_query_ms + response_timeout_ms + 20_000,
    }


def _load_query_frames(directory: Path) -> list[dict[str, Any]]:
    frames: list[dict[str, Any]] = []
    for path in sorted(directory.glob("*.bin")):
        if "-unencrypted-" in path.name:
            continue
        meta_path = path.with_suffix(".meta")
        if not meta_path.exists():
            continue
        meta = dict(
            line.split("=", 1)
            for line in meta_path.read_text().splitlines()
            if "=" in line
        )
        opcode = int(meta["opcode"], 16)
        if opcode not in (CMSG_QUERY_PLAYER_NAMES, SMSG_QUERY_PLAYER_NAMES_RESPONSE):
            continue
        raw = path.read_bytes()
        require(len(raw) == int(meta["len"]), f"truncated capture frame {path.name}")
        require(
            int.from_bytes(raw[:2], "little") == opcode,
            f"opcode mismatch in capture frame {path.name}",
        )
        frames.append(
            {
                "seq": int(meta["seq"]),
                "direction": meta["direction"],
                "connection_id": int(meta["connection_id"]),
                "opcode": opcode,
                "addr": meta["addr"],
                "body": raw[2:],
                "name": path.name,
            }
        )
    frames.sort(key=lambda item: item["seq"])
    return frames


def verify_capture_dir(
    capture_dir: Path,
    expected_request_guids: list[tuple[int, int]],
    expected_entries: list[NameLookupResult],
    *,
    querier_account_id: int,
    querier_bnet_account_id: int,
    expected_vra: int,
) -> dict[str, Any]:
    """Verify action-specific `#486` capture frames on the Realm connection."""
    frames = _load_query_frames(capture_dir)
    require(frames, f"no QueryPlayerNames frames found in {capture_dir}")

    # Every QueryPlayerNames request and response MUST use Realm (connection_id == 0).
    for frame in frames:
        require(
            frame["connection_id"] == 0,
            f"{frame['name']} routed on connection_id={frame['connection_id']}, expected Realm (0)",
        )

    matched_req = None
    matched_resp = None
    for idx, frame in enumerate(frames):
        if frame["direction"] == "c2s" and frame["opcode"] == CMSG_QUERY_PLAYER_NAMES:
            guids = decode_query_player_names_body(frame["body"])
            if guids == expected_request_guids:
                matched_req = frame
                for candidate in frames[idx + 1 :]:
                    if (
                        candidate["direction"] == "s2c"
                        and candidate["opcode"] == SMSG_QUERY_PLAYER_NAMES_RESPONSE
                        and candidate["addr"] == frame["addr"]
                    ):
                        matched_resp = candidate
                        break
                break

    require(matched_req is not None, "matching CMSG_QUERY_PLAYER_NAMES request not found")
    require(matched_resp is not None, "matching SMSG_QUERY_PLAYER_NAMES_RESPONSE not found on same Realm socket")

    expected_body = encode_query_player_names_response_body(expected_entries)
    require(
        matched_resp["body"] == expected_body,
        f"response body bytes mismatch: got {matched_resp['body'].hex()}, expected {expected_body.hex()}",
    )

    decoded = decode_query_player_names_response_body(matched_resp["body"])
    require(len(decoded) == len(expected_entries), "decoded entry count mismatch")
    require(
        [entry.player for entry in decoded] == expected_request_guids,
        "response ordering does not match request GUID order",
    )

    cross_account_distinct_count = 0
    for entry in decoded:
        if entry.result == 0:
            require(entry.data is not None, "success entry missing PlayerGuidLookupData")
            assert entry.data is not None
            require(
                entry.data.virtual_realm_address == expected_vra,
                f"unexpected VRA {entry.data.virtual_realm_address:#x}, expected {expected_vra:#x}",
            )
            require(
                entry.data.guid_actual == entry.player,
                "guid_actual must match queried player GUID",
            )
            target_acc = entry.data.account_id[0]
            target_bnet = entry.data.bnet_account_id[0]
            if target_acc != querier_account_id:
                require(
                    target_bnet != querier_bnet_account_id,
                    "querier bnet_account_id leaked into cross-account target",
                )
                if target_acc != target_bnet:
                    cross_account_distinct_count += 1
        else:
            require(entry.result == 1, f"unexpected failure result code {entry.result}")

    require(
        cross_account_distinct_count >= 1,
        "expected at least one cross-account target with game_account != bnet_account",
    )

    return {
        "passed": True,
        "request_frame": matched_req["name"],
        "response_frame": matched_resp["name"],
        "connection_id": matched_resp["connection_id"],
        "response_body_len": len(matched_resp["body"]),
        "response_body_hex": matched_resp["body"].hex(),
        "entry_count": len(decoded),
        "success_count": sum(1 for e in decoded if e.result == 0),
        "failure_count": sum(1 for e in decoded if e.result != 0),
        "cross_account_distinct_targets": cross_account_distinct_count,
    }


def compare_rust_and_cpp_responses(
    rust_body: bytes,
    cpp_body: bytes,
) -> dict[str, Any]:
    """Compare decoded Rust vs C++ `SMSG_QUERY_PLAYER_NAMES_RESPONSE` bodies."""
    rust_entries = decode_query_player_names_response_body(rust_body)
    cpp_entries = decode_query_player_names_response_body(cpp_body)
    require(len(rust_entries) == len(cpp_entries), "Rust/C++ entry count mismatch")

    entry_diffs: list[dict[str, Any]] = []
    for idx, (r_entry, c_entry) in enumerate(zip(rust_entries, cpp_entries)):
        require(r_entry.player == c_entry.player, f"entry {idx} GUID mismatch")
        require(r_entry.result == c_entry.result, f"entry {idx} result code mismatch")
        if r_entry.result == 0:
            require(
                r_entry.data == c_entry.data,
                f"entry {idx} success PlayerGuidLookupData mismatch: rust={r_entry.data} cpp={c_entry.data}",
            )
        elif r_entry.data != c_entry.data:
            entry_diffs.append(
                {
                    "index": idx,
                    "player_low": r_entry.player[0],
                    "result": r_entry.result,
                    "rust_has_data": r_entry.data is not None,
                    "cpp_has_data": c_entry.data is not None,
                }
            )
    return {
        "exact_byte_match": rust_body == cpp_body,
        "rust_len": len(rust_body),
        "cpp_len": len(cpp_body),
        "entry_count": len(rust_entries),
        "failure_has_data_diffs": entry_diffs,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="cmd", required=True)

    decode_p = sub.add_parser("decode-response", help="Decode hex SMSG_QUERY_PLAYER_NAMES_RESPONSE body")
    decode_p.add_argument("body_hex")

    compare_p = sub.add_parser("compare-hex", help="Compare Rust and C++ response body hex")
    compare_p.add_argument("rust_hex")
    compare_p.add_argument("cpp_hex")

    args = parser.parse_args(argv)
    if args.cmd == "decode-response":
        entries = decode_query_player_names_response_body(bytes.fromhex(args.body_hex))
        print(json.dumps([e.__dict__ for e in entries], default=lambda o: o.__dict__, indent=2))
        return 0
    if args.cmd == "compare-hex":
        result = compare_rust_and_cpp_responses(
            bytes.fromhex(args.rust_hex),
            bytes.fromhex(args.cpp_hex),
        )
        print(json.dumps(result, indent=2, sort_keys=True))
        return 0
    return 1


if __name__ == "__main__":
    sys.exit(main())
