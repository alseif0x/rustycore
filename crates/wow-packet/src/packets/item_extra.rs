// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `ItemPackets.{h,cpp}`, `SpellPackets.{h,cpp}`, and `TalentPackets.{h,cpp}`
//! wire codecs for Wave P2.6a (`SplitItem`, `SocketGems`, `SocketGemsSuccess`,
//! `ReadItem`, `ReadItemResultOk`, `ReadItemResultFailed`, `RemoveNewItem`,
//! `WrapItem`, `UseCritterItem`, `UnlearnSkill`, `RemoveGlyph`,
//! `LearnPreviewTalents`, #48).

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::packets::item::InvUpdate;
use crate::packets::misc::TalentInfoLikeCpp;
use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};

/// `CMSG_SPLIT_ITEM` (`0x399C`, `ItemPackets.cpp:183-191`).
#[derive(Debug, Clone)]
pub struct SplitItem {
    pub inv: InvUpdate,
    pub from_pack_slot: u8,
    pub from_slot: u8,
    pub to_pack_slot: u8,
    pub to_slot: u8,
    pub quantity: i32,
}

impl ClientPacket for SplitItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::SplitItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let inv = InvUpdate::read(pkt)?;
        let from_pack_slot = pkt.read_uint8()?;
        let from_slot = pkt.read_uint8()?;
        let to_pack_slot = pkt.read_uint8()?;
        let to_slot = pkt.read_uint8()?;
        let quantity = pkt.read_int32()?;
        Ok(Self {
            inv,
            from_pack_slot,
            from_slot,
            to_pack_slot,
            to_slot,
            quantity,
        })
    }
}

/// `CMSG_READ_ITEM` (`0x32C7`, `ItemPackets.cpp:276-280`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadItem {
    pub pack_slot: u8,
    pub slot: u8,
}

impl ClientPacket for ReadItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::ReadItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pack_slot = pkt.read_uint8()?;
        let slot = pkt.read_uint8()?;
        Ok(Self { pack_slot, slot })
    }
}

/// `SMSG_READ_ITEM_RESULT_OK` (`0x27A1`, `ItemPackets.cpp:293-298`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadItemResultOk {
    pub item: ObjectGuid,
}

impl ServerPacket for ReadItemResultOk {
    const OPCODE: ServerOpcodes = ServerOpcodes::ReadItemResultOk;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.item);
    }
}

/// `SMSG_READ_ITEM_RESULT_FAILED` (`0x27A9`, `ItemPackets.cpp:282-291`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadItemResultFailed {
    pub item: ObjectGuid,
    pub delay: u32,
    pub subcode: u8,
}

impl ServerPacket for ReadItemResultFailed {
    const OPCODE: ServerOpcodes = ServerOpcodes::ReadItemResultFailed;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.item);
        pkt.write_uint32(self.delay);
        pkt.write_bits(u32::from(self.subcode), 2);
        pkt.flush_bits();
    }
}

/// `CMSG_WRAP_ITEM` (`0x3994`, `ItemPackets.cpp:300-303`).
#[derive(Debug, Clone)]
pub struct WrapItem {
    pub inv: InvUpdate,
}

impl ClientPacket for WrapItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::WrapItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            inv: InvUpdate::read(pkt)?,
        })
    }
}

/// `CMSG_USE_CRITTER_ITEM` (`0x3241`, `ItemPackets.cpp:341-344`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UseCritterItem {
    pub item_guid: ObjectGuid,
}

impl ClientPacket for UseCritterItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::UseCritterItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            item_guid: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_SOCKET_GEMS` (`0x34EB`, `ItemPackets.cpp:346-351`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SocketGems {
    pub item_guid: ObjectGuid,
    pub gem_items: [ObjectGuid; 3],
}

impl ClientPacket for SocketGems {
    const OPCODE: ClientOpcodes = ClientOpcodes::SocketGems;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let item_guid = pkt.read_packed_guid()?;
        let gem0 = pkt.read_packed_guid()?;
        let gem1 = pkt.read_packed_guid()?;
        let gem2 = pkt.read_packed_guid()?;
        Ok(Self {
            item_guid,
            gem_items: [gem0, gem1, gem2],
        })
    }
}

/// `SMSG_SOCKET_GEMS_SUCCESS` (`0x2727`, `ItemPackets.cpp:353-358`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SocketGemsSuccess {
    pub item: ObjectGuid,
}

impl ServerPacket for SocketGemsSuccess {
    const OPCODE: ServerOpcodes = ServerOpcodes::SocketGemsSuccess;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.item);
    }
}

/// `CMSG_REMOVE_NEW_ITEM` (`0x32DF`, `ItemPackets.cpp:360-363`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoveNewItem {
    pub item_guid: ObjectGuid,
}

impl ClientPacket for RemoveNewItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::RemoveNewItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            item_guid: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_UNLEARN_SKILL` (`0x34E5`, `SpellPackets.cpp:868-871`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnlearnSkill {
    pub skill_line: u32,
}

impl ClientPacket for UnlearnSkill {
    const OPCODE: ClientOpcodes = ClientOpcodes::UnlearnSkill;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            skill_line: pkt.read_uint32()?,
        })
    }
}

