"""Shared sandbox-first QA utilities for RustyCore (3.4.3).

Submodules:
- `wire`: 3.4.3 packed ObjectGuid helpers and MSB-first BitWriter/BitReader.
- `capture`: Rust `.bin`/`.meta` loader, connection-routing validator, and PKT 3.1 reader.
- `config`: Safe parser for `qa-{bnetserver,worldserver}.conf` and `.env.local` (redacted).
"""

from . import capture, config, wire

__all__ = ["capture", "config", "wire"]
