"""Rust `.bin`/`.meta` capture loader, connection-routing validator, and PKT 3.1 reader."""

from __future__ import annotations

from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from pathlib import Path
import struct

CONNECTION_REALM = 0
CONNECTION_INSTANCE = 1

PKT_SIGNATURE = b"PKT"
PKT_VERSION_3_1 = 0x0301
PKT_DIR_CMSG = 0x4753_4D43  # b"CMSG" little-endian
PKT_DIR_SMSG = 0x4753_4D53  # b"SMSG" little-endian

_META_REQUIRED_KEYS = (
    "direction",
    "connection_id",
    "addr",
    "seq",
    "counter",
    "opcode",
    "name",
    "len",
)


class CaptureError(RuntimeError):
    """Raised when a capture file or connection-routing check fails."""


@dataclass(frozen=True)
class CapturedPacket:
    """Normalized decrypted world packet shared by Rust dumps and C++ PKT 3.1 files."""

    direction: str  # "c2s" or "s2c"
    connection_id: int  # 0 = Realm, 1 = Instance
    opcode: int
    body: bytes
    seq: int | None = None
    counter: int | None = None
    addr: str = ""
    name: str = ""
    encrypted: bool = True
    source_name: str = ""


@dataclass(frozen=True)
class RoutingMismatch:
    """Observed packet whose `connection_id` disagrees with its expected route."""

    opcode: int
    name: str
    direction: str
    expected_connection: int
    observed_connection: int
    seq: int | None = None
    source_name: str = ""


@dataclass(frozen=True)
class PktHeader:
    """Header fields from a TrinityCore PKT 3.1 binary capture."""

    version: int
    sniffer_id: int
    build: int
    locale: str
    start_unixtime: int
    start_ticks: int


def connection_name(connection_id: int) -> str:
    if connection_id == CONNECTION_REALM:
        return "realm"
    if connection_id == CONNECTION_INSTANCE:
        return "instance"
    return f"unknown({connection_id})"


def normalize_connection_id(value: int | str) -> int:
    """Normalize `0`/`1`, `'realm'`/`'instance'`, or `'CONNECTION_TYPE_*'` to `0`/`1`."""
    if isinstance(value, int):
        if value in (CONNECTION_REALM, CONNECTION_INSTANCE):
            return value
        raise CaptureError(f"unsupported connection_id {value}; expected 0 (realm) or 1 (instance)")
    cleaned = value.strip().lower()
    if cleaned.startswith("connection_type_"):
        cleaned = cleaned.removeprefix("connection_type_")
    if cleaned in ("realm", "0"):
        return CONNECTION_REALM
    if cleaned in ("instance", "1"):
        return CONNECTION_INSTANCE
    raise CaptureError(f"unsupported connection type {value!r}")


def parse_rust_meta(meta_path: Path) -> dict[str, str]:
    """Parse one RustyCore `.meta` sidecar and require all canonical keys."""
    fields: dict[str, str] = {}
    for raw_line in meta_path.read_text(encoding="utf-8").splitlines():
        if not raw_line:
            continue
        if "=" not in raw_line:
            raise CaptureError(f"malformed meta line in {meta_path.name}: {raw_line!r}")
        key, value = raw_line.split("=", 1)
        if key in fields:
            raise CaptureError(f"duplicate meta key {key!r} in {meta_path.name}")
        fields[key] = value
    missing = [key for key in _META_REQUIRED_KEYS if key not in fields]
    if missing:
        raise CaptureError(f"meta {meta_path.name} missing required keys: {', '.join(missing)}")
    return fields


