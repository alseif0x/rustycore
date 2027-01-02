// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Pet packet definitions.

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::{ObjectGuid, Position};

use crate::packets::spell::CastSpellRequest;
use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};

pub const REACT_PASSIVE_LIKE_CPP: u8 = 0;
pub const REACT_DEFENSIVE_LIKE_CPP: u8 = 1;
pub const REACT_AGGRESSIVE_LIKE_CPP: u8 = 2;

pub const COMMAND_STAY_LIKE_CPP: u8 = 0;
pub const COMMAND_FOLLOW_LIKE_CPP: u8 = 1;
pub const COMMAND_ATTACK_LIKE_CPP: u8 = 2;
pub const COMMAND_ABANDON_LIKE_CPP: u8 = 3;
pub const COMMAND_MOVE_TO_LIKE_CPP: u8 = 5;

pub const PET_ACTION_FEEDBACK_NONE_LIKE_CPP: u8 = 0;
pub const PET_ACTION_FEEDBACK_DEAD_LIKE_CPP: u8 = 1;
pub const PET_ACTION_FEEDBACK_NO_TARGET_LIKE_CPP: u8 = 2;
pub const PET_ACTION_FEEDBACK_INVALID_TARGET_LIKE_CPP: u8 = 3;
pub const PET_ACTION_FEEDBACK_NO_PATH_LIKE_CPP: u8 = 4;

pub const PET_NAME_SUCCESS_LIKE_CPP: u8 = 0;
pub const PET_NAME_INVALID_LIKE_CPP: u8 = 1;
pub const PET_NAME_NO_NAME_LIKE_CPP: u8 = 2;
pub const PET_NAME_TOO_SHORT_LIKE_CPP: u8 = 3;
pub const PET_NAME_TOO_LONG_LIKE_CPP: u8 = 4;
pub const PET_NAME_MIXED_LANGUAGES_LIKE_CPP: u8 = 6;
pub const PET_NAME_PROFANE_LIKE_CPP: u8 = 7;
pub const PET_NAME_RESERVED_LIKE_CPP: u8 = 8;
pub const PET_NAME_THREE_CONSECUTIVE_LIKE_CPP: u8 = 11;
pub const PET_NAME_INVALID_SPACE_LIKE_CPP: u8 = 12;
pub const PET_NAME_CONSECUTIVE_SPACES_LIKE_CPP: u8 = 13;
pub const PET_NAME_RUSSIAN_CONSECUTIVE_SILENT_CHARACTERS_LIKE_CPP: u8 = 14;
pub const PET_NAME_RUSSIAN_SILENT_CHARACTER_AT_BEGINNING_OR_END_LIKE_CPP: u8 = 15;
pub const PET_NAME_DECLENSION_DOESNT_MATCH_BASE_NAME_LIKE_CPP: u8 = 16;

/// C++ `WorldPackets::Pet::DismissCritter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DismissCritter {
    pub critter_guid: ObjectGuid,
}

impl ClientPacket for DismissCritter {
    const OPCODE: ClientOpcodes = ClientOpcodes::DismissCritter;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            critter_guid: pkt.read_packed_guid()?,
        })
    }
}

/// C++ `WorldPackets::Pet::PetCancelAura`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetCancelAura {
    pub pet_guid: ObjectGuid,
    pub spell_id: u32,
}

impl ClientPacket for PetCancelAura {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetCancelAura;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_guid = pkt.read_packed_guid()?;
        let spell_id = pkt.read_uint32()?;
        Ok(Self { pet_guid, spell_id })
    }
}

/// Mirrors C++ `WorldPackets::Pet::PetMode`.
pub struct PetMode {
    pub pet_guid: ObjectGuid,
    pub react_state: u8,
    pub command_state: u8,
    pub flag: u8,
}

impl PetMode {
    pub fn passive_follow(pet_guid: ObjectGuid) -> Self {
        Self {
            pet_guid,
            react_state: REACT_PASSIVE_LIKE_CPP,
            command_state: COMMAND_FOLLOW_LIKE_CPP,
            flag: 0,
        }
    }
}

impl ServerPacket for PetMode {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetMode;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.pet_guid);
        pkt.write_uint16(u16::from(self.command_state) | (u16::from(self.flag) << 8));
        pkt.write_uint8(self.react_state);
    }
}

/// C++ default `WorldPackets::Pet::PetSpells` sent by `Player::RemovePet`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClearPetSpells;

