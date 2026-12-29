// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Battleground queue status, list, and roster server packets (`L16` / `#48`).
//!
//! C++ 3.4.3 wire anchors (`/home/server/woltk-trinity-legacy`):
//! - `Server/Packets/BattlegroundPackets.cpp:165-256` (`BattlefieldStatusHeader`,
//!   `BattlefieldStatusNone`, `BattlefieldStatusQueued`,
//!   `BattlefieldStatusNeedConfirmation`, `BattlefieldStatusActive`,
//!   `BattlefieldStatusFailed`, `BattlefieldList`)
//! - `Server/Packets/BattlegroundPackets.cpp:306-316`
//!   (`BattlegroundPlayerJoined`, `BattlegroundPlayerLeft`)
//! - `Server/Protocol/Opcodes.cpp:1122-1134`:
//!   - `SMSG_BATTLEFIELD_STATUS_*` and `SMSG_BATTLEFIELD_LIST` route on `CONNECTION_TYPE_REALM`.
//!   - `SMSG_BATTLEGROUND_PLAYER_JOINED` / `SMSG_BATTLEGROUND_PLAYER_LEFT` route on
//!     `CONNECTION_TYPE_INSTANCE`.

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::packets::misc::LfgRideTicket;
use crate::{ServerPacket, WorldPacket};

/// C++ `RideType::Battlegrounds` (`LFGPacketsCommon.h:26`).
pub const RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP: u32 = 1;

/// C++ `GroupJoinBattlegroundResult` (`SharedDefines.h:6579-6615`).
pub mod bg_join_result {
    pub const ERR_BATTLEGROUND_NONE: u32 = 0;
    pub const ERR_GROUP_JOIN_BATTLEGROUND_DESERTERS: u32 = 2;
    pub const ERR_ARENA_TEAM_PARTY_SIZE: u32 = 3;
    pub const ERR_BATTLEGROUND_TOO_MANY_QUEUES: u32 = 4;
    pub const ERR_BATTLEGROUND_CANNOT_QUEUE_FOR_RATED: u32 = 5;
    pub const ERR_BATTLEGROUND_QUEUED_FOR_RATED: u32 = 6;
    pub const ERR_BATTLEGROUND_NOT_IN_BATTLEGROUND: u32 = 8;
    pub const ERR_LFG_CANT_USE_BATTLEGROUND: u32 = 14;
    pub const ERR_IN_RANDOM_BG: u32 = 15;
    pub const ERR_IN_NON_RANDOM_BG: u32 = 16;
    pub const ERR_BATTLEGROUND_JOIN_FAILED: u32 = 35;
    pub const ERR_BATTLEGROUND_DUPE_QUEUE: u32 = 43;
}

/// C++ `WorldPackets::Battleground::BattlefieldStatusHeader`
/// (`BattlegroundPackets.cpp:165-180`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattlefieldStatusHeader {
    pub ticket: LfgRideTicket,
    pub queue_ids: Vec<u64>,
    pub range_min: u8,
    pub range_max: u8,
    pub team_size: u8,
    pub instance_id: u32,
    pub registered_match: bool,
    pub tournament_rules: bool,
}

impl BattlefieldStatusHeader {
    pub(crate) fn write_like_cpp(&self, pkt: &mut WorldPacket) {
        self.ticket.write_like_cpp(pkt);
        pkt.write_uint32(self.queue_ids.len() as u32);
        pkt.write_uint8(self.range_min);
        pkt.write_uint8(self.range_max);
        pkt.write_uint8(self.team_size);
        pkt.write_uint32(self.instance_id);
        for &queue_id in &self.queue_ids {
            pkt.write_uint64(queue_id);
        }
        pkt.write_bit(self.registered_match);
        pkt.write_bit(self.tournament_rules);
        pkt.flush_bits();
    }
}

/// `SMSG_BATTLEFIELD_STATUS_NONE` (`0x2925`, `CONNECTION_TYPE_REALM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattlefieldStatusNone {
    pub ticket: LfgRideTicket,
}

impl ServerPacket for BattlefieldStatusNone {
    const OPCODE: ServerOpcodes = ServerOpcodes::BattlefieldStatusNone;

