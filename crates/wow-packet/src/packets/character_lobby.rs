// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Character lobby & account service packets (`CharacterPackets.cpp:419-505`, Part-2 Wave P2.6b / #48):
//! - `CMSG_GENERATE_RANDOM_CHARACTER_NAME` (`0x35E8`) / `SMSG_GENERATE_RANDOM_CHARACTER_NAME_RESULT` (`0x2585`)
//! - `CMSG_REORDER_CHARACTERS` (`0x35EA`)
//! - `CMSG_ENUM_CHARACTERS_DELETED_BY_CLIENT` (`0x36E5`) / `SMSG_ENUM_CHARACTERS_RESULT` (`IsDeletedCharacters = true`)
//! - `CMSG_UNDELETE_CHARACTER` (`0x36E6`) / `SMSG_UNDELETE_CHARACTER_RESPONSE` (`0x27CD`)
//! - `CMSG_CHAR_RACE_OR_FACTION_CHANGE` (`0x3692`) / `SMSG_CHAR_FACTION_CHANGE_RESULT` (`0x27AC`)

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::packets::character::ChrCustomizationChoice;
use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};

/// C++ `CharacterUndeleteResult` (`SharedDefines.h:6251-6259`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum CharacterUndeleteResult {
    Ok = 0,
    Cooldown = 1,
    CharCreate = 2,
    Disabled = 3,
    NameTakenByThisAccount = 4,
    Unknown = 5,
}

/// `CMSG_GENERATE_RANDOM_CHARACTER_NAME` (`0x35E8`, `CharacterPackets.cpp:460-464`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerateRandomCharacterName {
    pub race: u8,
    pub sex: u8,
}

impl ClientPacket for GenerateRandomCharacterName {
    const OPCODE: ClientOpcodes = ClientOpcodes::GenerateRandomCharacterName;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let race = pkt.read_uint8()?;
        let sex = pkt.read_uint8()?;
        Ok(Self { race, sex })
    }
}

/// `SMSG_GENERATE_RANDOM_CHARACTER_NAME_RESULT` (`0x2585`, `CharacterPackets.cpp:466-475`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerateRandomCharacterNameResult {
    pub success: bool,
    pub name: String,
}

impl ServerPacket for GenerateRandomCharacterNameResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::GenerateRandomCharacterNameResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.success);
        pkt.write_bits(self.name.len() as u32, 6);
        pkt.flush_bits();
        pkt.write_string(&self.name);
    }
}

/// Single character slot reorder entry (`ReorderCharacters::ReorderInfo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReorderCharacterInfo {
    pub player_guid: ObjectGuid,
    pub new_position: u8,
}

/// `CMSG_REORDER_CHARACTERS` (`0x35EA`, `CharacterPackets.cpp:481-489`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReorderCharacters {
    pub entries: Vec<ReorderCharacterInfo>,
}

impl ClientPacket for ReorderCharacters {
    const OPCODE: ClientOpcodes = ClientOpcodes::ReorderCharacters;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let count = pkt.read_bits(9)? as usize;
        let entries = pkt.read_vec_bounded(count, 200, 3, |p| {
            let player_guid = p.read_packed_guid()?;
            let new_position = p.read_uint8()?;
            Ok(ReorderCharacterInfo {
                player_guid,
                new_position,
            })
        })?;
        Ok(Self { entries })
    }
}

/// `CMSG_ENUM_CHARACTERS_DELETED_BY_CLIENT` (`0x36E5`, empty body).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EnumCharactersDeletedByClient;

impl ClientPacket for EnumCharactersDeletedByClient {
    const OPCODE: ClientOpcodes = ClientOpcodes::EnumCharactersDeletedByClient;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// Empty `SMSG_ENUM_CHARACTERS_RESULT` (`0x2583`) with `IsDeletedCharacters = true`
/// (`CharacterPackets.cpp:EnumCharactersResult::Write`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnumDeletedCharactersEmptyResult {
    pub success: bool,
}

impl ServerPacket for EnumDeletedCharactersEmptyResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::EnumCharactersResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.success);
        pkt.write_bit(true); // IsDeletedCharacters
        pkt.write_bit(false); // IsNewPlayerRestrictionSkipped
        pkt.write_bit(false); // IsNewPlayerRestricted
        pkt.write_bit(false); // IsNewPlayer
        pkt.write_bit(false); // IsTrialAccountRestricted
        pkt.write_bit(false); // HasDisabledClassesMask
        pkt.flush_bits();

        pkt.write_int32(0); // Characters.size()
        pkt.write_int32(0); // MaxCharacterLevel
        pkt.write_int32(0); // RaceUnlockData.size()
        pkt.write_int32(0); // UnlockedConditionalAppearances.size()
        pkt.write_int32(0); // RaceLimitDisables.size()
    }
}

