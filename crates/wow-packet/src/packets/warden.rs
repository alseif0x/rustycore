// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Warden packet definitions (`WardenPackets.h/.cpp`).
//!
//! C++ 3.4.3 (`Opcodes.cpp:1016`) leaves `CMSG_WARDEN3_DATA` as
//! `STATUS_UNHANDLED`, while `WorldPackets::Warden::WardenData::Read`
//! (`WardenPackets.cpp:20-29`) defines the framed `uint32 size` + raw payload
//! body consumed by `WorldSession::HandleWardenData` (`Warden.cpp:268-274`).

use crate::{ClientPacket, PacketError, WorldPacket};
use wow_constants::ClientOpcodes;

/// Bounded upper limit for a single client `CMSG_WARDEN3_DATA` payload to
/// guard against malformed-length allocations.
pub const WARDEN_DATA_MAX_PAYLOAD_LEN_LIKE_CPP: usize = 65_536;

/// C++ `WorldPackets::Warden::WardenData` (`CMSG_WARDEN3_DATA`, `0x35ed`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WardenData {
    pub data: Vec<u8>,
}

impl ClientPacket for WardenData {
    const OPCODE: ClientOpcodes = ClientOpcodes::Warden3Data;

    fn read(packet: &mut WorldPacket) -> Result<Self, PacketError> {
        let size = packet.read_uint32()? as usize;
        if size > WARDEN_DATA_MAX_PAYLOAD_LEN_LIKE_CPP {
            return Err(PacketError::InvalidArrayCapacity {
                requested: size,
                max: WARDEN_DATA_MAX_PAYLOAD_LEN_LIKE_CPP,
            });
        }
        let data = if size == 0 {
            Vec::new()
        } else {
            packet.read_bytes(size)?
        };
        Ok(Self { data })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warden_data_reads_length_prefixed_payload_like_cpp() {
        let mut w = WorldPacket::new_empty();
        w.write_uint32(4);
        w.write_bytes(&[0xDE, 0xAD, 0xBE, 0xEF]);

        let mut pkt = WorldPacket::from_bytes(&w.into_data());
        let parsed = WardenData::read(&mut pkt).expect("valid warden payload");
        assert_eq!(parsed.data, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(pkt.remaining(), 0);
    }

    #[test]
    fn warden_data_accepts_zero_length_payload_like_cpp() {
        let mut w = WorldPacket::new_empty();
        w.write_uint32(0);

        let mut pkt = WorldPacket::from_bytes(&w.into_data());
        let parsed = WardenData::read(&mut pkt).expect("empty warden payload");
        assert!(parsed.data.is_empty());
    }

    #[test]
    fn warden_data_rejects_truncated_and_oversized_payloads() {
        let mut truncated = WorldPacket::new_empty();
        truncated.write_uint32(8);
        truncated.write_bytes(&[1, 2, 3]);
        let mut pkt = WorldPacket::from_bytes(&truncated.into_data());
        assert!(WardenData::read(&mut pkt).is_err());

        let mut oversized = WorldPacket::new_empty();
        oversized.write_uint32((WARDEN_DATA_MAX_PAYLOAD_LEN_LIKE_CPP + 1) as u32);
        let mut pkt = WorldPacket::from_bytes(&oversized.into_data());
        assert!(WardenData::read(&mut pkt).is_err());
    }
}