    fn write(&self, pkt: &mut WorldPacket) {
        self.ticket.write_like_cpp(pkt);
    }
}

/// `SMSG_BATTLEFIELD_STATUS_QUEUED` (`0x2924`, `CONNECTION_TYPE_REALM`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattlefieldStatusQueued {
    pub hdr: BattlefieldStatusHeader,
    pub average_wait_time: u32,
    pub wait_time: u32,
    pub unused920: i32,
    pub as_group: bool,
    pub eligible_for_matchmaking: bool,
    pub suspended_queue: bool,
}

impl ServerPacket for BattlefieldStatusQueued {
    const OPCODE: ServerOpcodes = ServerOpcodes::BattlefieldStatusQueued;

    fn write(&self, pkt: &mut WorldPacket) {
        self.hdr.write_like_cpp(pkt);
        pkt.write_uint32(self.average_wait_time);
        pkt.write_uint32(self.wait_time);
        pkt.write_int32(self.unused920);
        pkt.write_bit(self.as_group);
        pkt.write_bit(self.eligible_for_matchmaking);
        pkt.write_bit(self.suspended_queue);
        pkt.flush_bits();
    }
}

/// `SMSG_BATTLEFIELD_STATUS_NEED_CONFIRMATION` (`0x2922`, `CONNECTION_TYPE_REALM`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattlefieldStatusNeedConfirmation {
    pub hdr: BattlefieldStatusHeader,
    pub map_id: u32,
    pub timeout: u32,
    pub role: u8,
}

impl ServerPacket for BattlefieldStatusNeedConfirmation {
    const OPCODE: ServerOpcodes = ServerOpcodes::BattlefieldStatusNeedConfirmation;

    fn write(&self, pkt: &mut WorldPacket) {
        self.hdr.write_like_cpp(pkt);
        pkt.write_uint32(self.map_id);
        pkt.write_uint32(self.timeout);
        pkt.write_uint8(self.role);
    }
}

/// `SMSG_BATTLEFIELD_STATUS_ACTIVE` (`0x2923`, `CONNECTION_TYPE_REALM`).
///
/// Intentional `3.4.3.54261` binary departure from TrinityCore `BattlegroundPackets.cpp:197-207`:
/// client reader (`0x140724942..0x14072496e`, handler `0x1419b3760`) reads **3** bits in its
/// final flushed byte rather than 2: bit 7 (`[rbx+0x7c]`, unread), bit 6 (`[rbx+0x7d]`, stored
/// as `arena_faction != 0` into `slot+0x8c` at `0x1419b3797`), and bit 5 (`[rbx+0x7e]`,
/// `left_early` / queue-id gate at `0x1419b3843`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattlefieldStatusActive {
    pub hdr: BattlefieldStatusHeader,
    pub map_id: u32,
    pub shutdown_timer: u32,
    pub start_timer: u32,
    /// `0 = Horde`, `1 = Alliance` (`ArenaFaction != 0` at bit 6 on the `3.4.3.54261` wire).
    pub arena_faction: u8,
    pub left_early: bool,
}

impl ServerPacket for BattlefieldStatusActive {
    const OPCODE: ServerOpcodes = ServerOpcodes::BattlefieldStatusActive;

    fn write(&self, pkt: &mut WorldPacket) {
        self.hdr.write_like_cpp(pkt);
        pkt.write_uint32(self.map_id);
        pkt.write_uint32(self.shutdown_timer);
        pkt.write_uint32(self.start_timer);
        // 3.4.3.54261 3-bit tail (0x140724942): bit 7 reserved, bit 6 arena_faction, bit 5 left_early.
        pkt.write_bit(false);
        pkt.write_bit(self.arena_faction != 0);
        pkt.write_bit(self.left_early);
        pkt.flush_bits();
    }
}

/// `SMSG_BATTLEFIELD_STATUS_FAILED` (`0x2926`, `CONNECTION_TYPE_REALM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattlefieldStatusFailed {
    pub ticket: LfgRideTicket,
    pub queue_id: u64,
    pub reason: u32,
    pub client_id: ObjectGuid,
}

