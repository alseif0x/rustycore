// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `WhoPackets.{h,cpp}` wire codecs (`CMSG_WHO`, `SMSG_WHO`,
//! `CMSG_WHO_IS`, `SMSG_WHO_IS`, Part-2 Wave P2.3 / #48).

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::packets::query::PlayerGuidLookupData;
use crate::world_packet::PacketError;
use crate::{ClientPacket, ServerPacket, WorldPacket};

/// `CMSG_WHO_IS` (`0x3682`, `WhoPackets.cpp:20-23`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhoIsRequest {
    pub char_name: String,
}

impl ClientPacket for WhoIsRequest {
    const OPCODE: ClientOpcodes = ClientOpcodes::WhoIs;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let len = pkt.read_bits(6)? as usize;
        let char_name = pkt.read_string(len)?;
        Ok(Self { char_name })
    }
}

/// `SMSG_WHO_IS` (`0x26A5`, `WhoPackets.cpp:25-33`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhoIsResponse {
    pub account_name: String,
}

impl ServerPacket for WhoIsResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::WhoIs;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.account_name.len() as u32, 11);
        pkt.flush_bits();
        pkt.write_string(&self.account_name);
    }
}

/// `WorldPackets::Who::WhoRequestServerInfo` (`WhoPackets.cpp:43-52`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WhoRequestServerInfo {
    pub faction_group: i32,
    pub locale: i32,
    pub requester_virtual_realm_address: u32,
}

/// `WorldPackets::Who::WhoRequest` (`WhoPackets.cpp:54-86`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhoRequest {
    pub min_level: i32,
    pub max_level: i32,
    pub race_filter: i64,
    pub class_filter: i32,
    pub words: Vec<String>,
    pub name: String,
    pub virtual_realm_name: String,
    pub guild: String,
    pub guild_virtual_realm_name: String,
    pub show_enemies: bool,
    pub show_arena_players: bool,
    pub exact_name: bool,
    pub server_info: Option<WhoRequestServerInfo>,
}

/// `CMSG_WHO` (`0x3683`, `WhoPackets.cpp:88-99`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WhoRequestPkt {
    pub areas: Vec<i32>,
    pub is_from_addon: bool,
    pub request: WhoRequest,
    pub request_id: u32,
    pub origin: i32,
}

impl ClientPacket for WhoRequestPkt {
    const OPCODE: ClientOpcodes = ClientOpcodes::Who;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let areas_count = pkt.read_bits(4)? as usize;
        let is_from_addon = pkt.read_bit()?;

        let min_level = pkt.read_int32()?;
        let max_level = pkt.read_int32()?;
        let race_filter = pkt.read_int64()?;
        let class_filter = pkt.read_int32()?;

        let name_len = pkt.read_bits(6)? as usize;
        let virtual_realm_name_len = pkt.read_bits(9)? as usize;
        let guild_name_len = pkt.read_bits(7)? as usize;
        let guild_virtual_realm_name_len = pkt.read_bits(9)? as usize;
        let words_count = pkt.read_bits(3)? as usize;
        let show_enemies = pkt.read_bit()?;
        let show_arena_players = pkt.read_bit()?;
        let exact_name = pkt.read_bit()?;
        let has_server_info = pkt.read_bit()?;
        pkt.reset_bits();

        let mut words = Vec::with_capacity(words_count);
        for _ in 0..words_count {
            let wlen = pkt.read_bits(7)? as usize;
            let word = pkt.read_string(wlen)?;
            pkt.reset_bits();
            words.push(word);
        }

        let name = pkt.read_string(name_len)?;
        let virtual_realm_name = pkt.read_string(virtual_realm_name_len)?;
        let guild = pkt.read_string(guild_name_len)?;
        let guild_virtual_realm_name = pkt.read_string(guild_virtual_realm_name_len)?;

        let server_info = if has_server_info {
            Some(WhoRequestServerInfo {
                faction_group: pkt.read_int32()?,
                locale: pkt.read_int32()?,
                requester_virtual_realm_address: pkt.read_uint32()?,
            })
        } else {
            None
        };

        let request_id = pkt.read_uint32()?;
        let origin = pkt.read_int32()?;

        let mut areas = Vec::with_capacity(areas_count);
        for _ in 0..areas_count {
            areas.push(pkt.read_int32()?);
        }

        Ok(Self {
            areas,
            is_from_addon,
            request: WhoRequest {
                min_level,
                max_level,
                race_filter,
                class_filter,
                words,
                name,
                virtual_realm_name,
                guild,
                guild_virtual_realm_name,
                show_enemies,
                show_arena_players,
                exact_name,
                server_info,
            },
            request_id,
            origin,
        })
    }
}

