// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Classic 3.4.3 periodic aura & dispel combat-log packets:
//! - `SMSG_SPELL_PERIODIC_AURA_LOG` (`CombatLogPackets.cpp:192-233`)
//! - `SMSG_SPELL_DISPELL_LOG` (`CombatLogPackets.cpp:420-447`)
//! - `SMSG_DISPEL_FAILED` (`SpellPackets.cpp:982-992`, `0x2C2D`)

use super::{ObjectGuid, ServerOpcodes, ServerPacket, SpellCastLogData, WorldPacket};

/// One effect row in C++ `WorldPackets::CombatLog::SpellPeriodicAuraLog::SpellLogEffect`
/// (`CombatLogPackets.h:119-132`, `CombatLogPackets.cpp:201-228`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpellPeriodicAuraLogEffect {
    pub effect: i32,
    pub amount: i32,
    pub original_damage: i32,
    pub over_heal_or_kill: i32,
    pub school_mask_or_power: i32,
    pub absorbed_or_amplitude: i32,
    pub resisted: i32,
    pub crit: bool,
}

/// C++ `WorldPackets::CombatLog::SpellPeriodicAuraLog` (`CombatLogPackets.h:110`,
/// `CombatLogPackets.cpp:192-233`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellPeriodicAuraLogPkt {
    pub target_guid: ObjectGuid,
    pub caster_guid: ObjectGuid,
    pub spell_id: i32,
    pub effects: Vec<SpellPeriodicAuraLogEffect>,
}

impl ServerPacket for SpellPeriodicAuraLogPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellPeriodicAuraLog;

    fn write(&self, pkt: &mut WorldPacket) {
        self.write_with_log_data(pkt, false);
    }
}

impl SpellPeriodicAuraLogPkt {
    pub fn to_full_log_bytes_like_cpp(&self) -> Vec<u8> {
        let mut pkt = WorldPacket::new_server(Self::OPCODE);
        self.write_with_log_data(&mut pkt, true);
        pkt.into_data()
    }

    fn write_with_log_data(&self, pkt: &mut WorldPacket, full: bool) {
        pkt.write_packed_guid(&self.target_guid);
        pkt.write_packed_guid(&self.caster_guid);
        pkt.write_int32(self.spell_id);
        pkt.write_uint32(self.effects.len() as u32);
        pkt.write_bit(full);
        pkt.flush_bits();

        for effect in &self.effects {
            pkt.write_int32(effect.effect);
            pkt.write_int32(effect.amount);
            pkt.write_int32(effect.original_damage);
            pkt.write_int32(effect.over_heal_or_kill);
            pkt.write_int32(effect.school_mask_or_power);
            pkt.write_int32(effect.absorbed_or_amplitude);
            pkt.write_int32(effect.resisted);
            pkt.write_uint32(0u32); // Supporters.size()
            pkt.write_bit(effect.crit);
            pkt.write_bit(false); // DebugInfo.has_value()
            pkt.write_bit(false); // ContentTuning.has_value()
            pkt.flush_bits();
        }

        if full {
            SpellCastLogData::default().write(pkt);
        }
    }
}

/// One dispelled aura entry in C++ `WorldPackets::CombatLog::SpellDispellData`
/// (`CombatLogPackets.cpp:420-432`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellDispellData {
    pub spell_id: i32,
    pub harmful: bool,
    pub rolled: Option<i32>,
    pub needed: Option<i32>,
}

/// C++ `WorldPackets::CombatLog::SpellDispellLog` (`CombatLogPackets.cpp:434-447`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellDispellLogPkt {
    pub is_steal: bool,
    pub is_break: bool,
    pub target_guid: ObjectGuid,
    pub caster_guid: ObjectGuid,
    pub dispelled_by_spell_id: i32,
    pub data: Vec<SpellDispellData>,
}