impl ServerPacket for BattlefieldStatusFailed {
    const OPCODE: ServerOpcodes = ServerOpcodes::BattlefieldStatusFailed;

    fn write(&self, pkt: &mut WorldPacket) {
        self.ticket.write_like_cpp(pkt);
        pkt.write_uint64(self.queue_id);
        pkt.write_uint32(self.reason);
        pkt.write_packed_guid(&self.client_id);
    }
}

/// `SMSG_BATTLEFIELD_LIST` (`0x2927`, `CONNECTION_TYPE_REALM`).
///
/// Intentional `3.4.3.54261` binary departure from TrinityCore `BattlegroundPackets.cpp:242-256`:
/// client reader (`0x140724ca4..0x140724e24`, handler `0x1419b3070..0x1419b31dd`) reads TWO
/// `i32`s between `battlemaster_guid` (`0x140724cd6`) and `min_level` (`0x140724d2a`):
/// `battlemaster_param` (`0x140724ceb`, stored at `this+0x30` and echoed back in
/// `CMSG_BATTLEMASTER_JOIN` when `!pvp_anywhere`), then `battlemaster_list_id` (`0x140724d0a`,
/// stored at `this+0x38`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattlefieldList {
    pub battlemaster_guid: ObjectGuid,
    pub battlemaster_param: i32,
    pub battlemaster_list_id: i32,
    pub min_level: u8,
    pub max_level: u8,
    pub battlefields: Vec<i32>,
    pub pvp_anywhere: bool,
    pub has_random_win_today: bool,
}

impl ServerPacket for BattlefieldList {
    const OPCODE: ServerOpcodes = ServerOpcodes::BattlefieldList;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.battlemaster_guid);
        pkt.write_int32(self.battlemaster_param);
        pkt.write_int32(self.battlemaster_list_id);
        pkt.write_uint8(self.min_level);
        pkt.write_uint8(self.max_level);
        pkt.write_uint32(self.battlefields.len() as u32);
        for &bg_id in &self.battlefields {
            pkt.write_int32(bg_id);
        }
        pkt.write_bit(self.pvp_anywhere);
        pkt.write_bit(self.has_random_win_today);
        pkt.flush_bits();
    }
}

/// `SMSG_BATTLEGROUND_PLAYER_JOINED` (`0x292B`, `CONNECTION_TYPE_INSTANCE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattlegroundPlayerJoined {
    pub guid: ObjectGuid,
}

impl ServerPacket for BattlegroundPlayerJoined {
    const OPCODE: ServerOpcodes = ServerOpcodes::BattlegroundPlayerJoined;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guid);
    }
}

/// `SMSG_BATTLEGROUND_PLAYER_LEFT` (`0x292C`, `CONNECTION_TYPE_INSTANCE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BattlegroundPlayerLeft {
    pub guid: ObjectGuid,
}

impl ServerPacket for BattlegroundPlayerLeft {
    const OPCODE: ServerOpcodes = ServerOpcodes::BattlegroundPlayerLeft;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guid);
    }
}

/// C++ `WorldPackets::Battleground::PVPMatchState` (`BattlegroundPackets.h:480-488`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum PvpMatchState {
    Waiting = 0,
    StartUp = 1,
    Engaged = 2,
    PostRound = 3,
    Inactive = 4,
    Complete = 5,
}

/// C++ `WorldPackets::Battleground::RatedMatchDeserterPenalty` (`BattlegroundPackets.h:473-478`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RatedMatchDeserterPenalty {
    pub personal_rating_change: i32,
    pub queue_penalty_spell_id: i32,
    pub queue_penalty_duration_ms: i32,
}

/// C++ `WorldPackets::Battleground::PVPMatchInitialize` (`SMSG_PVP_MATCH_INITIALIZE = 0x2956`,
/// `CONNECTION_TYPE_INSTANCE`, `BattlegroundPackets.cpp:367-384`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PvpMatchInitialize {
    pub map_id: u32,
    pub state: PvpMatchState,
    pub start_time: i32,
    pub duration_secs: i32,
    pub arena_faction: u8,
    pub battlemaster_list_id: u32,
    pub registered: bool,
    pub affects_rating: bool,
    pub deserter_penalty: Option<RatedMatchDeserterPenalty>,
}