/// `CMSG_UNDELETE_CHARACTER` (`0x36E6`, `CharacterPackets.cpp:491-496`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndeleteCharacter {
    pub client_token: i32,
    pub character_guid: ObjectGuid,
}

impl ClientPacket for UndeleteCharacter {
    const OPCODE: ClientOpcodes = ClientOpcodes::UndeleteCharacter;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let client_token = pkt.read_int32()?;
        let character_guid = pkt.read_packed_guid()?;
        Ok(Self {
            client_token,
            character_guid,
        })
    }
}

/// `SMSG_UNDELETE_CHARACTER_RESPONSE` (`0x27CD`, `CharacterPackets.cpp:498-505`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UndeleteCharacterResponse {
    pub client_token: i32,
    pub result: CharacterUndeleteResult,
    pub character_guid: ObjectGuid,
}

impl ServerPacket for UndeleteCharacterResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::UndeleteCharacterResponse;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.client_token);
        pkt.write_uint32(self.result as u32);
        pkt.write_packed_guid(&self.character_guid);
    }
}

/// `CMSG_CHAR_RACE_OR_FACTION_CHANGE` (`0x3692`, `CharacterPackets.cpp:419-437`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharRaceOrFactionChange {
    pub faction_change: bool,
    pub guid: ObjectGuid,
    pub sex_id: u8,
    pub race_id: u8,
    pub initial_race_id: u8,
    pub name: String,
    pub customizations: Vec<ChrCustomizationChoice>,
}

impl ClientPacket for CharRaceOrFactionChange {
    const OPCODE: ClientOpcodes = ClientOpcodes::CharRaceOrFactionChange;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let faction_change = pkt.read_bit()?;
        let name_len = pkt.read_bits(6)? as usize;
        let guid = pkt.read_packed_guid()?;
        let sex_id = pkt.read_uint8()?;
        let race_id = pkt.read_uint8()?;
        let initial_race_id = pkt.read_uint8()?;
        let cust_count = pkt.read_uint32()? as usize;
        if cust_count > crate::packets::character::MAX_CHR_CUSTOMIZATIONS_LIKE_CPP {
            return Err(PacketError::InvalidArrayCapacity {
                requested: cust_count,
                max: crate::packets::character::MAX_CHR_CUSTOMIZATIONS_LIKE_CPP,
            });
        }
        let name = pkt.read_string(name_len)?;
        let mut customizations = pkt.read_vec_bounded(
            cust_count,
            crate::packets::character::MAX_CHR_CUSTOMIZATIONS_LIKE_CPP,
            8,
            |p| {
                Ok(ChrCustomizationChoice {
                    option_id: p.read_int32()?,
                    choice_id: p.read_int32()?,
                })
            },
        )?;
        customizations.sort_by_key(|c| c.option_id);
        Ok(Self {
            faction_change,
            guid,
            sex_id,
            race_id,
            initial_race_id,
            name,
            customizations,
        })
    }
}

/// Display payload for `SMSG_CHAR_FACTION_CHANGE_RESULT` (`CharacterPackets.h:CharFactionChangeDisplayInfo`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharFactionChangeDisplayInfo {
    pub name: String,
    pub sex_id: u8,
    pub race_id: u8,
    pub customizations: Vec<ChrCustomizationChoice>,
}

/// `SMSG_CHAR_FACTION_CHANGE_RESULT` (`0x27AC`, `CharacterPackets.cpp:439-458`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharFactionChangeResult {
    pub result: u8,
    pub guid: ObjectGuid,
    pub display: Option<CharFactionChangeDisplayInfo>,
}