impl ServerPacket for SpellDispellLogPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellDispellLog;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.is_steal);
        pkt.write_bit(self.is_break);
        pkt.flush_bits();
        pkt.write_packed_guid(&self.target_guid);
        pkt.write_packed_guid(&self.caster_guid);
        pkt.write_int32(self.dispelled_by_spell_id);
        pkt.write_uint32(self.data.len() as u32);
        for entry in &self.data {
            pkt.write_int32(entry.spell_id);
            pkt.write_bit(entry.harmful);
            pkt.write_bit(entry.rolled.is_some());
            pkt.write_bit(entry.needed.is_some());
            pkt.flush_bits();
            if let Some(rolled) = entry.rolled {
                pkt.write_int32(rolled);
            }
            if let Some(needed) = entry.needed {
                pkt.write_int32(needed);
            }
        }
    }
}

/// C++ `WorldPackets::CombatLog::SpellInterruptLog` (`CombatLogPackets.cpp:235-243`,
/// `SMSG_SPELL_INTERRUPT_LOG = 0x2C1D`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellInterruptLogPkt {
    pub caster: ObjectGuid,
    pub victim: ObjectGuid,
    pub interrupted_spell_id: i32,
    pub spell_id: i32,
}

impl ServerPacket for SpellInterruptLogPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellInterruptLog;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.caster);
        pkt.write_packed_guid(&self.victim);
        pkt.write_int32(self.interrupted_spell_id);
        pkt.write_int32(self.spell_id);
    }
}

/// C++ `WorldPackets::CombatLog::SpellOrDamageImmune` (`CombatLogPackets.cpp:318-327`,
/// `SMSG_SPELL_OR_DAMAGE_IMMUNE = 0x2C2C`, emitted by `AuraEffect::SendTickImmune`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellOrDamageImmunePkt {
    pub caster_guid: ObjectGuid,
    pub victim_guid: ObjectGuid,
    pub spell_id: u32,
    pub is_periodic: bool,
}