impl ServerPacket for PvpMatchInitialize {
    const OPCODE: ServerOpcodes = ServerOpcodes::PvpMatchInitialize;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.map_id);
        pkt.write_uint8(self.state as u8);
        pkt.write_int32(self.start_time);
        pkt.write_int32(self.duration_secs);
        pkt.write_uint8(self.arena_faction);
        pkt.write_uint32(self.battlemaster_list_id);
        pkt.write_bit(self.registered);
        pkt.write_bit(self.affects_rating);
        pkt.write_bit(self.deserter_penalty.is_some());
        pkt.flush_bits();
        if let Some(p) = self.deserter_penalty {
            pkt.write_int32(p.personal_rating_change);
            pkt.write_int32(p.queue_penalty_spell_id);
            pkt.write_int32(p.queue_penalty_duration_ms);
        }
    }
}

/// C++ `WorldPackets::Misc::ResetWeeklyCurrency` (`SMSG_RESET_WEEKLY_CURRENCY = 0x2575`,
/// `STATUS_NEVER`, `CONNECTION_TYPE_REALM`, `Opcodes.cpp:2013`, 0-byte payload).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResetWeeklyCurrency;

impl ServerPacket for ResetWeeklyCurrency {
    const OPCODE: ServerOpcodes = ServerOpcodes::ResetWeeklyCurrency;

    fn write(&self, _pkt: &mut WorldPacket) {}
}

/// C++ `SMSG_ARENA_TEAM_STATS` (`0x2764`, `CONNECTION_TYPE_REALM`, `Opcodes.cpp:1086`,
/// `ArenaTeam::NotifyStatsChanged`, `ArenaTeam.cpp:398-418`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArenaTeamStats {
    pub team_id: u32,
    pub rating: u32,
    pub week_games: u32,
    pub week_wins: u32,
    pub season_games: u32,
    pub season_wins: u32,
    pub rank: u32,
}