/// `CMSG_REMOVE_GLYPH` (`0x3300`, `TalentPackets.cpp:163-166`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoveGlyph {
    pub glyph_slot: u8,
}

impl ClientPacket for RemoveGlyph {
    const OPCODE: ClientOpcodes = ClientOpcodes::RemoveGlyph;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            glyph_slot: pkt.read_uint8()?,
        })
    }
}

/// `CMSG_LEARN_PREVIEW_TALENTS` (`0x3553`, `TalentPackets.cpp:94-99`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LearnPreviewTalents {
    pub talents: Vec<TalentInfoLikeCpp>,
}

impl ClientPacket for LearnPreviewTalents {
    const OPCODE: ClientOpcodes = ClientOpcodes::LearnPreviewTalents;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let count = pkt.read_uint32()? as usize;
        if count > 60 {
            return Err(PacketError::InvalidArrayCapacity {
                requested: count,
                max: 60,
            });
        }
        let mut talents = Vec::with_capacity(count);
        for _ in 0..count {
            let talent_id = pkt.read_uint32()?;
            let rank = pkt.read_uint8()?;
            talents.push(TalentInfoLikeCpp { talent_id, rank });
        }
        Ok(Self { talents })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_extra_and_talent_packets_match_cpp_wire_layout() {
        let item_guid = ObjectGuid::create_player(0, 77);
        let gem0 = ObjectGuid::create_player(0, 88);

        let mut sp = WorldPacket::new_empty();
        sp.write_bits(0, 2); // InvUpdate empty
        sp.flush_bits();
        sp.write_uint8(255);
        sp.write_uint8(23);
        sp.write_uint8(255);
        sp.write_uint8(24);
        sp.write_int32(5);
        sp.reset_read();
        let split = SplitItem::read(&mut sp).unwrap();
        assert_eq!(split.from_slot, 23);
        assert_eq!(split.to_slot, 24);
        assert_eq!(split.quantity, 5);

        let mut sg = WorldPacket::new_empty();
        sg.write_packed_guid(&item_guid);
        sg.write_packed_guid(&gem0);
        sg.write_packed_guid(&ObjectGuid::EMPTY);
        sg.write_packed_guid(&ObjectGuid::EMPTY);
        sg.reset_read();
        let sock = SocketGems::read(&mut sg).unwrap();
        assert_eq!(sock.item_guid, item_guid);
        assert_eq!(sock.gem_items[0], gem0);

        let ok_bytes = ReadItemResultOk { item: item_guid }.to_bytes();
        assert_eq!(
            u16::from_le_bytes([ok_bytes[0], ok_bytes[1]]),
            ServerOpcodes::ReadItemResultOk as u16
        );

        let mut lt = WorldPacket::new_empty();
        lt.write_uint32(2);
        lt.write_uint32(1001);
        lt.write_uint8(1);
        lt.write_uint32(1002);
        lt.write_uint8(2);
        lt.reset_read();
        let preview = LearnPreviewTalents::read(&mut lt).unwrap();
        assert_eq!(preview.talents.len(), 2);
        assert_eq!(preview.talents[1].talent_id, 1002);
        assert_eq!(preview.talents[1].rank, 2);

        let mut rg = WorldPacket::new_empty();
        rg.write_uint8(3);
        rg.reset_read();
        assert_eq!(RemoveGlyph::read(&mut rg).unwrap().glyph_slot, 3);

        let mut us = WorldPacket::new_empty();
        us.write_uint32(171);
        us.reset_read();
        assert_eq!(UnlearnSkill::read(&mut us).unwrap().skill_line, 171);
    }
}