def load_rust_capture(
    dump_dir: Path,
    *,
    include_unencrypted: bool = False,
    direction: str | None = None,
    opcodes: set[int] | None = None,
) -> list[CapturedPacket]:
    """Load RustyCore `.bin`/`.meta` packet pairs from `dump_dir`, sorted by `seq`."""
    if not dump_dir.is_dir():
        raise CaptureError(f"capture directory does not exist: {dump_dir}")
    if direction is not None and direction not in ("c2s", "s2c"):
        raise CaptureError(f"invalid direction filter {direction!r}; expected 'c2s' or 's2c'")

    packets: list[CapturedPacket] = []
    for bin_path in sorted(dump_dir.glob("*.bin")):
        meta_path = bin_path.with_suffix(".meta")
        if not meta_path.is_file():
            raise CaptureError(f"missing .meta sidecar for {bin_path.name}")

        meta = parse_rust_meta(meta_path)
        raw_dir = meta["direction"]
        if raw_dir in ("c2s", "s2c"):
            norm_dir = raw_dir
            encrypted = True
        elif raw_dir in ("c2s-unencrypted", "s2c-unencrypted"):
            norm_dir = raw_dir.split("-", 1)[0]
            encrypted = False
        else:
            raise CaptureError(f"invalid direction {raw_dir!r} in {meta_path.name}")

        if not include_unencrypted and not encrypted:
            continue
        if direction is not None and norm_dir != direction:
            continue

        try:
            opcode = int(meta["opcode"], 16)
            connection_id = int(meta["connection_id"])
            seq = int(meta["seq"])
            counter = int(meta["counter"])
            expected_len = int(meta["len"])
        except ValueError as exc:
            raise CaptureError(f"invalid numeric metadata in {meta_path.name}: {exc}") from exc

        if opcodes is not None and opcode not in opcodes:
            continue

        raw = bin_path.read_bytes()
        if len(raw) != expected_len:
            raise CaptureError(
                f"length mismatch in {bin_path.name}: file has {len(raw)} bytes, meta len={expected_len}"
            )
        if len(raw) < 2:
            raise CaptureError(f"packet {bin_path.name} shorter than 2-byte opcode prefix")
        wire_opcode = int.from_bytes(raw[:2], "little")
        if wire_opcode != opcode:
            raise CaptureError(
                f"opcode mismatch in {bin_path.name}: wire=0x{wire_opcode:04X}, meta=0x{opcode:04X}"
            )

        packets.append(
            CapturedPacket(
                direction=norm_dir,
                connection_id=connection_id,
                opcode=opcode,
                body=raw[2:],
                seq=seq,
                counter=counter,
                addr=meta["addr"],
                name=meta["name"],
                encrypted=encrypted,
                source_name=bin_path.name,
            )
        )

    packets.sort(key=lambda pkt: (pkt.seq if pkt.seq is not None else -1, pkt.source_name))
    return packets


def validate_connection_routing(
    packets: Iterable[CapturedPacket],
    expected_connections: Mapping[int, int | str],
    *,
    direction: str | None = "s2c",
) -> list[RoutingMismatch]:
    """Check packets against expected Realm (0) / Instance (1) connection routing."""
    if direction is not None and direction not in ("c2s", "s2c"):
        raise CaptureError(f"invalid direction {direction!r}; expected 'c2s', 's2c', or None")
    normalized = {
        opcode: normalize_connection_id(conn) for opcode, conn in expected_connections.items()
    }

    mismatches: list[RoutingMismatch] = []
    for pkt in packets:
        if direction is not None and pkt.direction != direction:
            continue
        expected = normalized.get(pkt.opcode)
        if expected is None:
            continue
        if pkt.connection_id != expected:
            mismatches.append(
                RoutingMismatch(
                    opcode=pkt.opcode,
                    name=pkt.name,
                    direction=pkt.direction,
                    expected_connection=expected,
                    observed_connection=pkt.connection_id,
                    seq=pkt.seq,
                    source_name=pkt.source_name,
                )
            )
    return mismatches


def assert_connection_routing(
    packets: Iterable[CapturedPacket],
    expected_connections: Mapping[int, int | str],
    *,
    direction: str | None = "s2c",
) -> None:
    """Raise `CaptureError` if any packet violates expected Realm/Instance routing."""
    mismatches = validate_connection_routing(packets, expected_connections, direction=direction)
    if mismatches:
        first = mismatches[0]
        raise CaptureError(
            f"connection routing mismatch ({len(mismatches)} total): "
            f"0x{first.opcode:04X} ({first.name or first.source_name}) routed on "
            f"{connection_name(first.observed_connection)} ({first.observed_connection}), "
            f"expected {connection_name(first.expected_connection)} ({first.expected_connection})"
        )