impl ServerPacket for ArenaTeamStats {
    const OPCODE: ServerOpcodes = ServerOpcodes::ArenaTeamStats;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.team_id);
        pkt.write_uint32(self.rating);
        pkt.write_uint32(self.week_games);
        pkt.write_uint32(self.week_wins);
        pkt.write_uint32(self.season_games);
        pkt.write_uint32(self.season_wins);
        pkt.write_uint32(self.rank);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ticket(guid: ObjectGuid, slot: u32) -> LfgRideTicket {
        LfgRideTicket {
            requester_guid: guid,
            id: slot,
            ride_type: RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP,
            time: 1_700_000_000,
            unknown925: false,
        }
    }

    fn sample_header(guid: ObjectGuid, slot: u32, queue_id: u64) -> BattlefieldStatusHeader {
        BattlefieldStatusHeader {
            ticket: sample_ticket(guid, slot),
            queue_ids: vec![queue_id],
            range_min: 70,
            range_max: 80,
            team_size: 0,
            instance_id: 42,
            registered_match: false,
            tournament_rules: false,
        }
    }

    #[test]
    fn battlefield_status_packets_match_cpp_343_wire_layout() {
        let player = ObjectGuid::create_player(1, 55);
        let qid = 0x1F10_0000_0000_0002_u64;

        let queued = BattlefieldStatusQueued {
            hdr: sample_header(player, 0, qid),
            average_wait_time: 15_000,
            wait_time: 1_200,
            unused920: 0,
            as_group: true,
            eligible_for_matchmaking: true,
            suspended_queue: false,
        };
        let bytes = queued.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::BattlefieldStatusQueued as u16
        );
        let mut r = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(r.read_packed_guid().unwrap(), player);
        assert_eq!(r.read_uint32().unwrap(), 0);
        assert_eq!(r.read_uint32().unwrap(), RIDE_TYPE_BATTLEGROUNDS_LIKE_CPP);
        assert_eq!(r.read_int64().unwrap(), 1_700_000_000);
        assert!(!r.read_bit().unwrap());
        r.reset_bits();
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint8().unwrap(), 70);
        assert_eq!(r.read_uint8().unwrap(), 80);
        assert_eq!(r.read_uint8().unwrap(), 0);
        assert_eq!(r.read_uint32().unwrap(), 42);
        assert_eq!(r.read_uint64().unwrap(), qid);
        assert!(!r.read_bit().unwrap());
        assert!(!r.read_bit().unwrap());
        r.reset_bits();
        assert_eq!(r.read_uint32().unwrap(), 15_000);
        assert_eq!(r.read_uint32().unwrap(), 1_200);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert!(r.read_bit().unwrap());
        assert!(r.read_bit().unwrap());
        assert!(!r.read_bit().unwrap());

        let confirm = BattlefieldStatusNeedConfirmation {
            hdr: sample_header(player, 0, qid),
            map_id: 489,
            timeout: 90_000,
            role: 0,
        };
        let cbytes = confirm.to_bytes();
        assert_eq!(
            u16::from_le_bytes([cbytes[0], cbytes[1]]),
            ServerOpcodes::BattlefieldStatusNeedConfirmation as u16
        );

        let active = BattlefieldStatusActive {
            hdr: sample_header(player, 0, qid),
            map_id: 489,
            shutdown_timer: 0,
            start_timer: 120_000,
            arena_faction: 1,
            left_early: false,
        };
        let abytes = active.to_bytes();
        assert_eq!(
            u16::from_le_bytes([abytes[0], abytes[1]]),
            ServerOpcodes::BattlefieldStatusActive as u16
        );
        let mut ar = WorldPacket::from_bytes(&abytes[2..]);
        assert_eq!(ar.read_packed_guid().unwrap(), player);
        let _ = (
            ar.read_uint32().unwrap(),
            ar.read_uint32().unwrap(),
            ar.read_int64().unwrap(),
            ar.read_bit().unwrap(),
        );
        ar.reset_bits();
        assert_eq!(ar.read_uint32().unwrap(), 1);
        let _ = (
            ar.read_uint8().unwrap(),
            ar.read_uint8().unwrap(),
            ar.read_uint8().unwrap(),
            ar.read_uint32().unwrap(),
            ar.read_uint64().unwrap(),
            ar.read_bit().unwrap(),
            ar.read_bit().unwrap(),
        );
        ar.reset_bits();
        assert_eq!(ar.read_uint32().unwrap(), 489);
        assert_eq!(ar.read_uint32().unwrap(), 0);
        assert_eq!(ar.read_uint32().unwrap(), 120_000);
        assert!(!ar.read_bit().unwrap()); // bit 7 reserved
        assert!(ar.read_bit().unwrap()); // bit 6 arena_faction != 0
        assert!(!ar.read_bit().unwrap()); // bit 5 left_early
        ar.reset_bits();
        assert_eq!(ar.remaining(), 0);
        assert_eq!(*abytes.last().unwrap(), 0x40);

        let active_left = BattlefieldStatusActive {
            arena_faction: 0,
            left_early: true,
            ..active
        };
        assert_eq!(*active_left.to_bytes().last().unwrap(), 0x20);

        let failed = BattlefieldStatusFailed {
            ticket: sample_ticket(player, 0),
            queue_id: qid,
            reason: bg_join_result::ERR_GROUP_JOIN_BATTLEGROUND_DESERTERS,
            client_id: player,
        };
        let fbytes = failed.to_bytes();
        assert_eq!(
            u16::from_le_bytes([fbytes[0], fbytes[1]]),
            ServerOpcodes::BattlefieldStatusFailed as u16
        );
        let mut fr = WorldPacket::from_bytes(&fbytes[2..]);
        assert_eq!(fr.read_packed_guid().unwrap(), player);
        let _ = (
            fr.read_uint32().unwrap(),
            fr.read_uint32().unwrap(),
            fr.read_int64().unwrap(),
            fr.read_bit().unwrap(),
        );
        fr.reset_bits();
        assert_eq!(fr.read_uint64().unwrap(), qid);
        assert_eq!(
            fr.read_uint32().unwrap(),
            bg_join_result::ERR_GROUP_JOIN_BATTLEGROUND_DESERTERS
        );
        assert_eq!(fr.read_packed_guid().unwrap(), player);

        let list = BattlefieldList {
            battlemaster_guid: ObjectGuid::EMPTY,
            battlemaster_param: 7,
            battlemaster_list_id: 2,
            min_level: 10,
            max_level: 80,
            battlefields: vec![11],
            pvp_anywhere: true,
            has_random_win_today: false,
        };
        let lbytes = list.to_bytes();
        assert_eq!(
            u16::from_le_bytes([lbytes[0], lbytes[1]]),
            ServerOpcodes::BattlefieldList as u16
        );
        let mut lr = WorldPacket::from_bytes(&lbytes[2..]);
        assert_eq!(lr.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
        assert_eq!(lr.read_int32().unwrap(), 7);
        assert_eq!(lr.read_int32().unwrap(), 2);
        assert_eq!(lr.read_uint8().unwrap(), 10);
        assert_eq!(lr.read_uint8().unwrap(), 80);
        assert_eq!(lr.read_uint32().unwrap(), 1);
        assert_eq!(lr.read_int32().unwrap(), 11);
        assert!(lr.read_bit().unwrap());
        assert!(!lr.read_bit().unwrap());
        lr.reset_bits();
        assert_eq!(lr.remaining(), 0);

        let init = PvpMatchInitialize {
            map_id: 489,
            state: PvpMatchState::Engaged,
            start_time: 1_700_000_000,
            duration_secs: 45,
            arena_faction: 1,
            battlemaster_list_id: 2,
            registered: false,
            affects_rating: true,
            deserter_penalty: Some(RatedMatchDeserterPenalty {
                personal_rating_change: -15,
                queue_penalty_spell_id: 26_013,
                queue_penalty_duration_ms: 900_000,
            }),
        };
        let ibytes = init.to_bytes();
        assert_eq!(
            u16::from_le_bytes([ibytes[0], ibytes[1]]),
            ServerOpcodes::PvpMatchInitialize as u16
        );
        let mut ir = WorldPacket::from_bytes(&ibytes[2..]);
        assert_eq!(ir.read_uint32().unwrap(), 489);
        assert_eq!(ir.read_uint8().unwrap(), PvpMatchState::Engaged as u8);
        assert_eq!(ir.read_int32().unwrap(), 1_700_000_000);
        assert_eq!(ir.read_int32().unwrap(), 45);
        assert_eq!(ir.read_uint8().unwrap(), 1);
        assert_eq!(ir.read_uint32().unwrap(), 2);
        assert!(!ir.read_bit().unwrap());
        assert!(ir.read_bit().unwrap());
        assert!(ir.read_bit().unwrap());
        ir.reset_bits();
        assert_eq!(ir.read_int32().unwrap(), -15);
        assert_eq!(ir.read_int32().unwrap(), 26_013);
        assert_eq!(ir.read_int32().unwrap(), 900_000);

        let stats = ArenaTeamStats {
            team_id: 77,
            rating: 1850,
            week_games: 10,
            week_wins: 8,
            season_games: 42,
            season_wins: 31,
            rank: 3,
        };
        let sbytes = stats.to_bytes();
        assert_eq!(
            u16::from_le_bytes([sbytes[0], sbytes[1]]),
            ServerOpcodes::ArenaTeamStats as u16
        );
        let mut sr = WorldPacket::from_bytes(&sbytes[2..]);
        assert_eq!(sr.read_uint32().unwrap(), 77);
        assert_eq!(sr.read_uint32().unwrap(), 1850);
        assert_eq!(sr.read_uint32().unwrap(), 10);
        assert_eq!(sr.read_uint32().unwrap(), 8);
        assert_eq!(sr.read_uint32().unwrap(), 42);
        assert_eq!(sr.read_uint32().unwrap(), 31);
        assert_eq!(sr.read_uint32().unwrap(), 3);
        assert_eq!(sr.remaining(), 0);

        let reset_bytes = ResetWeeklyCurrency.to_bytes();
        assert_eq!(
            reset_bytes,
            (ServerOpcodes::ResetWeeklyCurrency as u16).to_le_bytes()
        );
    }
}
