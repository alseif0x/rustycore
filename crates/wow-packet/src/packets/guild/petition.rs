// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Guild charter petition client and server packets (`PetitionPackets.cpp`, WotLK Classic 3.4.3).

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};

/// `CMSG_PETITION_SHOW_LIST` (`PetitionPackets.cpp:73-76`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PetitionShowList {
    pub petition_unit: ObjectGuid,
}

impl ClientPacket for PetitionShowList {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetitionShowList;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            petition_unit: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_PETITION_BUY` (`PetitionPackets.cpp:86-93`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetitionBuy {
    pub unit: ObjectGuid,
    pub unused_910: u32,
    pub title: String,
}

impl ClientPacket for PetitionBuy {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetitionBuy;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let title_len = pkt.read_bits(7)? as usize;
        let unit = pkt.read_packed_guid()?;
        let unused_910 = pkt.read_uint32()?;
        let title = pkt.read_string(title_len)?;
        Ok(Self {
            unit,
            unused_910,
            title,
        })
    }
}

/// `CMSG_PETITION_SHOW_SIGNATURES` (`PetitionPackets.cpp:95-98`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PetitionShowSignatures {
    pub item: ObjectGuid,
}

impl ClientPacket for PetitionShowSignatures {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetitionShowSignatures;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            item: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_OFFER_PETITION` (`PetitionPackets.cpp:159-163`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OfferPetition {
    pub item_guid: ObjectGuid,
    pub target_player: ObjectGuid,
}

impl ClientPacket for OfferPetition {
    const OPCODE: ClientOpcodes = ClientOpcodes::OfferPetition;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            item_guid: pkt.read_packed_guid()?,
            target_player: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_TURN_IN_PETITION` (`PetitionPackets.cpp:146-149`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TurnInPetition {
    pub item: ObjectGuid,
}

impl ClientPacket for TurnInPetition {
    const OPCODE: ClientOpcodes = ClientOpcodes::TurnInPetition;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            item: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_PETITION_RENAME_GUILD` (`PetitionPackets.cpp:172-180`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetitionRenameGuild {
    pub petition_guid: ObjectGuid,
    pub new_guild_name: String,
}

impl ClientPacket for PetitionRenameGuild {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetitionRenameGuild;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let petition_guid = pkt.read_packed_guid()?;
        let name_len = pkt.read_bits(7)? as usize;
        let new_guild_name = pkt.read_string(name_len)?;
        Ok(Self {
            petition_guid,
            new_guild_name,
        })
    }
}

/// `SMSG_PETITION_SHOW_LIST` (`PetitionPackets.cpp:78-84`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ServerPetitionShowList {
    pub unit: ObjectGuid,
    pub price: u32,
}

impl ServerPacket for ServerPetitionShowList {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetitionShowList;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.unit);
        pkt.write_uint32(self.price);
    }
}

/// One signer entry in `SMSG_PETITION_SHOW_SIGNATURES`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PetitionSignatureWire {
    pub signer: ObjectGuid,
    pub choice: i32,
}

/// `SMSG_PETITION_SHOW_SIGNATURES` (`PetitionPackets.cpp:100-115`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ServerPetitionShowSignatures {
    pub item: ObjectGuid,
    pub owner: ObjectGuid,
    pub owner_account_id: ObjectGuid,
    pub petition_id: i32,
    pub signatures: Vec<PetitionSignatureWire>,
}

impl ServerPacket for ServerPetitionShowSignatures {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetitionShowSignatures;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.item);
        pkt.write_packed_guid(&self.owner);
        pkt.write_packed_guid(&self.owner_account_id);
        pkt.write_int32(self.petition_id);
        pkt.write_uint32(self.signatures.len() as u32);
        for sig in &self.signatures {
            pkt.write_packed_guid(&sig.signer);
            pkt.write_int32(sig.choice);
        }
    }
}

/// `SMSG_PETITION_SIGN_RESULTS` (`PetitionPackets.cpp:123-132`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PetitionSignResults {
    pub item: ObjectGuid,
    pub player: ObjectGuid,
    pub error: u32,
}

impl ServerPacket for PetitionSignResults {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetitionSignResults;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.item);
        pkt.write_packed_guid(&self.player);
        pkt.write_bits(self.error, 4);
        pkt.flush_bits();
    }
}

/// `SMSG_PETITION_ALREADY_SIGNED` (`PetitionPackets.cpp:134-139`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PetitionAlreadySigned {
    pub signer_guid: ObjectGuid,
}

impl ServerPacket for PetitionAlreadySigned {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetitionAlreadySigned;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.signer_guid);
    }
}

/// `SMSG_TURN_IN_PETITION_RESULT` (`PetitionPackets.cpp:151-157`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TurnInPetitionResult {
    pub result: u32,
}

impl ServerPacket for TurnInPetitionResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::TurnInPetitionResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.result, 4);
        pkt.flush_bits();
    }
}

/// `SMSG_OFFER_PETITION_ERROR` (`PetitionPackets.cpp:165-170`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OfferPetitionError {
    pub player_guid: ObjectGuid,
}

impl ServerPacket for OfferPetitionError {
    const OPCODE: ServerOpcodes = ServerOpcodes::OfferPetitionError;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.player_guid);
    }
}

/// `SMSG_PETITION_RENAME_GUILD_RESPONSE` (`PetitionPackets.cpp:182-192`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PetitionRenameGuildResponse {
    pub petition_guid: ObjectGuid,
    pub new_guild_name: String,
}

impl ServerPacket for PetitionRenameGuildResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetitionRenameGuildResponse;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.petition_guid);
        pkt.write_bits(self.new_guild_name.len() as u32, 7);
        pkt.flush_bits();
        pkt.write_string(&self.new_guild_name);
    }
}

/// `SMSG_QUERY_PETITION_RESPONSE` with full `PetitionInfo` (`PetitionPackets.cpp:26-71`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueryPetitionFoundResponse {
    pub petition_id: u32,
    pub petitioner: ObjectGuid,
    pub min_signatures: i32,
    pub max_signatures: i32,
    pub title: String,
    pub body_text: String,
    pub static_type: i32,
}

impl ServerPacket for QueryPetitionFoundResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::QueryPetitionResponse;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.petition_id);
        pkt.write_bit(true);
        pkt.flush_bits();

        pkt.write_int32(self.petition_id as i32);
        pkt.write_packed_guid(&self.petitioner);
        pkt.write_int32(self.min_signatures);
        pkt.write_int32(self.max_signatures);
        pkt.write_int32(0); // DeadLine
        pkt.write_int32(0); // IssueDate
        pkt.write_int32(0); // AllowedGuildID
        pkt.write_int32(0); // AllowedClasses
        pkt.write_int32(0); // AllowedRaces
        pkt.write_int16(0); // AllowedGender
        pkt.write_int32(0); // AllowedMinLevel
        pkt.write_int32(0); // AllowedMaxLevel
        pkt.write_int32(0); // NumChoices
        pkt.write_int32(self.static_type);
        pkt.write_uint32(0); // Muid

        pkt.write_bits(self.title.len() as u32, 7);
        pkt.write_bits(self.body_text.len() as u32, 12);
        for _ in 0..10 {
            pkt.write_bits(0, 6);
        }
        pkt.flush_bits();

        pkt.write_string(&self.title);
        pkt.write_string(&self.body_text);
    }
}

/// `CMSG_GUILD_REPLACE_GUILD_MASTER` (`0x3088`, empty payload).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildReplaceGuildMaster;

impl ClientPacket for GuildReplaceGuildMaster {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildReplaceGuildMaster;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}