impl ServerPacket for ClearPetSpells {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetSpellsMessage;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&ObjectGuid::EMPTY);
        pkt.write_uint16(0); // CreatureFamily
        pkt.write_uint16(0); // Specialization
        pkt.write_uint32(0); // TimeLimit
        pkt.write_uint16(0); // CommandState and Flag
        pkt.write_uint8(0); // ReactState
        for _ in 0..10 {
            pkt.write_int32(0); // ActionButtons
        }
        pkt.write_uint32(0); // Actions count
        pkt.write_uint32(0); // Cooldowns count
        pkt.write_uint32(0); // SpellHistory count
    }
}

/// C++ `WorldPackets::Pet::PetStableResult`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PetStableResult {
    pub result: u8,
}

impl ServerPacket for PetStableResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetStableResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.result);
    }
}

/// C++ `WorldPackets::Pet::PetActionFeedback`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetActionFeedback {
    pub spell_id: i32,
    pub response: u8,
}

impl ServerPacket for PetActionFeedback {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetActionFeedback;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.spell_id);
        pkt.write_uint8(self.response);
    }
}

/// C++ `WorldPackets::Spells::PetCastFailed` (`SMSG_PET_CAST_FAILED = 0x2C55`, `SpellPackets.cpp:526-535`).
/// Sent on `CONNECTION_TYPE_REALM` (`Opcodes.cpp:1863`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetCastFailed {
    pub cast_id: ObjectGuid,
    pub spell_id: i32,
    pub reason: i32,
    pub failed_arg1: i32,
    pub failed_arg2: i32,
}

impl ServerPacket for PetCastFailed {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetCastFailed;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.cast_id);
        pkt.write_int32(self.spell_id);
        pkt.write_int32(self.reason);
        pkt.write_int32(self.failed_arg1);
        pkt.write_int32(self.failed_arg2);
    }
}

/// `CMSG_PET_ACTION` (`0x348B`, `PetPackets.cpp:123-131`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PetAction {
    pub pet_guid: ObjectGuid,
    pub action: u32,
    pub target_guid: ObjectGuid,
    pub action_position: Position,
}

impl ClientPacket for PetAction {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetAction;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_guid = pkt.read_packed_guid()?;
        let action = pkt.read_uint32()?;
        let target_guid = pkt.read_packed_guid()?;
        let x = pkt.read_float()?;
        let y = pkt.read_float()?;
        let z = pkt.read_float()?;
        Ok(Self {
            pet_guid,
            action,
            target_guid,
            action_position: Position::new(x, y, z, 0.0),
        })
    }
}

/// `CMSG_PET_STOP_ATTACK` (`0x348C`, `PetPackets.cpp:133-136`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetStopAttack {
    pub pet_guid: ObjectGuid,
}

impl ClientPacket for PetStopAttack {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetStopAttack;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            pet_guid: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_PET_SET_ACTION` (`0x348A`, `PetPackets.cpp:138-144`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetSetAction {
    pub pet_guid: ObjectGuid,
    pub index: u32,
    pub action: u32,
}

impl ClientPacket for PetSetAction {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetSetAction;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_guid = pkt.read_packed_guid()?;
        let index = pkt.read_uint32()?;
        let action = pkt.read_uint32()?;
        Ok(Self {
            pet_guid,
            index,
            action,
        })
    }
}

/// `CMSG_PET_ABANDON` (`0x348D`, `PetPackets.cpp:146-149`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetAbandon {
    pub pet: ObjectGuid,
}

impl ClientPacket for PetAbandon {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetAbandon;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            pet: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_PET_SPELL_AUTOCAST` (`0x348F`, `PetPackets.cpp:151-156`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetSpellAutocast {
    pub pet_guid: ObjectGuid,
    pub spell_id: u32,
    pub autocast_enabled: bool,
}

impl ClientPacket for PetSpellAutocast {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetSpellAutocast;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_guid = pkt.read_packed_guid()?;
        let spell_id = pkt.read_uint32()?;
        let autocast_enabled = pkt.read_bit()?;
        Ok(Self {
            pet_guid,
            spell_id,
            autocast_enabled,
        })
    }
}

/// `CMSG_PET_RENAME` (`0x3686`, `PetPackets.cpp:102-121`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetRename {
    pub pet_guid: ObjectGuid,
    pub pet_number: i32,
    pub new_name: String,
    pub declined_names: Option<[String; 5]>,
}

impl ClientPacket for PetRename {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetRename;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_guid = pkt.read_packed_guid()?;
        let pet_number = pkt.read_int32()?;
        let name_len = pkt.read_bits(8)? as usize;
        let has_declined = pkt.read_bit()?;
        let declined_names = if has_declined {
            let mut lens = [0usize; 5];
            for l in &mut lens {
                *l = pkt.read_bits(7)? as usize;
            }
            pkt.reset_bits();
            let mut names: [String; 5] = Default::default();
            for i in 0..5 {
                names[i] = pkt.read_string(lens[i])?;
            }
            Some(names)
        } else {
            pkt.reset_bits();
            None
        };
        let new_name = pkt.read_string(name_len)?;
        Ok(Self {
            pet_guid,
            pet_number,
            new_name,
            declined_names,
        })
    }
}

