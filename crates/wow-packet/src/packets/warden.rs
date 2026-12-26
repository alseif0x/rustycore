// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Warden3 packet definitions verified against `WowClassic.exe` `3.4.3.54261`.
//!
//! - `CMSG_WARDEN3_DATA` (`0x35ED`, client serializer `0x14076a220`):
//!   `warden_token: u32` (echoed from `SMSG_WARDEN3_ENABLED` `[0x14311a510]`),
//!   `size: u32`, `data: [u8; size]`.
//! - `SMSG_WARDEN3_DATA` (`0x2577`, `REALM`, client reader `0x14072842e`):
//!   `size: u32`, `data: [u8; size]`.
//! - `SMSG_WARDEN3_ENABLED` (`0x2822`, `REALM`, client handler `0x14165a510`):
//!   `warden_token: u32` (stored into `[0x14311a510]`).
//! - `SMSG_WARDEN3_DISABLED` (`0x2823`, `REALM`, client handler `0x14165a4a0`):
//!   0-byte payload (clears `[0x14311a510]`).

use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};
use wow_constants::{ClientOpcodes, ServerOpcodes};

/// Bounded upper limit for a single client `CMSG_WARDEN3_DATA` payload to
/// guard against malformed-length allocations.
pub const WARDEN_DATA_MAX_PAYLOAD_LEN_LIKE_CPP: usize = 65_536;

/// `CMSG_WARDEN3_DATA` (`0x35ED`, verified `3.4.3.54261` `0x14076a220`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WardenData {
    /// Session Warden token echoed from `SMSG_WARDEN3_ENABLED` (`[0x14311a510]`).
    pub warden_token: u32,
    pub data: Vec<u8>,
}

impl ClientPacket for WardenData {
    const OPCODE: ClientOpcodes = ClientOpcodes::Warden3Data;

    fn read(packet: &mut WorldPacket) -> Result<Self, PacketError> {
        let warden_token = packet.read_uint32()?;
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
        Ok(Self { warden_token, data })
    }
}

/// `SMSG_WARDEN3_DATA` (`0x2577`, `REALM`, verified `3.4.3.54261` `0x14072842e`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Warden3DataServerPkt {
    pub data: Vec<u8>,
}

impl ServerPacket for Warden3DataServerPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::Warden3Data;

    fn write(&self, packet: &mut WorldPacket) {
        packet.write_uint32(self.data.len() as u32);
        packet.write_bytes(&self.data);
    }
}

/// `SMSG_WARDEN3_ENABLED` (`0x2822`, `REALM`, verified `3.4.3.54261` `0x140733932`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Warden3EnabledPkt {
    pub warden_token: u32,
}

impl ServerPacket for Warden3EnabledPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::Warden3Enabled;

    fn write(&self, packet: &mut WorldPacket) {
        packet.write_uint32(self.warden_token);
    }
}

/// `SMSG_WARDEN3_DISABLED` (`0x2823`, `REALM`, verified `3.4.3.54261` `0x14073396c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Warden3DisabledPkt;

impl ServerPacket for Warden3DisabledPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::Warden3Disabled;

    fn write(&self, _packet: &mut WorldPacket) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warden_data_reads_54261_token_and_length_prefixed_payload() {
        let mut w = WorldPacket::new_empty();
        w.write_uint32(0x1122_3344);
        w.write_uint32(4);
        w.write_bytes(&[0xDE, 0xAD, 0xBE, 0xEF]);

        let mut pkt = WorldPacket::from_bytes(&w.into_data());
        let parsed = WardenData::read(&mut pkt).expect("valid warden payload");
        assert_eq!(parsed.warden_token, 0x1122_3344);
        assert_eq!(parsed.data, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(pkt.remaining(), 0);
    }

    #[test]
    fn warden_data_accepts_zero_length_payload_like_cpp() {
        let mut w = WorldPacket::new_empty();
        w.write_uint32(7);
        w.write_uint32(0);

        let mut pkt = WorldPacket::from_bytes(&w.into_data());
        let parsed = WardenData::read(&mut pkt).expect("empty warden payload");
        assert_eq!(parsed.warden_token, 7);
        assert!(parsed.data.is_empty());
        assert_eq!(pkt.remaining(), 0);
    }

    #[test]
    fn warden_data_rejects_truncated_and_oversized_payloads() {
        let mut truncated = WorldPacket::new_empty();
        truncated.write_uint32(1);
        truncated.write_uint32(8);
        truncated.write_bytes(&[1, 2, 3]);
        let mut pkt = WorldPacket::from_bytes(&truncated.into_data());
        assert!(WardenData::read(&mut pkt).is_err());

        let mut oversized = WorldPacket::new_empty();
        oversized.write_uint32(1);
        oversized.write_uint32((WARDEN_DATA_MAX_PAYLOAD_LEN_LIKE_CPP + 1) as u32);
        let mut pkt = WorldPacket::from_bytes(&oversized.into_data());
        assert!(WardenData::read(&mut pkt).is_err());
    }

    #[test]
    fn warden3_server_packets_match_54261_layouts() {
        let data_raw = Warden3DataServerPkt {
            data: vec![0xAA, 0xBB, 0xCC],
        }
        .to_bytes();
        let mut r = WorldPacket::from_bytes(&data_raw);
        assert_eq!(r.read_uint16().unwrap(), ServerOpcodes::Warden3Data as u16);
        assert_eq!(r.read_uint32().unwrap(), 3);
        assert_eq!(r.read_bytes(3).unwrap(), vec![0xAA, 0xBB, 0xCC]);
        assert_eq!(r.remaining(), 0);

        let en_raw = Warden3EnabledPkt {
            warden_token: 0xDEAD_BEEF,
        }
        .to_bytes();
        let mut r = WorldPacket::from_bytes(&en_raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::Warden3Enabled as u16
        );
        assert_eq!(r.read_uint32().unwrap(), 0xDEAD_BEEF);
        assert_eq!(r.remaining(), 0);

        let dis_raw = Warden3DisabledPkt.to_bytes();
        let mut r = WorldPacket::from_bytes(&dis_raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::Warden3Disabled as u16
        );
        assert_eq!(r.remaining(), 0);
    }
}
