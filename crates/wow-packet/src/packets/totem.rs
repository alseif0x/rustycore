// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Totem packet definitions.

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};

/// C++ `WorldPackets::Totem::TotemDestroyed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotemDestroyed {
    pub slot: u8,
    pub totem_guid: ObjectGuid,
}

impl ClientPacket for TotemDestroyed {
    const OPCODE: ClientOpcodes = ClientOpcodes::TotemDestroyed;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let slot = pkt.read_uint8()?;
        let totem_guid = pkt.read_packed_guid()?;
        Ok(Self { slot, totem_guid })
    }
}

/// C++ `WorldPackets::Totem::TotemCreated` (`TotemPackets.cpp:25-36`,
/// `ServerOpcodes::TotemCreated = 0x26c8`).
#[derive(Debug, Clone, PartialEq)]
pub struct TotemCreated {
    pub slot: u8,
    pub totem: ObjectGuid,
    pub duration_ms: i32,
    pub spell_id: i32,
    pub time_mod: f32,
    pub cannot_dismiss: bool,
}

impl ServerPacket for TotemCreated {
    const OPCODE: ServerOpcodes = ServerOpcodes::TotemCreated;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.slot);
        pkt.write_packed_guid(&self.totem);
        pkt.write_int32(self.duration_ms);
        pkt.write_int32(self.spell_id);
        pkt.write_float(self.time_mod);
        pkt.write_bit(self.cannot_dismiss);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Totem::TotemMoved` (`TotemPackets.cpp:38-45`,
/// `ServerOpcodes::TotemMoved = 0x26ca`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TotemMoved {
    pub slot: u8,
    pub new_slot: u8,
    pub totem: ObjectGuid,
}

impl ServerPacket for TotemMoved {
    const OPCODE: ServerOpcodes = ServerOpcodes::TotemMoved;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.slot);
        pkt.write_uint8(self.new_slot);
        pkt.write_packed_guid(&self.totem);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totem_destroyed_reads_cpp_slot_then_guid() {
        let totem_guid = ObjectGuid::create_player(1, 42);
        let mut pkt = WorldPacket::new_empty();
        pkt.write_uint8(2);
        pkt.write_packed_guid(&totem_guid);
        pkt.reset_read();

        let parsed = TotemDestroyed::read(&mut pkt).unwrap();
        assert_eq!(parsed.slot, 2);
        assert_eq!(parsed.totem_guid, totem_guid);
        assert!(pkt.is_empty());
    }

    #[test]
    fn totem_created_writes_cpp_343_wire_order_exactly() {
        let totem_guid = ObjectGuid::create_creature_like_cpp(1, 0, 5_873, 77);
        let msg = TotemCreated {
            slot: 1,
            totem: totem_guid,
            duration_ms: 120_000,
            spell_id: 8_075,
            time_mod: 1.0,
            cannot_dismiss: true,
        };
        let bytes = msg.to_bytes();
        let mut pkt = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            pkt.read_uint16().unwrap(),
            ServerOpcodes::TotemCreated as u16
        );
        assert_eq!(pkt.read_uint8().unwrap(), 1);
        assert_eq!(pkt.read_packed_guid().unwrap(), totem_guid);
        assert_eq!(pkt.read_int32().unwrap(), 120_000);
        assert_eq!(pkt.read_int32().unwrap(), 8_075);
        assert_eq!(pkt.read_float().unwrap(), 1.0);
        assert!(pkt.read_bit().unwrap());
        assert!(pkt.is_empty());
    }

    #[test]
    fn totem_moved_writes_cpp_343_wire_order_exactly() {
        let totem_guid = ObjectGuid::create_creature_like_cpp(1, 0, 5_873, 78);
        let msg = TotemMoved {
            slot: 0,
            new_slot: 2,
            totem: totem_guid,
        };
        let bytes = msg.to_bytes();
        let mut pkt = WorldPacket::from_bytes(&bytes);
        assert_eq!(pkt.read_uint16().unwrap(), ServerOpcodes::TotemMoved as u16);
        assert_eq!(pkt.read_uint8().unwrap(), 0);
        assert_eq!(pkt.read_uint8().unwrap(), 2);
        assert_eq!(pkt.read_packed_guid().unwrap(), totem_guid);
        assert!(pkt.is_empty());
    }
}