/// `CMSG_REQUEST_PET_INFO` (`0x3490`, empty payload).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RequestPetInfo;

impl ClientPacket for RequestPetInfo {
    const OPCODE: ClientOpcodes = ClientOpcodes::RequestPetInfo;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// `CMSG_PET_CAST_SPELL` (`0x329B`, `SpellPackets.cpp:266-270`).
pub struct PetCastSpell {
    pub pet_guid: ObjectGuid,
    pub cast: CastSpellRequest,
}

impl ClientPacket for PetCastSpell {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetCastSpell;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_guid = pkt.read_packed_guid()?;
        let cast = CastSpellRequest::read(pkt)?;
        Ok(Self { pet_guid, cast })
    }
}

/// `SMSG_PET_SPELLS_MESSAGE` (`PetPackets.cpp:20-54`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PetSpellsMessage {
    pub pet_guid: ObjectGuid,
    pub creature_family: u16,
    pub specialization: u16,
    pub time_limit: u32,
    pub command_state: u8,
    pub flag: u8,
    pub react_state: u8,
    pub action_buttons: [u32; 10],
    pub actions: Vec<u32>,
}

impl ServerPacket for PetSpellsMessage {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetSpellsMessage;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.pet_guid);
        pkt.write_uint16(self.creature_family);
        pkt.write_uint16(self.specialization);
        pkt.write_uint32(self.time_limit);
        pkt.write_uint16(u16::from(self.command_state));
        pkt.write_uint8(self.react_state);
        for btn in &self.action_buttons {
            pkt.write_uint32(*btn);
        }
        pkt.write_uint32(self.actions.len() as u32);
        pkt.write_uint32(0); // Cooldowns
        pkt.write_uint32(0); // SpellHistory
        for act in &self.actions {
            pkt.write_uint32(*act);
        }
    }
}

/// `SMSG_PET_NAME_INVALID` (`0x26C4`, `PetPackets.cpp:79-100`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetNameInvalid {
    pub result: u8,
    pub pet_guid: ObjectGuid,
    pub pet_number: i32,
    pub new_name: String,
}

impl ServerPacket for PetNameInvalid {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetNameInvalid;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.result);
        pkt.write_packed_guid(&self.pet_guid);
        pkt.write_int32(self.pet_number);
        pkt.write_uint8(self.new_name.len().min(usize::from(u8::MAX)) as u8);
        pkt.write_bit(false); // DeclinedNames absent
        pkt.flush_bits();
        pkt.write_string(&self.new_name);
    }
}

/// `SMSG_PET_ACTION_SOUND` (`0x26A0`, `PetPackets.cpp:184-190`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetActionSound {
    pub unit_guid: ObjectGuid,
    pub action: i32,
}

