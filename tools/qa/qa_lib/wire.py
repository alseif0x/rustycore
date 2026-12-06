"""WoW 3.4.3 wire-format helpers: packed ObjectGuid and MSB-first bit streams."""

from __future__ import annotations

HIGH_GUID_PLAYER = 2
HIGH_GUID_WOW_ACCOUNT = 29
HIGH_GUID_BNET_ACCOUNT = 30

_U64_MASK = 0xFFFF_FFFF_FFFF_FFFF
_REALM_ID_MASK = 0x1FFF


class WireError(ValueError):
    """Raised when a 3.4.3 wire primitive cannot be encoded or decoded."""


def make_player_guid(realm_id: int, low: int) -> tuple[int, int]:
    """Return `(low, high)` matching `ObjectGuid::create_player(realm_id, low)`."""
    if realm_id < 0 or realm_id > _REALM_ID_MASK:
        raise WireError(f"realm_id {realm_id} out of 13-bit range 0..={_REALM_ID_MASK}")
    if low < 0 or low > _U64_MASK:
        raise WireError(f"low GUID {low} out of u64 range")
    high = (HIGH_GUID_PLAYER << 58) | ((realm_id & _REALM_ID_MASK) << 42)
    return (low & _U64_MASK, high)


def make_wow_account_guid(account_id: int) -> tuple[int, int]:
    """Return `(low, high)` matching `ObjectGuid::create_wow_account(account_id)`."""
    if account_id < 0 or account_id > _U64_MASK:
        raise WireError(f"account_id {account_id} out of u64 range")
    return (account_id & _U64_MASK, HIGH_GUID_WOW_ACCOUNT << 58)


def make_bnet_account_guid(bnet_account_id: int) -> tuple[int, int]:
    """Return `(low, high)` matching `ObjectGuid::create_bnet_account(bnet_account_id)`."""
    if bnet_account_id < 0 or bnet_account_id > _U64_MASK:
        raise WireError(f"bnet_account_id {bnet_account_id} out of u64 range")
    return (bnet_account_id & _U64_MASK, HIGH_GUID_BNET_ACCOUNT << 58)


def pack_guid(low: int, high: int) -> bytes:
    """Encode a 128-bit WoW 3.4.3 packed ObjectGuid `(low, high)`."""
    if low < 0 or low > _U64_MASK or high < 0 or high > _U64_MASK:
        raise WireError(f"GUID components out of u64 range: low={low}, high={high}")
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
    if offset < 0 or offset + 2 > len(data):
        raise WireError(f"truncated packed guid header at offset {offset} (len={len(data)})")
    low_mask, high_mask = data[offset], data[offset + 1]
    offset += 2
    values: list[int] = []
    for mask in (low_mask, high_mask):
        val = 0
        for i in range(8):
            if mask & (1 << i):
                if offset >= len(data):
                    raise WireError(f"truncated packed guid bytes at offset {offset}")
                val |= data[offset] << (8 * i)
                offset += 1
        values.append(val)
    return (values[0], values[1]), offset


class BitWriter:
    """MSB-first WoW 3.4.3 packet bit writer matching TrinityCore `ByteBuffer::WriteBits`."""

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
        if count < 0:
            raise WireError(f"negative bit count: {count}")
        if value < 0 or value >= (1 << count):
            raise WireError(f"value {value} does not fit in {count} unsigned bits")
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

    def write_guid(self, guid: tuple[int, int]) -> None:
        self.write_bytes(pack_guid(guid[0], guid[1]))

    def to_bytes(self) -> bytes:
        self.flush_bits()
        return bytes(self._buf)


class BitReader:
    """MSB-first WoW 3.4.3 packet bit reader matching TrinityCore `ByteBuffer::ReadBits`."""

    def __init__(self, data: bytes, offset: int = 0) -> None:
        if offset < 0 or offset > len(data):
            raise WireError(f"initial offset {offset} out of bounds for len={len(data)}")
        self._data = data
        self.offset = offset
        self._cur = 0
        self._rem = 0

    @property
    def remaining(self) -> int:
        """Whole unread bytes remaining (excluding any partially consumed bit byte)."""
        return len(self._data) - self.offset

    def read_bit(self) -> bool:
        if self._rem == 0:
            if self.offset >= len(self._data):
                raise WireError(f"truncated bit stream at offset {self.offset}")
            self._cur = self._data[self.offset]
            self.offset += 1
            self._rem = 8
        self._rem -= 1
        return bool((self._cur >> self._rem) & 1)

    def read_bits(self, count: int) -> int:
        if count < 0:
            raise WireError(f"negative bit count: {count}")
        value = 0
        for _ in range(count):
            value = (value << 1) | (1 if self.read_bit() else 0)
        return value

    def align(self) -> None:
        self._rem = 0

    def read_bytes(self, length: int) -> bytes:
        if length < 0:
            raise WireError(f"negative byte length: {length}")
        self.align()
        if self.offset + length > len(self._data):
            raise WireError(
                f"truncated byte stream: need {length} bytes at offset {self.offset}, "
                f"have {len(self._data) - self.offset}"
            )
        chunk = self._data[self.offset : self.offset + length]
        self.offset += length
        return chunk

    def read_guid(self) -> tuple[int, int]:
        self.align()
        value, self.offset = unpack_guid(self._data, self.offset)
        return value