impl ServerPacket for SpellOrDamageImmunePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellOrDamageImmune;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.caster_guid);
        pkt.write_packed_guid(&self.victim_guid);
        pkt.write_uint32(self.spell_id);
        pkt.write_bit(self.is_periodic);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Spells::DispelFailed` (`SpellPackets.cpp:982-992`,
/// `SMSG_DISPEL_FAILED = 0x2C2D`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispelFailedPkt {
    pub caster_guid: ObjectGuid,
    pub victim_guid: ObjectGuid,
    pub spell_id: u32,
    pub failed_spells: Vec<i32>,
}

impl ServerPacket for DispelFailedPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::DispelFailed;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.caster_guid);
        pkt.write_packed_guid(&self.victim_guid);
        pkt.write_uint32(self.spell_id);
        pkt.write_uint32(self.failed_spells.len() as u32);
        for &failed_spell in &self.failed_spells {
            pkt.write_int32(failed_spell);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periodic_aura_log_and_dispell_log_match_cpp_343_wire_layout() {
        let periodic = SpellPeriodicAuraLogPkt {
            target_guid: ObjectGuid::EMPTY,
            caster_guid: ObjectGuid::EMPTY,
            spell_id: 172,
            effects: vec![SpellPeriodicAuraLogEffect {
                effect: 3, // SPELL_AURA_PERIODIC_DAMAGE
                amount: 42,
                original_damage: 42,
                over_heal_or_kill: -1,
                school_mask_or_power: 0x20,
                absorbed_or_amplitude: 0,
                resisted: 0,
                crit: true,
            }],
        }
        .to_bytes();
        assert_eq!(
            &periodic[..2],
            &(ServerOpcodes::SpellPeriodicAuraLog as u16).to_le_bytes()
        );
        // Header: 2 (opcode) + 2 (target) + 2 (caster) + 4 (spell_id) + 4 (count=1) + 1 (log_bit=0) = 15
        // Effect: 8 * 4 (i32/u32 fields) + 1 (bits: crit=1 -> 0x80) = 33
        assert_eq!(periodic.len(), 15 + 33);
        assert_eq!(&periodic[6..10], &172_i32.to_le_bytes());
        assert_eq!(&periodic[10..14], &1_u32.to_le_bytes());
        assert_eq!(periodic[14], 0x00);
        assert_eq!(&periodic[15..19], &3_i32.to_le_bytes());
        assert_eq!(&periodic[19..23], &42_i32.to_le_bytes());
        assert_eq!(periodic[47], 0x80);

        let dispell = SpellDispellLogPkt {
            is_steal: false,
            is_break: false,
            target_guid: ObjectGuid::EMPTY,
            caster_guid: ObjectGuid::EMPTY,
            dispelled_by_spell_id: 527,
            data: vec![SpellDispellData {
                spell_id: 118,
                harmful: true,
                rolled: None,
                needed: None,
            }],
        }
        .to_bytes();
        assert_eq!(
            &dispell[..2],
            &(ServerOpcodes::SpellDispellLog as u16).to_le_bytes()
        );
        // 2 (opcode) + 1 (bits) + 2 (target) + 2 (caster) + 4 (by_spell) + 4 (count=1) + 4 (spell_id) + 1 (bits: harmful=1 -> 0x80)
        assert_eq!(dispell.len(), 20);
        assert_eq!(&dispell[7..11], &527_i32.to_le_bytes());
        assert_eq!(&dispell[11..15], &1_u32.to_le_bytes());
        assert_eq!(&dispell[15..19], &118_i32.to_le_bytes());
        assert_eq!(dispell[19], 0x80);
    }

    #[test]
    fn spell_interrupt_log_matches_cpp_343_wire_layout() {
        let bytes = SpellInterruptLogPkt {
            caster: ObjectGuid::EMPTY,
            victim: ObjectGuid::EMPTY,
            interrupted_spell_id: 116,
            spell_id: 1766,
        }
        .to_bytes();
        assert_eq!(
            &bytes[..2],
            &(ServerOpcodes::SpellInterruptLog as u16).to_le_bytes()
        );
        // 2 (opcode) + 2 (empty caster) + 2 (empty victim) + 4 (interrupted) + 4 (spell_id) = 14
        assert_eq!(bytes.len(), 14);
        assert_eq!(&bytes[6..10], &116_i32.to_le_bytes());
        assert_eq!(&bytes[10..14], &1766_i32.to_le_bytes());
    }

    #[test]
    fn dispel_failed_matches_cpp_343_wire_layout() {
        let bytes = DispelFailedPkt {
            caster_guid: ObjectGuid::EMPTY,
            victim_guid: ObjectGuid::EMPTY,
            spell_id: 527,
            failed_spells: vec![172, 30108],
        }
        .to_bytes();
        assert_eq!(
            &bytes[..2],
            &(ServerOpcodes::DispelFailed as u16).to_le_bytes()
        );
        // 2 (opcode) + 2 (empty caster) + 2 (empty victim) + 4 (spell_id) + 4 (count=2) + 8 (2 * i32) = 22
        assert_eq!(bytes.len(), 22);
        assert_eq!(&bytes[6..10], &527_u32.to_le_bytes());
        assert_eq!(&bytes[10..14], &2_u32.to_le_bytes());
        assert_eq!(&bytes[14..18], &172_i32.to_le_bytes());
        assert_eq!(&bytes[18..22], &30108_i32.to_le_bytes());
    }

    #[test]
    fn spell_or_damage_immune_matches_cpp_343_wire_layout() {
        let bytes = SpellOrDamageImmunePkt {
            caster_guid: ObjectGuid::EMPTY,
            victim_guid: ObjectGuid::EMPTY,
            spell_id: 172,
            is_periodic: true,
        }
        .to_bytes();
        assert_eq!(
            &bytes[..2],
            &(ServerOpcodes::SpellOrDamageImmune as u16).to_le_bytes()
        );
        // 2 (opcode) + 2 (empty caster) + 2 (empty victim) + 4 (spell_id) + 1 (is_periodic=1 -> 0x80) = 11
        assert_eq!(bytes.len(), 11);
        assert_eq!(&bytes[6..10], &172_u32.to_le_bytes());
        assert_eq!(bytes[10], 0x80);
    }
}
