// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Classic 3.4.3 channel & spell-delay packets:
//! - `SMSG_SPELL_CHANNEL_START` (`SpellPackets.cpp:826-843`)
//! - `SMSG_SPELL_CHANNEL_UPDATE` (`SpellPackets.cpp:845-850`)
//! - `SMSG_SPELL_DELAYED` (`SpellPackets.cpp:974-980`)

use super::{
    ObjectGuid, ServerOpcodes, ServerPacket, SpellCastVisual, SpellHealPrediction, WorldPacket,
};

/// C++ `WorldPackets::Spells::SpellChannelStartInterruptImmunities` (`SpellPackets.h:787`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpellChannelStartInterruptImmunities {
    pub school_immunities: i32,
    pub immunities: i32,
}

/// C++ `WorldPackets::Spells::SpellTargetedHealPrediction` (`SpellPackets.h:793`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpellTargetedHealPrediction {
    pub target_guid: ObjectGuid,
    pub predict: SpellHealPrediction,
}

/// C++ `WorldPackets::Spells::SpellChannelStart` (`SpellPackets.h:799`, `SpellPackets.cpp:826`).
#[derive(Debug, Clone)]
pub struct SpellChannelStartPkt {
    pub caster_guid: ObjectGuid,
    pub spell_id: i32,
    pub visual: SpellCastVisual,
    pub channel_duration_ms: u32,
    pub interrupt_immunities: Option<SpellChannelStartInterruptImmunities>,
    pub heal_prediction: Option<SpellTargetedHealPrediction>,
}

impl ServerPacket for SpellChannelStartPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellChannelStart;

    fn write(&self, packet: &mut WorldPacket) {
        packet.write_packed_guid(&self.caster_guid);
        packet.write_int32(self.spell_id);
        self.visual.write(packet);
        packet.write_uint32(self.channel_duration_ms);
        packet.write_bit(self.interrupt_immunities.is_some());
        packet.write_bit(self.heal_prediction.is_some());
        packet.flush_bits();

        if let Some(immunities) = self.interrupt_immunities {
            packet.write_int32(immunities.school_immunities);
            packet.write_int32(immunities.immunities);
        }

        if let Some(heal_prediction) = self.heal_prediction {
            packet.write_packed_guid(&heal_prediction.target_guid);
            packet.write_uint32(heal_prediction.predict.points);
            packet.write_uint8(heal_prediction.predict.prediction_type);
            packet.write_packed_guid(&heal_prediction.predict.beacon_guid);
        }
    }
}

/// C++ `WorldPackets::Spells::SpellChannelUpdate` (`SpellPackets.h:814`, `SpellPackets.cpp:845`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellChannelUpdatePkt {
    pub caster_guid: ObjectGuid,
    pub time_remaining_ms: i32,
}

impl ServerPacket for SpellChannelUpdatePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellChannelUpdate;

    fn write(&self, packet: &mut WorldPacket) {
        packet.write_packed_guid(&self.caster_guid);
        packet.write_int32(self.time_remaining_ms);
    }
}

/// C++ `WorldPackets::Spells::SpellDelayed` (`SpellPackets.h:977`, `SpellPackets.cpp:974`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellDelayedPkt {
    pub caster: ObjectGuid,
    pub actual_delay_ms: u32,
}

impl ServerPacket for SpellDelayedPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::SpellDelayed;

    fn write(&self, packet: &mut WorldPacket) {
        packet.write_packed_guid(&self.caster);
        packet.write_uint32(self.actual_delay_ms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_start_update_and_delayed_match_cpp_343_wire_layout() {
        let start = SpellChannelStartPkt {
            caster_guid: ObjectGuid::EMPTY,
            spell_id: 15407,
            visual: SpellCastVisual {
                spell_visual_id: 99,
                script_visual_id: 0,
            },
            channel_duration_ms: 3000,
            interrupt_immunities: None,
            heal_prediction: None,
        }
        .to_bytes();
        assert_eq!(
            &start[..2],
            &(ServerOpcodes::SpellChannelStart as u16).to_le_bytes()
        );
        // Empty PackedGuid (2 bytes) + spell_id (4) + visual (4) + duration (4) + 1 flushed bit-byte (0)
        assert_eq!(start.len(), 2 + 2 + 4 + 4 + 4 + 1);
        assert_eq!(&start[4..8], &15407_i32.to_le_bytes());
        assert_eq!(&start[8..12], &99_u32.to_le_bytes());
        assert_eq!(&start[12..16], &3000_u32.to_le_bytes());
        assert_eq!(start[16], 0x00);

        let start_with_optionals = SpellChannelStartPkt {
            caster_guid: ObjectGuid::EMPTY,
            spell_id: 47540,
            visual: SpellCastVisual::default(),
            channel_duration_ms: 2000,
            interrupt_immunities: Some(SpellChannelStartInterruptImmunities {
                school_immunities: 0x02,
                immunities: 0x04,
            }),
            heal_prediction: Some(SpellTargetedHealPrediction {
                target_guid: ObjectGuid::EMPTY,
                predict: SpellHealPrediction {
                    beacon_guid: ObjectGuid::EMPTY,
                    points: 500,
                    prediction_type: 1,
                },
            }),
        }
        .to_bytes();
        // Bit 0 (MSB = 0x80) = InterruptImmunities, Bit 1 (0x40) = HealPrediction -> 0xC0
        assert_eq!(start_with_optionals[16], 0xC0);
        assert_eq!(&start_with_optionals[17..21], &2_i32.to_le_bytes());
        assert_eq!(&start_with_optionals[21..25], &4_i32.to_le_bytes());

        let update = SpellChannelUpdatePkt {
            caster_guid: ObjectGuid::EMPTY,
            time_remaining_ms: 1500,
        }
        .to_bytes();
        assert_eq!(
            &update[..2],
            &(ServerOpcodes::SpellChannelUpdate as u16).to_le_bytes()
        );
        assert_eq!(update.len(), 2 + 2 + 4);
        assert_eq!(&update[4..8], &1500_i32.to_le_bytes());

        let delayed = SpellDelayedPkt {
            caster: ObjectGuid::EMPTY,
            actual_delay_ms: 500,
        }
        .to_bytes();
        assert_eq!(
            &delayed[..2],
            &(ServerOpcodes::SpellDelayed as u16).to_le_bytes()
        );
        assert_eq!(delayed.len(), 2 + 2 + 4);
        assert_eq!(&delayed[4..8], &500_u32.to_le_bytes());
    }
}