/// One entry in `SMSG_WHO` (`WhoPackets.cpp:101-116`).
pub struct WhoEntry {
    pub player_data: PlayerGuidLookupData,
    pub guild_guid: ObjectGuid,
    pub guild_virtual_realm_address: u32,
    pub area_id: i32,
    pub guild_name: String,
    pub is_gm: bool,
}

/// `SMSG_WHO` (`0x2BAE`, `WhoPackets.cpp:118-135`).
pub struct WhoResponsePkt {
    pub request_id: u32,
    pub entries: Vec<WhoEntry>,
}

impl ServerPacket for WhoResponsePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::Who;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.request_id);
        let count = self.entries.len().min(63);
        pkt.write_bits(count as u32, 6);
        pkt.flush_bits();

        for entry in self.entries.iter().take(count) {
            entry.player_data.write(pkt);
            pkt.write_packed_guid(&entry.guild_guid);
            pkt.write_uint32(entry.guild_virtual_realm_address);
            pkt.write_int32(entry.area_id);
            pkt.write_bits(entry.guild_name.len() as u32, 7);
            pkt.write_bit(entry.is_gm);
            pkt.flush_bits();
            if !entry.guild_name.is_empty() {
                pkt.write_string(&entry.guild_name);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_request_and_response_match_cpp_wire_layout() {
        let mut req_pkt = WorldPacket::new_empty();
        req_pkt.write_bits(6, 6);
        req_pkt.flush_bits();
        req_pkt.write_string("Arthas");
        req_pkt.reset_read();
        let req = WhoIsRequest::read(&mut req_pkt).expect("WhoIsRequest");
        assert_eq!(req.char_name, "Arthas");

        let resp = WhoIsResponse {
            account_name: "Player: Arthas (account 42)".into(),
        };
        let bytes = resp.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::WhoIs as u16
        );
        let mut read_pkt = WorldPacket::from_bytes(&bytes[2..]);
        let len = read_pkt.read_bits(11).unwrap() as usize;
        read_pkt.reset_bits();
        assert_eq!(read_pkt.read_string(len).unwrap(), resp.account_name);
    }

    #[test]
    fn who_request_and_response_match_cpp_wire_layout() {
        let mut pkt = WorldPacket::new_empty();
        pkt.write_bits(1, 4); // 1 area
        pkt.write_bit(false); // is_from_addon
        pkt.flush_bits();
        pkt.write_int32(1); // min_level
        pkt.write_int32(80); // max_level
        pkt.write_int64(-1); // race_filter
        pkt.write_int32(-1); // class_filter
        pkt.write_bits(3, 6); // name len "Thr"
        pkt.write_bits(0, 9); // virtual_realm_name
        pkt.write_bits(5, 7); // guild len "Horde"
        pkt.write_bits(0, 9); // guild_virtual_realm_name
        pkt.write_bits(1, 3); // 1 word
        pkt.write_bit(false); // show_enemies
        pkt.write_bit(false); // show_arena_players
        pkt.write_bit(true); // exact_name
        pkt.write_bit(false); // has_server_info
        pkt.flush_bits();
        pkt.write_bits(4, 7);
        pkt.flush_bits();
        pkt.write_string("Orgr");
        pkt.write_string("Thr");
        pkt.write_string("Horde");
        pkt.write_uint32(99); // request_id
        pkt.write_int32(1); // origin
        pkt.write_int32(1637); // area Orgrimmar
        pkt.reset_read();

        let parsed = WhoRequestPkt::read(&mut pkt).expect("WhoRequestPkt");
        assert_eq!(parsed.request_id, 99);
        assert_eq!(parsed.areas, vec![1637]);
        assert_eq!(parsed.request.name, "Thr");
        assert_eq!(parsed.request.guild, "Horde");
        assert_eq!(parsed.request.words, vec!["Orgr"]);
        assert!(parsed.request.exact_name);

        let resp = WhoResponsePkt {
            request_id: 99,
            entries: vec![WhoEntry {
                player_data: PlayerGuidLookupData {
                    guid_actual: ObjectGuid::create_player(0, 10),
                    name: "Thrall".into(),
                    race: 2,
                    class: 7,
                    level: 80,
                    ..PlayerGuidLookupData::default()
                },
                guild_guid: ObjectGuid::EMPTY,
                guild_virtual_realm_address: 0,
                area_id: 1637,
                guild_name: "Horde".into(),
                is_gm: false,
            }],
        };
        let bytes = resp.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::Who as u16
        );
        let mut r = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(r.read_uint32().unwrap(), 99);
        assert_eq!(r.read_bits(6).unwrap(), 1);
    }
}
