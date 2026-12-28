// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Combat, death and PvP packets.

use super::*;

/// C++ `WorldPackets::ClientConfig::SetAdvancedCombatLogging`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetAdvancedCombatLogging {
    pub enable: bool,
}

impl ClientPacket for SetAdvancedCombatLogging {
    const OPCODE: ClientOpcodes = ClientOpcodes::SetAdvancedCombatLogging;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            enable: pkt.read_bit()?,
        })
    }
}

/// C++ `MiscPackets.cpp:274` reads the packed GUID through the two-mask
/// extraction operator in `ObjectGuid.cpp:779-785`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReclaimCorpse {
    pub corpse_guid: ObjectGuid,
}

impl ClientPacket for ReclaimCorpse {
    const OPCODE: ClientOpcodes = ClientOpcodes::ReclaimCorpse;

    fn read(packet: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            corpse_guid: packet.read_packed_guid()?,
        })
    }
}

// ── LogoutCancel (CMSG 0x34d8) ──────────────────────────────────────

/// C++ `WorldPackets::Battleground::HearthAndResurrect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HearthAndResurrect;

impl ClientPacket for HearthAndResurrect {
    const OPCODE: ClientOpcodes = ClientOpcodes::HearthAndResurrect;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// C++ `WorldPackets::Battleground::BattlefieldLeave`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BattlefieldLeave;

impl ClientPacket for BattlefieldLeave {
    const OPCODE: ClientOpcodes = ClientOpcodes::BattlefieldLeave;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// C++ `WorldPackets::Battleground::BattlefieldPort`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BattlefieldPort {
    pub ticket: LfgRideTicket,
    pub accepted_invite: bool,
}

impl ClientPacket for BattlefieldPort {
    const OPCODE: ClientOpcodes = ClientOpcodes::BattlefieldPort;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let ticket = LfgRideTicket::read_like_cpp(pkt)?;
        let accepted_invite = pkt.read_bit()?;
        pkt.reset_bits();
        Ok(Self {
            ticket,
            accepted_invite,
        })
    }
}

/// C++ `WorldPackets::Battleground::BattlefieldListRequest`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BattlefieldListRequest {
    pub list_id: i32,
}

impl ClientPacket for BattlefieldListRequest {
    const OPCODE: ClientOpcodes = ClientOpcodes::BattlefieldList;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            list_id: pkt.read_int32()?,
        })
    }
}

/// `CMSG_BATTLEMASTER_JOIN` (`0x3520`).
///
/// Intentional `3.4.3.54261` binary departure from TrinityCore `BattlegroundPackets.cpp:150-157`:
/// client writer (`0x14075c760..0x14075c826`, built in `JoinBattlefield` `0x1419a5c78..0x1419a5cf9`)
/// sends a single `queue_id: u64` (no leading `queue_count: u32`), `roles: u8`,
/// `blacklist_map: [i32; 2]`, `battlemaster_guid: PackedGuid`, `battlemaster_param: i32`,
/// `instance_id: i32`, and `join_as_group: 1 bit` + `flush_bits`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BattlemasterJoin {
    pub queue_ids: Vec<u64>,
    pub roles: u8,
    pub blacklist_map: [i32; 2],
    pub battlemaster_guid: ObjectGuid,
    pub battlemaster_param: i32,
    pub instance_id: i32,
    pub join_as_group: bool,
}

impl ClientPacket for BattlemasterJoin {
    const OPCODE: ClientOpcodes = ClientOpcodes::BattlemasterJoin;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let queue_id = pkt.read_uint64()?;
        let roles = pkt.read_uint8()?;
        let blacklist_map = [pkt.read_int32()?, pkt.read_int32()?];
        let battlemaster_guid = pkt.read_packed_guid()?;
        let battlemaster_param = pkt.read_int32()?;
        let instance_id = pkt.read_int32()?;
        let join_as_group = pkt.read_bit()?;
        pkt.reset_bits();

        Ok(Self {
            queue_ids: vec![queue_id],
            roles,
            blacklist_map,
            battlemaster_guid,
            battlemaster_param,
            instance_id,
            join_as_group,
        })
    }
}

/// `CMSG_BATTLEMASTER_JOIN_ARENA` (`0x3521`).
///
/// Intentional `3.4.3.54261` binary departure from TrinityCore `BattlegroundPackets.cpp:159-163`:
/// client writer (`0x14075c830..0x14075c87d`, caller `JoinArena` `0x1419a6fa5`) prepends
/// `battlemaster_guid: PackedGuid` (`this+0x20`) before `team_size_index: u8` (`this+0x30`)
/// and `roles: u8` (`this+0x31`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BattlemasterJoinArena {
    pub battlemaster_guid: ObjectGuid,
    pub team_size_index: u8,
    pub roles: u8,
}

impl ClientPacket for BattlemasterJoinArena {
    const OPCODE: ClientOpcodes = ClientOpcodes::BattlemasterJoinArena;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let battlemaster_guid = pkt.read_packed_guid()?;
        let team_size_index = pkt.read_uint8()?;
        let roles = pkt.read_uint8()?;
        Ok(Self {
            battlemaster_guid,
            team_size_index,
            roles,
        })
    }
}

