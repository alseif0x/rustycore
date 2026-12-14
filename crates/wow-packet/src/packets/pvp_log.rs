// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `BattlegroundPackets.{h,cpp}` wire codecs for `CMSG_PVP_LOG_DATA`,
//! `SMSG_PVP_LOG_DATA`, `CMSG_REPORT_PVP_PLAYER_AFK`, and
//! `SMSG_REPORT_PVP_PLAYER_AFK_RESULT` (Part-2 Wave P2.3 / #48).

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::world_packet::PacketError;
use crate::{ClientPacket, ServerPacket, WorldPacket};

/// `CMSG_PVP_LOG_DATA` (`0x317F`, `BattlegroundPackets.h:88-95`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpLogDataRequest;

impl ClientPacket for PvpLogDataRequest {
    const OPCODE: ClientOpcodes = ClientOpcodes::PvpLogData;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// `WorldPackets::Battleground::PVPMatchStatistics::RatingData` (`BattlegroundPackets.cpp:52-61`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchRatingData {
    pub prematch: [i32; 2],
    pub postmatch: [i32; 2],
    pub prematch_mmr: [i32; 2],
}

/// `WorldPackets::Battleground::PVPMatchStatistics::HonorData` (`BattlegroundPackets.cpp:63-69`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchHonorData {
    pub honor_kills: u32,
    pub deaths: u32,
    pub contribution_points: u32,
}

/// `WorldPackets::Battleground::PVPMatchStatistics::PVPMatchPlayerPVPStat` (`BattlegroundPackets.cpp:71-76`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchPlayerStat {
    pub pvp_stat_id: i32,
    pub pvp_stat_value: i32,
}

/// `WorldPackets::Battleground::PVPMatchStatistics::PVPMatchPlayerStatistics` (`BattlegroundPackets.cpp:78-124`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchPlayerStatistics {
    pub player_guid: ObjectGuid,
    pub kills: u32,
    pub damage_done: u32,
    pub healing_done: u32,
    pub stats: Vec<PvpMatchPlayerStat>,
    pub primary_talent_tree: i32,
    pub sex: i8,
    pub race: i32,
    pub class: i32,
    pub creature_id: i32,
    pub honor_level: i32,
    pub role: i32,
    pub faction: u8,
    pub is_in_world: bool,
    pub honor: Option<PvpMatchHonorData>,
    pub pre_match_rating: Option<u32>,
    pub rating_change: Option<i32>,
    pub pre_match_mmr: Option<u32>,
    pub mmr_change: Option<i32>,
    pub post_match_mmr: Option<u32>,
}

/// `WorldPackets::Battleground::PVPMatchStatistics` (`BattlegroundPackets.cpp:126-139`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchStatistics {
    pub ratings: Option<PvpMatchRatingData>,
    pub statistics: Vec<PvpMatchPlayerStatistics>,
    pub player_count: [i8; 2],
}

/// `SMSG_PVP_LOG_DATA` (`0x2934`, `BattlegroundPackets.cpp:141-148`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchStatisticsMessage {
    pub data: PvpMatchStatistics,
}

impl ServerPacket for PvpMatchStatisticsMessage {
    const OPCODE: ServerOpcodes = ServerOpcodes::PvpLogData;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.data.ratings.is_some());
        pkt.flush_bits();
        pkt.write_uint32(self.data.statistics.len() as u32);
        pkt.write_int8(self.data.player_count[0]);
        pkt.write_int8(self.data.player_count[1]);

        if let Some(ratings) = &self.data.ratings {
            for i in 0..2 {
                pkt.write_int32(ratings.prematch[i]);
                pkt.write_int32(ratings.postmatch[i]);
                pkt.write_int32(ratings.prematch_mmr[i]);
            }
        }

        for p in &self.data.statistics {
            pkt.write_packed_guid(&p.player_guid);
            pkt.write_uint32(p.kills);
            pkt.write_uint32(p.damage_done);
            pkt.write_uint32(p.healing_done);
            pkt.write_uint32(p.stats.len() as u32);
            pkt.write_int32(p.primary_talent_tree);
            pkt.write_int8(p.sex);
            pkt.write_int32(p.race);
            pkt.write_int32(p.class);
            pkt.write_int32(p.creature_id);
            pkt.write_int32(p.honor_level);
            pkt.write_int32(p.role);
            for stat in &p.stats {
                pkt.write_int32(stat.pvp_stat_id);
                pkt.write_int32(stat.pvp_stat_value);
            }
            pkt.write_bit(p.faction != 0);
            pkt.write_bit(p.is_in_world);
            pkt.write_bit(p.honor.is_some());
            pkt.write_bit(p.pre_match_rating.is_some());
            pkt.write_bit(p.rating_change.is_some());
            pkt.write_bit(p.pre_match_mmr.is_some());
            pkt.write_bit(p.mmr_change.is_some());
            pkt.write_bit(p.post_match_mmr.is_some());
            pkt.flush_bits();

            if let Some(honor) = &p.honor {
                pkt.write_uint32(honor.honor_kills);
                pkt.write_uint32(honor.deaths);
                pkt.write_uint32(honor.contribution_points);
            }
            if let Some(v) = p.pre_match_rating {
                pkt.write_uint32(v);
            }
            if let Some(v) = p.rating_change {
                pkt.write_int32(v);
            }
            if let Some(v) = p.pre_match_mmr {
                pkt.write_uint32(v);
            }
            if let Some(v) = p.mmr_change {
                pkt.write_int32(v);
            }
            if let Some(v) = p.post_match_mmr {
                pkt.write_uint32(v);
            }
        }
    }
}