impl ServerPacket for CharFactionChangeResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::CharFactionChangeResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.result);
        pkt.write_packed_guid(&self.guid);
        pkt.write_bit(self.display.is_some());
        pkt.flush_bits();

        if let Some(display) = &self.display {
            pkt.write_bits(display.name.len() as u32, 6);
            pkt.flush_bits();
            pkt.write_uint8(display.sex_id);
            pkt.write_uint8(display.race_id);
            pkt.write_uint32(display.customizations.len() as u32);
            pkt.write_string(&display.name);
            for customization in &display.customizations {
                pkt.write_int32(customization.option_id);
                pkt.write_int32(customization.choice_id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_lobby_packets_match_cpp_wire_layout() {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_uint8(1);
        pkt.write_uint8(0);
        pkt.reset_read();
        let req = GenerateRandomCharacterName::read(&mut pkt).unwrap();
        assert_eq!(req, GenerateRandomCharacterName { race: 1, sex: 0 });

        let res_bytes = GenerateRandomCharacterNameResult {
            success: true,
            name: "Arthas".to_string(),
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([res_bytes[0], res_bytes[1]]),
            ServerOpcodes::GenerateRandomCharacterNameResult as u16
        );
        let mut res_pkt = WorldPacket::from_bytes(&res_bytes[2..]);
        assert!(res_pkt.read_bit().unwrap());
        let len = res_pkt.read_bits(6).unwrap() as usize;
        assert_eq!(res_pkt.read_string(len).unwrap(), "Arthas");

        let guid = ObjectGuid::create_player(1, 42);
        let mut reorder = WorldPacket::new_empty();
        reorder.write_bits(1, 9);
        reorder.flush_bits();
        reorder.write_packed_guid(&guid);
        reorder.write_uint8(3);
        reorder.reset_read();
        let decoded_reorder = ReorderCharacters::read(&mut reorder).unwrap();
        assert_eq!(
            decoded_reorder.entries,
            vec![ReorderCharacterInfo {
                player_guid: guid,
                new_position: 3
            }]
        );

        let mut undel = WorldPacket::new_empty();
        undel.write_int32(77);
        undel.write_packed_guid(&guid);
        undel.reset_read();
        let decoded_undel = UndeleteCharacter::read(&mut undel).unwrap();
        assert_eq!(decoded_undel.client_token, 77);
        assert_eq!(decoded_undel.character_guid, guid);

        let undel_bytes = UndeleteCharacterResponse {
            client_token: 77,
            result: CharacterUndeleteResult::Disabled,
            character_guid: guid,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([undel_bytes[0], undel_bytes[1]]),
            ServerOpcodes::UndeleteCharacterResponse as u16
        );
        let mut undel_res = WorldPacket::from_bytes(&undel_bytes[2..]);
        assert_eq!(undel_res.read_int32().unwrap(), 77);
        assert_eq!(undel_res.read_uint32().unwrap(), 3);
        assert_eq!(undel_res.read_packed_guid().unwrap(), guid);

        let mut change = WorldPacket::new_empty();
        change.write_bit(true);
        change.write_bits(5, 6);
        change.flush_bits();
        change.write_packed_guid(&guid);
        change.write_uint8(1);
        change.write_uint8(2);
        change.write_uint8(1);
        change.write_uint32(1);
        change.write_string(&"Thrall"[..5]);
        change.write_int32(10);
        change.write_int32(20);
        change.reset_read();
        let decoded_change = CharRaceOrFactionChange::read(&mut change).unwrap();
        assert!(decoded_change.faction_change);
        assert_eq!(decoded_change.guid, guid);
        assert_eq!(decoded_change.name, "Thral");
        assert_eq!(decoded_change.customizations.len(), 1);
        assert_eq!(decoded_change.customizations[0].option_id, 10);

        let change_bytes = CharFactionChangeResult {
            result: 0,
            guid,
            display: Some(CharFactionChangeDisplayInfo {
                name: "Thral".to_string(),
                sex_id: 1,
                race_id: 2,
                customizations: vec![ChrCustomizationChoice {
                    option_id: 10,
                    choice_id: 20,
                }],
            }),
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([change_bytes[0], change_bytes[1]]),
            ServerOpcodes::CharFactionChangeResult as u16
        );
        let mut change_res = WorldPacket::from_bytes(&change_bytes[2..]);
        assert_eq!(change_res.read_uint8().unwrap(), 0);
        assert_eq!(change_res.read_packed_guid().unwrap(), guid);
        assert!(change_res.read_bit().unwrap());
        change_res.reset_bits();
        let dlen = change_res.read_bits(6).unwrap() as usize;
        assert_eq!(change_res.read_uint8().unwrap(), 1);
        assert_eq!(change_res.read_uint8().unwrap(), 2);
        assert_eq!(change_res.read_uint32().unwrap(), 1);
        assert_eq!(change_res.read_string(dlen).unwrap(), "Thral");
        assert_eq!(change_res.read_int32().unwrap(), 10);
        assert_eq!(change_res.read_int32().unwrap(), 20);
    }
}