/// `CMSG_BATTLEMASTER_JOIN_SKIRMISH` (`0x3522`).
///
/// Intentional `3.4.3.54261` binary layout (TrinityCore `Opcodes.cpp:220` leaves this opcode
/// `Handle_NULL`; client writer `0x14075c880..0x14075c939`, callers `JoinSkirmish` `0x1419a7690`
/// and `RequeueSkirmish` `0x1419a7740`): `battlemaster_guid: PackedGuid` (`this+0x20`),
/// `roles: u8` (`this+0x31`), `bracket: u8` (`this+0x32`, 0-based `lua_arg1 - 1`), then 2 bits
/// + `flush_bits`: bit 7 = `join_as_group` (`this+0x30`), bit 6 = `is_requeue` (`this+0x33`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BattlemasterJoinSkirmish {
    pub battlemaster_guid: ObjectGuid,
    pub roles: u8,
    pub bracket: u8,
    pub join_as_group: bool,
    pub is_requeue: bool,
}

impl ClientPacket for BattlemasterJoinSkirmish {
    const OPCODE: ClientOpcodes = ClientOpcodes::BattlemasterJoinSkirmish;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let battlemaster_guid = pkt.read_packed_guid()?;
        let roles = pkt.read_uint8()?;
        let bracket = pkt.read_uint8()?;
        let join_as_group = pkt.read_bit()?;
        let is_requeue = pkt.read_bit()?;
        pkt.reset_bits();
        Ok(Self {
            battlemaster_guid,
            roles,
            bracket,
            join_as_group,
            is_requeue,
        })
    }
}

/// C++ `WorldPackets::Battleground::AcceptWargameInvite`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptWargameInvite {
    pub inviter_name: String,
}

impl ClientPacket for AcceptWargameInvite {
    const OPCODE: ClientOpcodes = ClientOpcodes::AcceptWargameInvite;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            inviter_name: pkt.read_cstring()?,
        })
    }
}

/// C++ `WorldPackets::Misc::ResurrectResponse`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResurrectResponse {
    pub resurrecter: ObjectGuid,
    /// C++: Accept = 0, Decline = 1, Timeout = 2.
    pub response: u32,
}

impl ClientPacket for ResurrectResponse {
    const OPCODE: ClientOpcodes = ClientOpcodes::ResurrectResponse;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            resurrecter: pkt.read_packed_guid()?,
            response: pkt.read_uint32()?,
        })
    }
}

/// C++ `WorldPackets::Misc::TogglePvP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TogglePvp;

impl ClientPacket for TogglePvp {
    const OPCODE: ClientOpcodes = ClientOpcodes::TogglePvp;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// C++ `WorldPackets::Misc::SetPvP`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetPvp {
    pub enable_pvp: bool,
}

impl ClientPacket for SetPvp {
    const OPCODE: ClientOpcodes = ClientOpcodes::SetPvp;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            enable_pvp: pkt.read_bit()?,
        })
    }
}

/// C++ `WorldPackets::ArenaTeam::ArenaTeamRoster`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArenaTeamRoster {
    pub team_id: u32,
}

impl ClientPacket for ArenaTeamRoster {
    const OPCODE: ClientOpcodes = ClientOpcodes::ArenaTeamRoster;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            team_id: pkt.read_uint32()?,
        })
    }
}

/// `CMSG_ARENA_TEAM_ACCEPT` (`0x36B9`, verified `3.4.3.54261` `0x140764370`:
/// `inviter_guid: PackedGuid`, `team_guid: PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArenaTeamAccept {
    pub inviter_guid: ObjectGuid,
    pub team_guid: ObjectGuid,
}

impl ClientPacket for ArenaTeamAccept {
    const OPCODE: ClientOpcodes = ClientOpcodes::ArenaTeamAccept;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let inviter_guid = pkt.read_packed_guid()?;
        let team_guid = pkt.read_packed_guid()?;
        Ok(Self {
            inviter_guid,
            team_guid,
        })
    }
}

/// `CMSG_ARENA_TEAM_DECLINE` (`0x36BA`, verified `3.4.3.54261` `0x1407643c0`:
/// `inviter_guid: PackedGuid`, `team_guid: PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArenaTeamDecline {
    pub inviter_guid: ObjectGuid,
    pub team_guid: ObjectGuid,
}

impl ClientPacket for ArenaTeamDecline {
    const OPCODE: ClientOpcodes = ClientOpcodes::ArenaTeamDecline;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let inviter_guid = pkt.read_packed_guid()?;
        let team_guid = pkt.read_packed_guid()?;
        Ok(Self {
            inviter_guid,
            team_guid,
        })
    }
}

/// `CMSG_ARENA_TEAM_LEAVE` (`0x36BB`, verified `3.4.3.54261` `0x140764450`: `team_id: u32`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArenaTeamLeave {
    pub team_id: u32,
}