/// `CMSG_REPORT_PVP_PLAYER_AFK` (`0x34F4`, `BattlegroundPackets.cpp:274-277`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportPvpPlayerAfk {
    pub offender: ObjectGuid,
}

impl ClientPacket for ReportPvpPlayerAfk {
    const OPCODE: ClientOpcodes = ClientOpcodes::ReportPvpPlayerAfk;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            offender: pkt.read_packed_guid()?,
        })
    }
}

/// C++ `ReportPvPPlayerAFKResult::ResultCode` (`BattlegroundPackets.h:363-369`).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportPvpPlayerAfkResultCode {
    Success = 0,
    GenericFailure = 1,
    SystemEnabled = 5,
    SystemDisabled = 6,
}

/// `SMSG_REPORT_PVP_PLAYER_AFK_RESULT` (`0x3001`, `BattlegroundPackets.cpp:279-286`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportPvpPlayerAfkResult {
    pub offender: ObjectGuid,
    pub result: u8,
    pub num_black_marks_on_offender: u8,
    pub num_players_i_have_reported: u8,
}

impl ServerPacket for ReportPvpPlayerAfkResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::ReportPvpPlayerAfkResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.offender);
        pkt.write_uint8(self.result);
        pkt.write_uint8(self.num_black_marks_on_offender);
        pkt.write_uint8(self.num_players_i_have_reported);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_pvp_player_afk_round_trips_cpp_wire_layout() {
        let offender = ObjectGuid::create_player(0, 123);
        let mut req_pkt = WorldPacket::new_empty();
        req_pkt.write_packed_guid(&offender);
        req_pkt.reset_read();
        let req = ReportPvpPlayerAfk::read(&mut req_pkt).expect("ReportPvpPlayerAfk");
        assert_eq!(req.offender, offender);

        let resp = ReportPvpPlayerAfkResult {
            offender,
            result: ReportPvpPlayerAfkResultCode::Success as u8,
            num_black_marks_on_offender: 1,
            num_players_i_have_reported: 2,
        };
        let bytes = resp.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::ReportPvpPlayerAfkResult as u16
        );
        let mut r = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(r.read_packed_guid().unwrap(), offender);
        assert_eq!(r.read_uint8().unwrap(), 0);
        assert_eq!(r.read_uint8().unwrap(), 1);
        assert_eq!(r.read_uint8().unwrap(), 2);
    }

    #[test]
    fn pvp_match_statistics_message_serializes_cpp_header_and_entry() {
        let player_guid = ObjectGuid::create_player(0, 77);
        let msg = PvpMatchStatisticsMessage {
            data: PvpMatchStatistics {
                ratings: None,
                player_count: [1, 0],
                statistics: vec![PvpMatchPlayerStatistics {
                    player_guid,
                    kills: 3,
                    damage_done: 12_000,
                    healing_done: 500,
                    faction: 1,
                    is_in_world: true,
                    honor: Some(PvpMatchHonorData {
                        honor_kills: 3,
                        deaths: 1,
                        contribution_points: 250,
                    }),
                    ..PvpMatchPlayerStatistics::default()
                }],
            },
        };
        let bytes = msg.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::PvpLogData as u16
        );
        let mut r = WorldPacket::from_bytes(&bytes[2..]);
        assert!(!r.read_bit().unwrap()); // has_ratings
        r.reset_bits();
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_int8().unwrap(), 1);
        assert_eq!(r.read_int8().unwrap(), 0);
        assert_eq!(r.read_packed_guid().unwrap(), player_guid);
        assert_eq!(r.read_uint32().unwrap(), 3);
    }
}
