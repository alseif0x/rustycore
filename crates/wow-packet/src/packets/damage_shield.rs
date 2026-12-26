// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Damage-shield combat log packet (`SMSG_SPELL_DAMAGE_SHIELD = 0x2C2E`,
//! `CONNECTION_TYPE_INSTANCE`, `CombatLogPackets.h:261-276`,
//! `CombatLogPackets.cpp:329-344`).

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::ServerPacket;
use crate::packets::spell::SpellCastLogData;
use crate::world_packet::WorldPacket;

/// C++ `WorldPackets::CombatLog::SpellDamageShield` (`SMSG_SPELL_DAMAGE_SHIELD = 0x2C2E`,
/// `CONNECTION_TYPE_INSTANCE`, `CombatLogPackets.cpp:329-344`).
///
/// Writes `Attacker` and `Defender` packed GUIDs, `SpellID`, `TotalDamage`, `OriginalDamage`,
/// `OverKill`, `SchoolMask`, `LogAbsorbed`, `WriteLogDataBit()`, `FlushBits()`, and `WriteLogData()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellDamageShield {
    pub attacker: ObjectGuid,
    pub defender: ObjectGuid,
    pub spell_id: i32,
    pub total_damage: i32,
    pub original_damage: i32,
    pub overkill: i32,
    pub school_mask: i32,
    pub log_absorbed: i32,
    pub log_data: Option<SpellCastLogData>,
}

impl ServerPacket for SpellDamageShield {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellDamageShield;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.attacker);
        pkt.write_packed_guid(&self.defender);
        pkt.write_int32(self.spell_id);
        pkt.write_int32(self.total_damage);
        pkt.write_int32(self.original_damage);
        pkt.write_int32(self.overkill);
        pkt.write_int32(self.school_mask);
        pkt.write_int32(self.log_absorbed);
        pkt.write_bit(self.log_data.is_some());
        pkt.flush_bits();
        if let Some(log) = &self.log_data {
            log.write(pkt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::spell::SpellLogPowerData;

    fn sample_guids() -> (ObjectGuid, ObjectGuid) {
        (
            ObjectGuid::new(0x0800_0000_0000_0001, 0x0000_0000_0000_0007),
            ObjectGuid::new(0x2000_0000_0000_0002, 0x0000_0000_0000_0009),
        )
    }

    fn build_packet(fields: [i32; 6], log_data: Option<SpellCastLogData>) -> SpellDamageShield {
        let (attacker, defender) = sample_guids();
        SpellDamageShield {
            attacker,
            defender,
            spell_id: fields[0],
            total_damage: fields[1],
            original_damage: fields[2],
            overkill: fields[3],
            school_mask: fields[4],
            log_absorbed: fields[5],
            log_data,
        }
    }

    fn push_i32s(out: &mut Vec<u8>, vals: &[i32]) {
        for &val in vals {
            out.extend_from_slice(&val.to_le_bytes());
        }
    }

    fn expected_prefix(fields: &[i32; 6]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&0x2c2e_u16.to_le_bytes());
        out.extend_from_slice(&[0x01, 0x81, 0x07, 0x01, 0x08]);
        out.extend_from_slice(&[0x01, 0x81, 0x09, 0x02, 0x20]);
        push_i32s(&mut out, fields);
        out
    }

    fn assert_i32s(pkt: &mut WorldPacket, vals: &[i32]) {
        for &val in vals {
            assert_eq!(pkt.read_int32().expect("i32"), val);
        }
    }

    fn read_prefix(bytes: &[u8], fields: &[i32; 6]) -> WorldPacket {
        let (attacker, defender) = sample_guids();
        let mut pkt = WorldPacket::from_bytes(bytes);
        assert_eq!(pkt.read_uint16().expect("opcode"), 0x2c2e);
        assert_eq!(pkt.read_packed_guid().expect("attacker"), attacker);
        assert_eq!(pkt.read_packed_guid().expect("defender"), defender);
        assert_i32s(&mut pkt, fields);
        pkt
    }

    #[test]
    fn spell_damage_shield_without_log_data_matches_cpp_343_wire_bytes() {
        let fields = [467, 18, 25, 0, 8, 7];
        let bytes = build_packet(fields, None).to_bytes();

        let mut expected = expected_prefix(&fields);
        expected.push(0x00); // log_data bit = 0, flushed
        assert_eq!(bytes, expected);

        let mut pkt = read_prefix(&bytes, &fields);
        assert!(!pkt.read_bit().expect("has_log_data"));
        assert!(pkt.is_empty());
    }

    #[test]
    fn spell_damage_shield_with_log_data_matches_cpp_343_wire_bytes() {
        let fields = [7_294, 32, 32, 4, 2, 0];
        let power = |power_type, amount, cost| SpellLogPowerData {
            power_type,
            amount,
            cost,
        };
        let log_data = SpellCastLogData {
            health: 1_200,
            attack_power: 150,
            spell_power: 42,
            armor: 800,
            power_data: vec![power(0, 500, 0), power(1, 35, 10)],
        };
        let bytes = build_packet(fields, Some(log_data)).to_bytes();

        let mut expected = expected_prefix(&fields);
        expected.push(0x80); // log_data bit = 1, flushed
        expected.extend_from_slice(&1_200_i64.to_le_bytes());
        push_i32s(&mut expected, &[150, 42, 800]);
        expected.extend_from_slice(&[0x01, 0x00]); // 2 in 9 bits MSB-first, flushed
        push_i32s(&mut expected, &[0, 500, 0, 1, 35, 10]);
        assert_eq!(bytes, expected);

        let mut pkt = read_prefix(&bytes, &fields);
        assert!(pkt.read_bit().expect("has_log_data"));
        assert_eq!(pkt.read_int64().expect("health"), 1_200);
        assert_i32s(&mut pkt, &[150, 42, 800]);
        assert_eq!(pkt.read_bits(9).expect("power_count"), 2);
        assert_i32s(&mut pkt, &[0, 500, 0, 1, 35, 10]);
        assert!(pkt.is_empty());
    }
}