impl ServerPacket for PetActionSound {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetActionSound;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.unit_guid);
        pkt.write_int32(self.action);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_core::guid::HighGuid;

    #[test]
    fn dismiss_critter_reads_cpp_packed_guid() {
        let critter_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 571, 0, 88, 1);
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&critter_guid);
        pkt.reset_read();

        let parsed = DismissCritter::read(&mut pkt).unwrap();
        assert_eq!(parsed.critter_guid, critter_guid);
        assert!(pkt.is_empty());
    }

    #[test]
    fn pet_cancel_aura_reads_cpp_pet_guid_then_spell_id() {
        let pet_guid = ObjectGuid::create_player(1, 42);
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&pet_guid);
        pkt.write_uint32(12_345);
        pkt.reset_read();

        let parsed = PetCancelAura::read(&mut pkt).unwrap();
        assert_eq!(parsed.pet_guid, pet_guid);
        assert_eq!(parsed.spell_id, 12_345);
        assert!(pkt.is_empty());
    }

    #[test]
    fn pet_mode_matches_cpp_opcode_and_tail() {
        let guid = ObjectGuid::create_player(1, 42);
        let pkt = PetMode::passive_follow(guid);
        let bytes = pkt.to_bytes();

        assert_eq!(u16::from_le_bytes([bytes[0], bytes[1]]), 0x2588);
        assert!(bytes.len() > 5);
        assert_eq!(
            &bytes[bytes.len() - 3..bytes.len() - 1],
            &1u16.to_le_bytes()
        );
        assert_eq!(bytes[bytes.len() - 1], REACT_PASSIVE_LIKE_CPP);
    }

    #[test]
    fn clear_pet_spells_matches_cpp_default_opcode_and_payload() {
        let bytes = ClearPetSpells.to_bytes();

        assert_eq!(ClearPetSpells::OPCODE as u16, 0x2c22);
        assert_eq!(&bytes[..2], &0x2c22u16.to_le_bytes());
        assert_eq!(bytes.len(), 67);
        assert_eq!(&bytes[2..], &[0; 65]);
    }

    #[test]
    fn pet_stable_result_matches_cpp_shape() {
        let bytes = PetStableResult { result: 2 }.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::PetStableResult as u16
        );
        assert_eq!(bytes.len(), 2 + 1);

        let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(pkt.read_uint8().unwrap(), 2);
    }

    #[test]
    fn pet_action_feedback_matches_cpp_payload_order() {
        let bytes = PetActionFeedback {
            spell_id: 0,
            response: PET_ACTION_FEEDBACK_DEAD_LIKE_CPP,
        }
        .to_bytes();

        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::PetActionFeedback as u16
        );
        assert_eq!(bytes.len(), 2 + 4 + 1);
        let mut pkt = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(pkt.read_int32().unwrap(), 0);
        assert_eq!(pkt.read_uint8().unwrap(), PET_ACTION_FEEDBACK_DEAD_LIKE_CPP);
        assert!(pkt.is_empty());
    }

    #[test]
    fn pet_action_set_action_autocast_and_rename_decode_cpp_wire_layout() {
        let pet_guid = ObjectGuid::create_world_object(HighGuid::Pet, 0, 1, 0, 0, 42, 7);
        let target_guid = ObjectGuid::create_world_object(HighGuid::Creature, 0, 1, 0, 0, 99, 2);

        let mut act_pkt = WorldPacket::new_empty();
        act_pkt.write_packed_guid(&pet_guid);
        act_pkt.write_uint32(0x0700_0002); // ACT_COMMAND | COMMAND_ATTACK
        act_pkt.write_packed_guid(&target_guid);
        act_pkt.write_float(1.0);
        act_pkt.write_float(2.0);
        act_pkt.write_float(3.0);
        act_pkt.reset_read();
        let act = PetAction::read(&mut act_pkt).unwrap();
        assert_eq!(act.pet_guid, pet_guid);
        assert_eq!(act.action, 0x0700_0002);
        assert_eq!(act.target_guid, target_guid);
        assert_eq!(act.action_position, Position::new(1.0, 2.0, 3.0, 0.0));

        let mut auto_pkt = WorldPacket::new_empty();
        auto_pkt.write_packed_guid(&pet_guid);
        auto_pkt.write_uint32(17253);
        auto_pkt.write_bit(true);
        auto_pkt.flush_bits();
        auto_pkt.reset_read();
        let ac = PetSpellAutocast::read(&mut auto_pkt).unwrap();
        assert_eq!(ac.pet_guid, pet_guid);
        assert_eq!(ac.spell_id, 17253);
        assert!(ac.autocast_enabled);

        let mut ren_pkt = WorldPacket::new_empty();
        ren_pkt.write_packed_guid(&pet_guid);
        ren_pkt.write_int32(55);
        ren_pkt.write_bits(6, 8);
        ren_pkt.write_bit(false);
        ren_pkt.flush_bits();
        ren_pkt.write_string("Fenrir");
        ren_pkt.reset_read();
        let ren = PetRename::read(&mut ren_pkt).unwrap();
        assert_eq!(ren.pet_guid, pet_guid);
        assert_eq!(ren.pet_number, 55);
        assert_eq!(ren.new_name, "Fenrir");
        assert!(ren.declined_names.is_none());

        let invalid = PetNameInvalid {
            result: PET_NAME_TOO_SHORT_LIKE_CPP,
            pet_guid,
            pet_number: 55,
            new_name: "A".into(),
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([invalid[0], invalid[1]]),
            ServerOpcodes::PetNameInvalid as u16
        );

        let cast_id = ObjectGuid::create_world_object(HighGuid::Cast, 0, 1, 0, 0, 17253, 9);
        let failed = PetCastFailed {
            cast_id,
            spell_id: 17253,
            reason: 91,
            failed_arg1: -1,
            failed_arg2: -1,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([failed[0], failed[1]]),
            ServerOpcodes::PetCastFailed as u16
        );
        let mut failed_pkt = WorldPacket::from_bytes(&failed[2..]);
        assert_eq!(failed_pkt.read_packed_guid().unwrap(), cast_id);
        assert_eq!(failed_pkt.read_int32().unwrap(), 17253);
        assert_eq!(failed_pkt.read_int32().unwrap(), 91);
        assert_eq!(failed_pkt.read_int32().unwrap(), -1);
        assert_eq!(failed_pkt.read_int32().unwrap(), -1);
        assert!(failed_pkt.is_empty());
    }
}