def parse_pkt_bytes(data: bytes) -> tuple[PktHeader, list[CapturedPacket]]:
    """Parse a TrinityCore PKT 3.1 binary capture buffer (matching `PacketLog.cpp`)."""
    pos = 0
    total = len(data)

    def take(n: int) -> bytes:
        nonlocal pos
        if pos + n > total:
            raise CaptureError(
                f"unexpected end of PKT data: need {n} bytes at offset {pos}, have {total - pos}"
            )
        chunk = data[pos : pos + n]
        pos += n
        return chunk

    sig = take(3)
    if sig != PKT_SIGNATURE:
        raise CaptureError(f"not a PKT capture: bad signature {sig!r}")
    (version,) = struct.unpack("<H", take(2))
    if version != PKT_VERSION_3_1:
        raise CaptureError(f"unsupported PKT format version 0x{version:04X} (expected 0x0301)")
    sniffer_id = take(1)[0]
    (build,) = struct.unpack("<I", take(4))
    locale = take(4).decode("ascii", errors="replace")
    _session_key = take(40)
    start_unixtime, start_ticks, header_opt_len = struct.unpack("<III", take(12))
    _ = take(header_opt_len)

    header = PktHeader(
        version=version,
        sniffer_id=sniffer_id,
        build=build,
        locale=locale,
        start_unixtime=start_unixtime,
        start_ticks=start_ticks,
    )

    packets: list[CapturedPacket] = []
    index = 0
    while pos < total:
        direction_raw, connection_id, _arrival_ticks, opt_len, length = struct.unpack(
            "<IIIII", take(20)
        )
        if direction_raw == PKT_DIR_CMSG:
            direction = "c2s"
        elif direction_raw == PKT_DIR_SMSG:
            direction = "s2c"
        else:
            raise CaptureError(f"unknown PKT direction 0x{direction_raw:08X} at packet #{index}")
        _ = take(opt_len)
        if length < 4:
            raise CaptureError(f"PKT packet #{index} length {length} < 4 (missing opcode)")
        (opcode_u32,) = struct.unpack("<I", take(4))
        if opcode_u32 > 0xFFFF:
            raise CaptureError(
                f"PKT packet #{index} opcode 0x{opcode_u32:08X} exceeds 16-bit opcode space"
            )
        body = take(length - 4)
        packets.append(
            CapturedPacket(
                direction=direction,
                connection_id=connection_id,
                opcode=opcode_u32,
                body=body,
                seq=index,
                source_name=f"pkt#{index}",
            )
        )
        index += 1

    return header, packets


def load_pkt_file(path: Path) -> tuple[PktHeader, list[CapturedPacket]]:
    """Read and parse a TrinityCore PKT 3.1 file from disk."""
    if not path.is_file():
        raise CaptureError(f"PKT file does not exist: {path}")
    return parse_pkt_bytes(path.read_bytes())


def write_pkt_bytes(
    packets: Iterable[CapturedPacket],
    *,
    build: int = 54261,
    locale: str = "enUS",
    sniffer_id: int = ord("T"),
) -> bytes:
    """Serialize normalized packets into a valid deterministic TrinityCore PKT 3.1 buffer."""
    locale_bytes = locale.encode("ascii")[:4].ljust(4, b"\x00")
    out = bytearray()
    out.extend(PKT_SIGNATURE)
    out.extend(struct.pack("<H", PKT_VERSION_3_1))
    out.append(sniffer_id & 0xFF)
    out.extend(struct.pack("<I", build))
    out.extend(locale_bytes)
    out.extend(b"\x00" * 40)  # SessionKey
    out.extend(struct.pack("<III", 0, 0, 0))  # unixtime, ticks, optional_data_size

    for index, pkt in enumerate(packets):
        if pkt.direction == "c2s":
            dir_raw = PKT_DIR_CMSG
        elif pkt.direction == "s2c":
            dir_raw = PKT_DIR_SMSG
        else:
            raise CaptureError(f"unsupported packet direction {pkt.direction!r}")
        if not (0 <= pkt.opcode <= 0xFFFF):
            raise CaptureError(f"opcode out of 16-bit range: {pkt.opcode}")
        length = len(pkt.body) + 4
        out.extend(struct.pack("<IIIII", dir_raw, pkt.connection_id, index, 20, length))
        out.extend(b"\x00" * 20)  # OptionalData: IP[16] + port[4]
        out.extend(struct.pack("<I", pkt.opcode))
        out.extend(pkt.body)

    return bytes(out)