impl ClientPacket for ArenaTeamLeave {
    const OPCODE: ClientOpcodes = ClientOpcodes::ArenaTeamLeave;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            team_id: pkt.read_uint32()?,
        })
    }
}

/// `CMSG_ARENA_TEAM_REMOVE` (`0x36BC`, verified `3.4.3.54261` `0x1407644d0`:
/// `team_id: u32`, `target_guid: PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArenaTeamRemove {
    pub team_id: u32,
    pub target_guid: ObjectGuid,
}

impl ClientPacket for ArenaTeamRemove {
    const OPCODE: ClientOpcodes = ClientOpcodes::ArenaTeamRemove;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let team_id = pkt.read_uint32()?;
        let target_guid = pkt.read_packed_guid()?;
        Ok(Self {
            team_id,
            target_guid,
        })
    }
}

/// C++ `WorldPackets::ArenaTeam::ArenaTeamDisband` (`0x36BD`, verified `3.4.3.54261` `0x140764410`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArenaTeamDisband {
    pub team_id: u32,
}

impl ClientPacket for ArenaTeamDisband {
    const OPCODE: ClientOpcodes = ClientOpcodes::ArenaTeamDisband;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            team_id: pkt.read_uint32()?,
        })
    }
}

/// `CMSG_ARENA_TEAM_LEADER` (`0x36BE`, verified `3.4.3.54261` `0x140764560`:
/// `team_id: u32`, `target_guid: PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArenaTeamLeader {
    pub team_id: u32,
    pub target_guid: ObjectGuid,
}

impl ClientPacket for ArenaTeamLeader {
    const OPCODE: ClientOpcodes = ClientOpcodes::ArenaTeamLeader;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let team_id = pkt.read_uint32()?;
        let target_guid = pkt.read_packed_guid()?;
        Ok(Self {
            team_id,
            target_guid,
        })
    }
}

/// C++ `WorldPackets::ArenaTeam::QueryArenaTeam`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryArenaTeam {
    pub team_id: u32,
}

impl ClientPacket for QueryArenaTeam {
    const OPCODE: ClientOpcodes = ClientOpcodes::QueryArenaTeam;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            team_id: pkt.read_uint32()?,
        })
    }
}

/// C++ `WorldPackets::Battleground::RequestBattlefieldStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RequestBattlefieldStatus;

impl ClientPacket for RequestBattlefieldStatus {
    const OPCODE: ClientOpcodes = ClientOpcodes::RequestBattlefieldStatus;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// C++ `WorldPackets::Battleground::RatedPvpInfo`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RatedPvpBracketInfo {
    pub personal_rating: i32,
    pub ranking: i32,
    pub season_played: i32,
    pub season_won: i32,
    pub unused1: i32,
    pub unused2: i32,
    pub weekly_played: i32,
    pub weekly_won: i32,
    pub rounds_season_played: i32,
    pub rounds_season_won: i32,
    pub rounds_weekly_played: i32,
    pub rounds_weekly_won: i32,
    pub best_weekly_rating: i32,
    pub last_weeks_best_rating: i32,
    pub best_season_rating: i32,
    pub pvp_tier_id: i32,
    pub unused3: i32,
    pub unused4: i32,
    pub rank: i32,
    pub disqualified: bool,
}

impl RatedPvpBracketInfo {
    fn write_like_cpp(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.personal_rating);
        pkt.write_int32(self.ranking);
        pkt.write_int32(self.season_played);
        pkt.write_int32(self.season_won);
        pkt.write_int32(self.unused1);
        pkt.write_int32(self.unused2);
        pkt.write_int32(self.weekly_played);
        pkt.write_int32(self.weekly_won);
        pkt.write_int32(self.rounds_season_played);
        pkt.write_int32(self.rounds_season_won);
        pkt.write_int32(self.rounds_weekly_played);
        pkt.write_int32(self.rounds_weekly_won);
        pkt.write_int32(self.best_weekly_rating);
        pkt.write_int32(self.last_weeks_best_rating);
        pkt.write_int32(self.best_season_rating);
        pkt.write_int32(self.pvp_tier_id);
        pkt.write_int32(self.unused3);
        pkt.write_int32(self.unused4);
        pkt.write_int32(self.rank);
        pkt.write_bit(self.disqualified);
        pkt.flush_bits();
    }
}

pub struct RatedPvpInfo {
    pub brackets: [RatedPvpBracketInfo; RATED_PVP_BRACKET_COUNT_LIKE_CPP],
}

impl Default for RatedPvpInfo {
    fn default() -> Self {
        Self {
            brackets: [RatedPvpBracketInfo::default(); RATED_PVP_BRACKET_COUNT_LIKE_CPP],
        }
    }
}

impl ServerPacket for RatedPvpInfo {
    const OPCODE: ServerOpcodes = ServerOpcodes::RatedPvpInfo;

    fn write(&self, pkt: &mut WorldPacket) {
        for bracket in &self.brackets {
            bracket.write_like_cpp(pkt);
        }
    }
}
