// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Threat synchronization server packets (`CombatPackets.cpp:54-87, 145-149`,
//! `Opcodes.cpp:1565, 2156-2158`):
//! - `SMSG_HIGHEST_THREAT_UPDATE = 0x26D9` (`CONNECTION_TYPE_INSTANCE`)
//! - `SMSG_THREAT_UPDATE         = 0x26DA` (`CONNECTION_TYPE_INSTANCE`)
//! - `SMSG_THREAT_REMOVE         = 0x26DB` (`CONNECTION_TYPE_INSTANCE`)
//! - `SMSG_THREAT_CLEAR          = 0x26DC` (`CONNECTION_TYPE_REALM`)

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::ServerPacket;
use crate::world_packet::WorldPacket;

/// C++ `WorldPackets::Combat::ThreatInfo` (`CombatPackets.h:168-172`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreatInfo {
    pub unit_guid: ObjectGuid,
    /// Fixed-point threat encoded as `int64(ref->GetThreat() * 100)` (`ThreatManager.cpp:839`).
    pub threat: i64,
}

impl ThreatInfo {
    /// Convert a floating-point `ThreatManager` threat amount into the exact C++ 3.4.3
    /// wire value `int64(threat * 100.0)` (`ThreatManager.cpp:839`).
    #[must_use]
    pub fn from_threat_f32_like_cpp(unit_guid: ObjectGuid, threat: f32) -> Self {
        let scaled = if threat.is_finite() {
            (f64::from(threat) * 100.0).clamp(i64::MIN as f64, i64::MAX as f64) as i64
        } else {
            0
        };
        Self {
            unit_guid,
            threat: scaled,
        }
    }
}

/// C++ `WorldPackets::Combat::ThreatUpdate` (`SMSG_THREAT_UPDATE = 0x26DA`,
/// `CONNECTION_TYPE_INSTANCE`, `CombatPackets.cpp:54-65`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreatUpdatePkt {
    pub unit_guid: ObjectGuid,
    pub threat_list: Vec<ThreatInfo>,
}

impl ServerPacket for ThreatUpdatePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ThreatUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.unit_guid);
        pkt.write_int32(self.threat_list.len().min(i32::MAX as usize) as i32);
        for info in &self.threat_list {
            pkt.write_packed_guid(&info.unit_guid);
            pkt.write_int64(info.threat);
        }
    }
}

/// C++ `WorldPackets::Combat::HighestThreatUpdate` (`SMSG_HIGHEST_THREAT_UPDATE = 0x26D9`,
/// `CONNECTION_TYPE_INSTANCE`, `CombatPackets.cpp:67-79`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighestThreatUpdatePkt {
    pub unit_guid: ObjectGuid,
    pub highest_threat_guid: ObjectGuid,
    pub threat_list: Vec<ThreatInfo>,
}

impl ServerPacket for HighestThreatUpdatePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::HighestThreatUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.unit_guid);
        pkt.write_packed_guid(&self.highest_threat_guid);
        pkt.write_int32(self.threat_list.len().min(i32::MAX as usize) as i32);
        for info in &self.threat_list {
            pkt.write_packed_guid(&info.unit_guid);
            pkt.write_int64(info.threat);
        }
    }
}

/// C++ `WorldPackets::Combat::ThreatRemove` (`SMSG_THREAT_REMOVE = 0x26DB`,
/// `CONNECTION_TYPE_INSTANCE`, `CombatPackets.cpp:81-87`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreatRemovePkt {
    pub unit_guid: ObjectGuid,
    pub about_guid: ObjectGuid,
}

impl ServerPacket for ThreatRemovePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ThreatRemove;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.unit_guid);
        pkt.write_packed_guid(&self.about_guid);
    }
}

/// C++ `WorldPackets::Combat::ThreatClear` (`SMSG_THREAT_CLEAR = 0x26DC`,
/// `CONNECTION_TYPE_REALM`, `CombatPackets.cpp:145-149`, `Opcodes.cpp:2156`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThreatClearPkt {
    pub unit_guid: ObjectGuid,
}

impl ServerPacket for ThreatClearPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ThreatClear;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.unit_guid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_packet::WorldPacket;

    #[test]
    fn threat_packets_match_cpp_343_wire_layout() {
        let mob = ObjectGuid::create_creature_like_cpp(1, 0, 1234, 7);
        let tank = ObjectGuid::create_player(1, 101);
        let dps = ObjectGuid::create_player(1, 202);

        // ThreatUpdate (0x26DA)
        let upd = ThreatUpdatePkt {
            unit_guid: mob,
            threat_list: vec![
                ThreatInfo::from_threat_f32_like_cpp(tank, 150.5),
                ThreatInfo::from_threat_f32_like_cpp(dps, 42.25),
            ],
        };
        let bytes = upd.to_bytes();
        let mut pkt = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            pkt.read_uint16().unwrap(),
            ServerOpcodes::ThreatUpdate as u16
        );
        assert_eq!(pkt.read_packed_guid().unwrap(), mob);
        assert_eq!(pkt.read_int32().unwrap(), 2);
        assert_eq!(pkt.read_packed_guid().unwrap(), tank);
        assert_eq!(pkt.read_int64().unwrap(), 15_050);
        assert_eq!(pkt.read_packed_guid().unwrap(), dps);
        assert_eq!(pkt.read_int64().unwrap(), 4_225);
        assert_eq!(pkt.remaining(), 0);

        // HighestThreatUpdate (0x26D9)
        let hi = HighestThreatUpdatePkt {
            unit_guid: mob,
            highest_threat_guid: tank,
            threat_list: vec![ThreatInfo::from_threat_f32_like_cpp(tank, 300.0)],
        };
        let bytes = hi.to_bytes();
        let mut pkt = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            pkt.read_uint16().unwrap(),
            ServerOpcodes::HighestThreatUpdate as u16
        );
        assert_eq!(pkt.read_packed_guid().unwrap(), mob);
        assert_eq!(pkt.read_packed_guid().unwrap(), tank);
        assert_eq!(pkt.read_int32().unwrap(), 1);
        assert_eq!(pkt.read_packed_guid().unwrap(), tank);
        assert_eq!(pkt.read_int64().unwrap(), 30_000);
        assert_eq!(pkt.remaining(), 0);

        // ThreatRemove (0x26DB)
        let rem = ThreatRemovePkt {
            unit_guid: mob,
            about_guid: dps,
        };
        let bytes = rem.to_bytes();
        let mut pkt = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            pkt.read_uint16().unwrap(),
            ServerOpcodes::ThreatRemove as u16
        );
        assert_eq!(pkt.read_packed_guid().unwrap(), mob);
        assert_eq!(pkt.read_packed_guid().unwrap(), dps);
        assert_eq!(pkt.remaining(), 0);

        // ThreatClear (0x26DC, CONNECTION_TYPE_REALM)
        let clr = ThreatClearPkt { unit_guid: mob };
        let bytes = clr.to_bytes();
        let mut pkt = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            pkt.read_uint16().unwrap(),
            ServerOpcodes::ThreatClear as u16
        );
        assert_eq!(pkt.read_packed_guid().unwrap(), mob);
        assert_eq!(pkt.remaining(), 0);
    }
}
