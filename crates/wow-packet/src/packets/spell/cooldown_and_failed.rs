// Copyright (c) 2026 alseif0x
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Spell cast-failed and cooldown wire packets.

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use super::SpellCastVisual;
use crate::{ServerPacket, WorldPacket};

// ── SMSG_CAST_FAILED ─────────────────────────────────────────────

/// `SMSG_CAST_FAILED` — generic failure response for a spell cast.
/// Sent when the player tries to cast a spell they don't know.
pub struct CastFailed {
    pub cast_id: ObjectGuid,
    pub spell_id: i32,
    pub visual: SpellCastVisual,
    /// SpellCastResult failure reason (0 = SpellCastResult::Ok, but we use non-zero).
    /// Common: 2 = NotKnown, 70 = NotReady, 5 = BadTargets
    pub reason: i32,
    pub fail_arg1: i32,
    pub fail_arg2: i32,
}

impl ServerPacket for CastFailed {
    // C++: SpellPackets.h CastFailed / SMSG_CAST_FAILED.
    const OPCODE: ServerOpcodes = ServerOpcodes::CastFailed;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.cast_id);
        pkt.write_int32(self.spell_id);
        self.visual.write(pkt);
        pkt.write_int32(self.reason);
        pkt.write_int32(self.fail_arg1);
        pkt.write_int32(self.fail_arg2);
    }
}

// ── CooldownEvent (SMSG 0x26b9) ──────────────────────────────────────

/// Sent after a spell fires to notify the client that a cooldown has started.
/// The client uses this to display the GCD / cooldown animation on action buttons.
/// C# ref: SpellPackets.CooldownEvent (ConnectionType.Instance)
pub struct CooldownEvent {
    pub spell_id: i32,
    pub is_pet: bool,
}

impl ServerPacket for CooldownEvent {
    const OPCODE: ServerOpcodes = ServerOpcodes::CooldownEvent;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.spell_id);
        pkt.write_bit(self.is_pet);
        pkt.flush_bits();
    }
}

// ── SpellCooldownEntry / SpellCooldownPkt (SMSG 0x2c15) ──────────────

/// One entry in a SpellCooldownPkt.
/// C# ref: SpellPackets.SpellCooldownStruct
#[derive(Clone)]
pub struct SpellCooldownEntry {
    /// Spell ID (SrecID in C#).
    pub spell_id: i32,
    /// Remaining cooldown in milliseconds (0 = use category cooldown).
    pub cooldown_ms: u32,
    /// Cooldown modifier rate (1.0 = unmodified).
    pub mod_rate: f32,
}

/// Sends a list of spell cooldowns to the client.
/// Sent on login to restore active cooldowns, and optionally after each cast.
/// C# ref: SpellPackets.SpellCooldownPkt (ConnectionType.Instance)
pub struct SpellCooldownPkt {
    pub caster: wow_core::ObjectGuid,
    /// SpellCooldownFlags: 0x1 = IncludeGCD, 0x2 = InitialLogin, 0x4 = OnHold
    pub flags: u8,
    pub cooldowns: Vec<SpellCooldownEntry>,
}

impl ServerPacket for SpellCooldownPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellCooldown;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.caster);
        pkt.write_uint8(self.flags);
        pkt.write_uint32(self.cooldowns.len() as u32);
        for cd in &self.cooldowns {
            pkt.write_int32(cd.spell_id);
            pkt.write_uint32(cd.cooldown_ms);
            pkt.write_float(cd.mod_rate);
        }
    }
}

// ── ClearCooldowns (SMSG 0x2c23) ─────────────────────────────────────

/// `SMSG_CLEAR_COOLDOWNS` (`0x2C23`, `SpellPackets.h:523-532`, `SpellPackets.cpp:585-595`,
/// `CONNECTION_TYPE_INSTANCE`). Sent by `SpellHistory::ResetCooldowns` (e.g. `AtEndOfEncounter`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearCooldowns {
    pub spell_ids: Vec<i32>,
    pub is_pet: bool,
}

impl ServerPacket for ClearCooldowns {
    const OPCODE: ServerOpcodes = ServerOpcodes::ClearCooldowns;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.spell_ids.len() as u32);
        for &spell_id in &self.spell_ids {
            pkt.write_int32(spell_id);
        }
        pkt.write_bit(self.is_pet);
        pkt.flush_bits();
    }
}

// ── SetSpellCharges (SMSG 0x2c26) ────────────────────────────────────

/// `SMSG_SET_SPELL_CHARGES` (`0x2C26`, `SpellPackets.h:625-637`,
/// `SpellPackets.cpp:683-693`, `CONNECTION_TYPE_INSTANCE`). Sent by
/// `SpellHistory::SendSetSpellCharges` (e.g. `RestoreCharge`, `ModifyChargeRecoveryTime`).
#[derive(Debug, Clone, PartialEq)]
pub struct SetSpellCharges {
    pub category: i32,
    pub next_recovery_time: u32,
    pub consumed_charges: u8,
    pub charge_mod_rate: f32,
    pub is_pet: bool,
}

impl ServerPacket for SetSpellCharges {
    const OPCODE: ServerOpcodes = ServerOpcodes::SetSpellCharges;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.category);
        pkt.write_uint32(self.next_recovery_time);
        pkt.write_uint8(self.consumed_charges);
        pkt.write_float(self.charge_mod_rate);
        pkt.write_bit(self.is_pet);
        pkt.flush_bits();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_cooldowns_encodes_count_ids_and_is_pet_bit() {
        let mut pkt = WorldPacket::new_empty();
        ClearCooldowns {
            spell_ids: vec![2825, 32_182],
            is_pet: true,
        }
        .write(&mut pkt);
        let mut reader = WorldPacket::from_bytes(pkt.data());
        assert_eq!(reader.read_uint32().unwrap(), 2);
        assert_eq!(reader.read_int32().unwrap(), 2825);
        assert_eq!(reader.read_int32().unwrap(), 32_182);
        assert!(reader.read_bit().unwrap());
    }

    #[test]
    fn set_spell_charges_encodes_cpp_wire_layout() {
        let mut pkt = WorldPacket::new_empty();
        SetSpellCharges {
            category: 44,
            next_recovery_time: 7_500,
            consumed_charges: 1,
            charge_mod_rate: 1.0,
            is_pet: false,
        }
        .write(&mut pkt);
        let mut reader = WorldPacket::from_bytes(pkt.data());
        assert_eq!(reader.read_int32().unwrap(), 44);
        assert_eq!(reader.read_uint32().unwrap(), 7_500);
        assert_eq!(reader.read_uint8().unwrap(), 1);
        assert!((reader.read_float().unwrap() - 1.0).abs() < f32::EPSILON);
        assert!(!reader.read_bit().unwrap());
    }
}
