// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Verified `3.4.3.54261` wire packets for Party Partial State and Arena Teams
//! (Wave P2.241 — Track A Holds 3–6).
//!
//! Every bit position, field type, and serialization order matches the offline
//! decrypted `WowClassic.exe` (`3.4.3.54261`) client deserializers.

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::packets::party::PartyMemberAuraState;
use crate::{ServerPacket, WorldPacket};

// ============================================================================
// SMSG_PARTY_MEMBER_PARTIAL_STATE (0x2758, REALM)
// Verified client deserializer: 0x1406c6560 -> 0x1407016c0
//   Pet sub: 0x140715e20, Pos sub: 0x140719560, Auras sub: 0x140715da0/0x140715cb0,
//   Phases sub: 0x14071d4e0, CTROptions sub: 0x1406f62d0
// ============================================================================

/// Optional pet delta inside `SMSG_PARTY_MEMBER_PARTIAL_STATE` (`0x140715e20`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartyMemberPartialPetStats {
    pub guid: Option<ObjectGuid>,
    pub name: Option<String>,
    pub model_id: Option<i32>,
    pub current_health: Option<i32>,
    pub max_health: Option<i32>,
    pub auras: Option<Vec<PartyMemberAuraState>>,
}

impl PartyMemberPartialPetStats {
    fn write(&self, w: &mut WorldPacket) {
        // 6 MSB-first presence bits + flush_bits (`0x140715e4b..0x140715ee5`).
        w.write_bit(self.guid.is_some());
        w.write_bit(self.name.is_some());
        w.write_bit(self.model_id.is_some());
        w.write_bit(self.current_health.is_some());
        w.write_bit(self.max_health.is_some());
        w.write_bit(self.auras.is_some());
        w.flush_bits();

        if let Some(ref name) = self.name {
            let bytes = name.as_bytes();
            let len = bytes.len().min(u8::MAX as usize);
            w.write_uint8(len as u8);
            w.write_bytes(&bytes[..len]);
        }
        if let Some(guid) = self.guid {
            w.write_packed_guid(&guid);
        }
        if let Some(model_id) = self.model_id {
            w.write_int32(model_id);
        }
        if let Some(current_health) = self.current_health {
            w.write_int32(current_health);
        }
        if let Some(max_health) = self.max_health {
            w.write_int32(max_health);
        }
        if let Some(ref auras) = self.auras {
            write_party_auras(w, auras);
        }
    }
}

/// One phase entry inside `SMSG_PARTY_MEMBER_PARTIAL_STATE` (`0x14071d4e0`: 2x `u16`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PartyMemberPartialPhase {
    pub flags: u16,
    pub id: u16,
}

/// Optional phase shift block inside `SMSG_PARTY_MEMBER_PARTIAL_STATE` (`0x14071d4e0`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartyMemberPartialPhases {
    pub shift_flags: u32,
    pub personal_guid: ObjectGuid,
    pub phases: Vec<PartyMemberPartialPhase>,
}

impl PartyMemberPartialPhases {
    fn write(&self, w: &mut WorldPacket) {
        w.write_uint32(self.shift_flags);
        w.write_uint32(self.phases.len() as u32);
        w.write_packed_guid(&self.personal_guid);
        for phase in &self.phases {
            w.write_uint16(phase.flags);
            w.write_uint16(phase.id);
        }
    }
}

/// Optional CTROptions block inside `SMSG_PARTY_MEMBER_PARTIAL_STATE` (`0x1406f62d0`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PartyMemberPartialCtrOptions {
    pub content_tuning_condition_mask: u32,
    pub unused901: i32,
    pub expansion_level_mask: u32,
}

impl PartyMemberPartialCtrOptions {
    fn write(&self, w: &mut WorldPacket) {
        w.write_uint32(self.content_tuning_condition_mask);
        w.write_int32(self.unused901);
        w.write_uint32(self.expansion_level_mask);
    }
}

fn write_party_auras(w: &mut WorldPacket, auras: &[PartyMemberAuraState]) {
    w.write_uint32(auras.len() as u32);
    for aura in auras {
        w.write_int32(aura.spell_id);
        w.write_uint16(aura.flags);
        w.write_uint32(aura.active_flags);
        w.write_uint32(aura.points.len() as u32);
        for &pt in &aura.points {
            w.write_float(pt);
        }
    }
}

/// `SMSG_PARTY_MEMBER_PARTIAL_STATE` (`0x2758`, `CONNECTION_TYPE_REALM`).
///
/// Exact `3.4.3.54261` client layout (`0x1407016c0`):
/// 22 MSB-first bits flushed across 3 bytes, optional Pet block **before**
/// `member_guid`, then `member_guid` followed by all present optional fields.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartyMemberPartialStatePkt {
    pub for_enemy: bool,
    pub set_pvp_inactive: bool,
    pub flag_22: bool,
    pub member_guid: ObjectGuid,
    pub party_type: Option<[u8; 2]>,
    pub status: Option<u16>,
    pub power_type: Option<u8>,
    pub power_display_id: Option<u16>,
    pub current_health: Option<i32>,
    pub max_health: Option<i32>,
    pub current_power: Option<u16>,
    pub max_power: Option<u16>,
    pub level: Option<u16>,
    pub spec_id: Option<u16>,
    pub zone_id: Option<u16>,
    pub wmo_group_id: Option<u16>,
    pub wmo_doodad_placement_id: Option<u32>,
    pub position: Option<(i16, i16, i16)>,
    pub vehicle_seat: Option<i32>,
    pub auras: Option<Vec<PartyMemberAuraState>>,
    pub pet: Option<PartyMemberPartialPetStats>,
    pub phases: Option<PartyMemberPartialPhases>,
    pub ctr_options: Option<PartyMemberPartialCtrOptions>,
}

impl ServerPacket for PartyMemberPartialStatePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::PartyMemberPartialState;

    fn write(&self, w: &mut WorldPacket) {
        // Byte 0: bits 0..7
        w.write_bit(self.for_enemy);
        w.write_bit(self.set_pvp_inactive);
        w.write_bit(self.flag_22);
        w.write_bit(self.party_type.is_some());
        w.write_bit(self.status.is_some());
        w.write_bit(self.power_type.is_some());
        w.write_bit(self.power_display_id.is_some());
        w.write_bit(self.current_health.is_some());
        // Byte 1: bits 8..15
        w.write_bit(self.max_health.is_some());
        w.write_bit(self.current_power.is_some());
        w.write_bit(self.max_power.is_some());
        w.write_bit(self.level.is_some());
        w.write_bit(self.spec_id.is_some());
        w.write_bit(self.zone_id.is_some());
        w.write_bit(self.wmo_group_id.is_some());
        w.write_bit(self.wmo_doodad_placement_id.is_some());
        // Byte 2: bits 16..21 (+ 2 zero padding bits)
        w.write_bit(self.position.is_some());
        w.write_bit(self.vehicle_seat.is_some());
        w.write_bit(self.auras.is_some());
        w.write_bit(self.pet.is_some());
        w.write_bit(self.phases.is_some());
        w.write_bit(self.ctr_options.is_some());
        w.flush_bits();

        // 54261 reads optional Pet block BEFORE member_guid (`0x1407018bf..0x1407018dd`).
        if let Some(ref pet) = self.pet {
            pet.write(w);
        }
        w.write_packed_guid(&self.member_guid);

        if let Some([pt0, pt1]) = self.party_type {
            w.write_uint8(pt0);
            w.write_uint8(pt1);
        }
        if let Some(status) = self.status {
            w.write_uint16(status);
        }
        if let Some(power_type) = self.power_type {
            w.write_uint8(power_type);
        }
        if let Some(power_display_id) = self.power_display_id {
            w.write_uint16(power_display_id);
        }
        if let Some(current_health) = self.current_health {
            w.write_int32(current_health);
        }
        if let Some(max_health) = self.max_health {
            w.write_int32(max_health);
        }
        if let Some(current_power) = self.current_power {
            w.write_uint16(current_power);
        }
        if let Some(max_power) = self.max_power {
            w.write_uint16(max_power);
        }
        if let Some(level) = self.level {
            w.write_uint16(level);
        }
        if let Some(spec_id) = self.spec_id {
            w.write_uint16(spec_id);
        }
        if let Some(zone_id) = self.zone_id {
            w.write_uint16(zone_id);
        }
        if let Some(wmo_group_id) = self.wmo_group_id {
            w.write_uint16(wmo_group_id);
        }
        if let Some(wmo_doodad_placement_id) = self.wmo_doodad_placement_id {
            w.write_uint32(wmo_doodad_placement_id);
        }
        if let Some((x, y, z)) = self.position {
            w.write_int16(x);
            w.write_int16(y);
            w.write_int16(z);
        }
        if let Some(vehicle_seat) = self.vehicle_seat {
            w.write_int32(vehicle_seat);
        }
        if let Some(ref auras) = self.auras {
            write_party_auras(w, auras);
        }
        if let Some(ref phases) = self.phases {
            phases.write(w);
        }
        if let Some(ref ctr) = self.ctr_options {
            ctr.write(w);
        }
    }
}

// ============================================================================
// Arena Team SMSGs (0x2760..0x2763, 0x2920 — all CONNECTION_TYPE_REALM)
// ============================================================================

/// One member row inside `SMSG_ARENA_TEAM_ROSTER` (`0x1406f7b50..0x1406f7cc5`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArenaTeamRosterMemberPkt {
    pub guid: ObjectGuid,
    pub online: u8,
    pub virtual_realm_address: u32,
    pub class_id: u8,
    /// `0` = Captain, `1` = Member (`ArenaTeamMember` role byte at `+0x49`).
    pub role: u8,
    pub week_games: u32,
    pub week_wins: u32,
    pub season_games: u32,
    pub season_wins: u32,
    pub personal_rating: u32,
    pub name: String,
    pub opt_float_60: Option<f32>,
    pub opt_float_68: Option<f32>,
}

/// `SMSG_ARENA_TEAM_ROSTER` (`0x2760`, `REALM`, verified `0x1406b7520` / `0x1406f7a30`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ArenaTeamRosterPkt {
    pub team_id: u32,
    pub team_size: u32,
    pub rating: u32,
    pub week_games: u32,
    pub week_wins: u32,
    pub season_games: u32,
    pub season_wins: u32,
    pub rank: u32,
    pub flag_40: bool,
    pub members: Vec<ArenaTeamRosterMemberPkt>,
}

impl ServerPacket for ArenaTeamRosterPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ArenaTeamRoster;

    fn write(&self, w: &mut WorldPacket) {
        // Exact 3.4.3.54261 field order verified in 0x141bb0710 vs 0x141bb09a0:
        // [rsi+0x20]=team_id, +0x24=team_size, +0x28=week_games -> [rbx+0x38],
        // +0x2c=week_wins -> [rbx+0x3c], +0x30=season_games -> [rbx+0x40],
        // +0x34=season_wins -> [rbx+0x44], +0x38=rating -> [rbx+0x34],
        // +0x3c=rank -> [rbx+0x48].
        w.write_uint32(self.team_id);
        w.write_uint32(self.team_size);
        w.write_uint32(self.week_games);
        w.write_uint32(self.week_wins);
        w.write_uint32(self.season_games);
        w.write_uint32(self.season_wins);
        w.write_uint32(self.rating);
        w.write_uint32(self.rank);
        w.write_uint32(self.members.len() as u32);
        w.write_bit(self.flag_40);
        w.flush_bits();

        for m in &self.members {
            w.write_packed_guid(&m.guid);
            w.write_uint8(m.online);
            w.write_uint32(m.virtual_realm_address);
            w.write_uint8(m.class_id);
            w.write_uint8(m.role);
            w.write_uint32(m.week_games);
            w.write_uint32(m.week_wins);
            w.write_uint32(m.season_games);
            w.write_uint32(m.season_wins);
            w.write_uint32(m.personal_rating);

            let name_bytes = m.name.as_bytes();
            let name_len = name_bytes.len().min(63);
            // 6-bit name_len + 1-bit has_opt_60 + 1-bit has_opt_68 = 1 exact byte.
            w.write_bits(name_len as u32, 6);
            w.write_bit(m.opt_float_60.is_some());
            w.write_bit(m.opt_float_68.is_some());
            w.flush_bits();
            w.write_bytes(&name_bytes[..name_len]);
            if let Some(v) = m.opt_float_60 {
                w.write_float(v);
            }
            if let Some(v) = m.opt_float_68 {
                w.write_float(v);
            }
        }
    }
}

/// `SMSG_ARENA_TEAM_INVITE` (`0x2761`, `REALM`, verified `0x1406b73f0`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArenaTeamInvitePkt {
    pub inviter_guid: ObjectGuid,
    pub inviter_virtual_realm: u32,
    pub team_guid: ObjectGuid,
    pub inviter_name: String,
    pub team_name: String,
}

impl ServerPacket for ArenaTeamInvitePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ArenaTeamInvite;

    fn write(&self, w: &mut WorldPacket) {
        w.write_packed_guid(&self.inviter_guid);
        w.write_uint32(self.inviter_virtual_realm);
        w.write_packed_guid(&self.team_guid);
        let inviter_bytes = self.inviter_name.as_bytes();
        let inviter_len = inviter_bytes.len().min(63);
        let team_bytes = self.team_name.as_bytes();
        let team_len = team_bytes.len().min(127);
        w.write_bits(inviter_len as u32, 6);
        w.write_bits(team_len as u32, 7);
        w.flush_bits();
        w.write_bytes(&inviter_bytes[..inviter_len]);
        w.write_bytes(&team_bytes[..team_len]);
    }
}

/// C++ `ArenaTeamEvents` (`ArenaTeam.h`).
pub mod arena_team_event {
    pub const JOINED_SS: u8 = 4;
    pub const LEAVED_SS: u8 = 5;
    pub const REMOVE_SSS: u8 = 6;
    pub const LEADER_IS_SS: u8 = 7;
    pub const LEADER_CHANGED_SSS: u8 = 8;
    pub const DISBANDED_S: u8 = 9;
}

/// `SMSG_ARENA_TEAM_EVENT` (`0x2762`, `REALM`, verified `0x1406b7260`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArenaTeamEventPkt {
    pub event_id: u8,
    pub params: [String; 3],
}

impl ServerPacket for ArenaTeamEventPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ArenaTeamEvent;

    fn write(&self, w: &mut WorldPacket) {
        w.write_uint8(self.event_id);
        let slices: [&[u8]; 3] = [
            &self.params[0].as_bytes()[..self.params[0].len().min(511)],
            &self.params[1].as_bytes()[..self.params[1].len().min(511)],
            &self.params[2].as_bytes()[..self.params[2].len().min(511)],
        ];
        for s in slices {
            w.write_bits(s.len() as u32, 9);
        }
        w.flush_bits();
        for s in slices {
            w.write_bytes(s);
        }
    }
}

/// C++ `ArenaTeamCommandTypes` & `ArenaTeamCommandErrors` (`ArenaTeam.h`, verified `0x141734e40`).
pub mod arena_team_command {
    pub const CREATE_S: u8 = 0x00;
    pub const INVITE_SS: u8 = 0x01;
    pub const QUIT_S: u8 = 0x03;
    pub const FOUNDER_S: u8 = 0x0E;

    pub const ERR_OK: u8 = 0x00;
    pub const ERR_INTERNAL: u8 = 0x01;
    pub const ERR_ALREADY_IN_ARENA_TEAM: u8 = 0x02;
    pub const ERR_ALREADY_IN_ARENA_TEAM_S: u8 = 0x03;
    pub const ERR_INVITED_TO_ARENA_TEAM: u8 = 0x04;
    pub const ERR_ALREADY_INVITED_TO_ARENA_TEAM_S: u8 = 0x05;
    pub const ERR_PERMISSIONS: u8 = 0x08;
    pub const ERR_PLAYER_NOT_IN_TEAM: u8 = 0x09;
    pub const ERR_PLAYER_NOT_FOUND_S: u8 = 0x0B;
    pub const ERR_NOT_ALLIED: u8 = 0x0C;
    pub const ERR_TOO_MANY_MEMBERS_S: u8 = 0x15;
    pub const ERR_PLAYER_IN_ARENA_MODE: u8 = 0x16;
}

/// `SMSG_ARENA_TEAM_COMMAND_RESULT` (`0x2763`, `REALM`, verified `0x1406b7140` / `0x141734e40`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArenaTeamCommandResultPkt {
    pub command: u8,
    pub error: u8,
    pub team_name: String,
    pub player_name: String,
}

impl ServerPacket for ArenaTeamCommandResultPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ArenaTeamCommandResult;

    fn write(&self, w: &mut WorldPacket) {
        w.write_uint8(self.command);
        w.write_uint8(self.error);
        let team_bytes = self.team_name.as_bytes();
        let team_len = team_bytes.len().min(127);
        let player_bytes = self.player_name.as_bytes();
        let player_len = player_bytes.len().min(63);
        w.write_bits(team_len as u32, 7);
        w.write_bits(player_len as u32, 6);
        w.flush_bits();
        w.write_bytes(&team_bytes[..team_len]);
        w.write_bytes(&player_bytes[..player_len]);
    }
}

/// Payload block when an arena team exists in `SMSG_QUERY_ARENA_TEAM_RESPONSE` (`0x140722ec7`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryArenaTeamResponseData {
    pub team_id: u32,
    pub team_size: u32,
    pub background_color: u32,
    pub emblem_style: u32,
    pub emblem_color: u32,
    pub border_style: u32,
    pub border_color: u32,
    pub name: String,
}

/// `SMSG_QUERY_ARENA_TEAM_RESPONSE` (`0x2920`, `REALM`, verified `0x140722e3a`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryArenaTeamResponsePkt {
    pub team_id: u32,
    pub data: Option<QueryArenaTeamResponseData>,
}

impl ServerPacket for QueryArenaTeamResponsePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::QueryArenaTeamResponse;

    fn write(&self, w: &mut WorldPacket) {
        w.write_uint32(self.team_id);
        w.write_bit(self.data.is_some());
        w.flush_bits();
        if let Some(ref d) = self.data {
            w.write_uint32(d.team_id);
            w.write_uint32(d.team_size);
            w.write_uint32(d.background_color);
            w.write_uint32(d.emblem_style);
            w.write_uint32(d.emblem_color);
            w.write_uint32(d.border_style);
            w.write_uint32(d.border_color);
            let name_bytes = d.name.as_bytes();
            let name_len = name_bytes.len().min(127);
            w.write_bits(name_len as u32, 7);
            w.flush_bits();
            w.write_bytes(&name_bytes[..name_len]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn party_member_partial_state_matches_54261_pet_before_guid_and_22_bits() {
        let member_guid = ObjectGuid::create_player(1, 42);
        let pet_guid = ObjectGuid::create_player(1, 99);
        let pkt = PartyMemberPartialStatePkt {
            for_enemy: true,
            set_pvp_inactive: false,
            flag_22: false,
            member_guid,
            party_type: Some([1, 2]),
            status: Some(0x0001),
            power_type: Some(0),
            power_display_id: None,
            current_health: Some(12_345),
            max_health: Some(20_000),
            current_power: Some(5_000),
            max_power: Some(10_000),
            level: Some(80),
            spec_id: Some(71),
            zone_id: Some(4395),
            wmo_group_id: None,
            wmo_doodad_placement_id: Some(77),
            position: Some((10, -20, 30)),
            vehicle_seat: Some(0),
            auras: Some(vec![PartyMemberAuraState {
                spell_id: 48469,
                flags: 0x09,
                active_flags: 1,
                points: vec![12.5],
            }]),
            pet: Some(PartyMemberPartialPetStats {
                guid: Some(pet_guid),
                name: Some("Wolf".to_string()),
                model_id: Some(1234),
                current_health: Some(5000),
                max_health: Some(6000),
                auras: Some(Vec::new()),
            }),
            phases: Some(PartyMemberPartialPhases {
                shift_flags: 8,
                personal_guid: member_guid,
                phases: vec![PartyMemberPartialPhase { flags: 1, id: 169 }],
            }),
            ctr_options: Some(PartyMemberPartialCtrOptions {
                content_tuning_condition_mask: 3,
                unused901: 0,
                expansion_level_mask: 4,
            }),
        };

        let raw = pkt.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::PartyMemberPartialState as u16
        );
        // 22 bits across 3 bytes:
        // b0: for_enemy=1, pvp=0, f22=0, pt=1, st=1, pwt=1, pdi=0, chp=1 -> 1001_1101 = 0x9D
        // b1: mhp=1, cpw=1, mpw=1, lvl=1, spec=1, zone=1, wmo=0, doodad=1 -> 1111_1101 = 0xFD
        // b2: pos=1, veh=1, auras=1, pet=1, phases=1, ctr=1, pad=00 -> 1111_1100 = 0xFC
        assert_eq!(r.read_uint8().unwrap(), 0x9D);
        assert_eq!(r.read_uint8().unwrap(), 0xFD);
        assert_eq!(r.read_uint8().unwrap(), 0xFC);

        // Pet block precedes member_guid: 6 bits all set -> 0xFC
        assert_eq!(r.read_uint8().unwrap(), 0xFC);
        assert_eq!(r.read_uint8().unwrap(), 4);
        assert_eq!(r.read_string(4).unwrap(), "Wolf");
        assert_eq!(r.read_packed_guid().unwrap(), pet_guid);
        assert_eq!(r.read_int32().unwrap(), 1234);
        assert_eq!(r.read_int32().unwrap(), 5000);
        assert_eq!(r.read_int32().unwrap(), 6000);
        assert_eq!(r.read_uint32().unwrap(), 0); // pet auras

        assert_eq!(r.read_packed_guid().unwrap(), member_guid);
        assert_eq!(r.read_uint8().unwrap(), 1);
        assert_eq!(r.read_uint8().unwrap(), 2);
        assert_eq!(r.read_uint16().unwrap(), 1);
        assert_eq!(r.read_uint8().unwrap(), 0);
        assert_eq!(r.read_int32().unwrap(), 12_345);
        assert_eq!(r.read_int32().unwrap(), 20_000);
        assert_eq!(r.read_uint16().unwrap(), 5_000);
        assert_eq!(r.read_uint16().unwrap(), 10_000);
        assert_eq!(r.read_uint16().unwrap(), 80);
        assert_eq!(r.read_uint16().unwrap(), 71);
        assert_eq!(r.read_uint16().unwrap(), 4395);
        assert_eq!(r.read_uint32().unwrap(), 77);
        assert_eq!(r.read_int16().unwrap(), 10);
        assert_eq!(r.read_int16().unwrap(), -20);
        assert_eq!(r.read_int16().unwrap(), 30);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_int32().unwrap(), 48469);
        assert_eq!(r.read_uint16().unwrap(), 0x09);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_float().unwrap(), 12.5);
        // Phases (u32 shift, u32 count, guid, [u16, u16])
        assert_eq!(r.read_uint32().unwrap(), 8);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_packed_guid().unwrap(), member_guid);
        assert_eq!(r.read_uint16().unwrap(), 1);
        assert_eq!(r.read_uint16().unwrap(), 169);
        // CTROptions
        assert_eq!(r.read_uint32().unwrap(), 3);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.read_uint32().unwrap(), 4);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn arena_team_sms_packets_match_54261_wire_layouts() {
        let g1 = ObjectGuid::create_player(1, 10);
        let g2 = ObjectGuid::create_player(1, 20);

        // 0x2760 ArenaTeamRoster
        let roster = ArenaTeamRosterPkt {
            team_id: 7,
            team_size: 2,
            rating: 1850,
            week_games: 12,
            week_wins: 9,
            season_games: 40,
            season_wins: 28,
            rank: 3,
            flag_40: true,
            members: vec![ArenaTeamRosterMemberPkt {
                guid: g1,
                online: 1,
                virtual_realm_address: 1,
                class_id: 1,
                role: 0,
                week_games: 12,
                week_wins: 9,
                season_games: 40,
                season_wins: 28,
                personal_rating: 1840,
                name: "Arthas".to_string(),
                opt_float_60: Some(1.5),
                opt_float_68: None,
            }],
        };
        let raw = roster.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::ArenaTeamRoster as u16
        );
        assert_eq!(r.read_uint32().unwrap(), 7);
        assert_eq!(r.read_uint32().unwrap(), 2);
        assert_eq!(r.read_uint32().unwrap(), 12);
        assert_eq!(r.read_uint32().unwrap(), 9);
        assert_eq!(r.read_uint32().unwrap(), 40);
        assert_eq!(r.read_uint32().unwrap(), 28);
        assert_eq!(r.read_uint32().unwrap(), 1850);
        assert_eq!(r.read_uint32().unwrap(), 3);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint8().unwrap(), 0x80);
        assert_eq!(r.read_packed_guid().unwrap(), g1);
        assert_eq!(r.read_uint8().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint8().unwrap(), 1);
        assert_eq!(r.read_uint8().unwrap(), 0);
        assert_eq!(r.read_uint32().unwrap(), 12);
        assert_eq!(r.read_uint32().unwrap(), 9);
        assert_eq!(r.read_uint32().unwrap(), 40);
        assert_eq!(r.read_uint32().unwrap(), 28);
        assert_eq!(r.read_uint32().unwrap(), 1840);
        let packed = r.read_uint8().unwrap();
        assert_eq!(packed >> 2, 6); // 6-bit name len
        assert_eq!((packed >> 1) & 1, 1); // opt_float_60 present
        assert_eq!(packed & 1, 0); // opt_float_68 absent
        assert_eq!(r.read_string(6).unwrap(), "Arthas");
        assert_eq!(r.read_float().unwrap(), 1.5);
        assert_eq!(r.remaining(), 0);

        // 0x2761 ArenaTeamInvite (6-bit inviter len + 7-bit team len)
        let inv = ArenaTeamInvitePkt {
            inviter_guid: g1,
            inviter_virtual_realm: 0x0100_0001,
            team_guid: g2,
            inviter_name: "Jaina".to_string(),
            team_name: "Gladiators".to_string(),
        };
        let raw = inv.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::ArenaTeamInvite as u16
        );
        assert_eq!(r.read_packed_guid().unwrap(), g1);
        assert_eq!(r.read_uint32().unwrap(), 0x0100_0001);
        assert_eq!(r.read_packed_guid().unwrap(), g2);
        let ilen = r.read_bits(6).unwrap() as usize;
        let tlen = r.read_bits(7).unwrap() as usize;
        assert_eq!(r.read_string(ilen).unwrap(), "Jaina");
        assert_eq!(r.read_string(tlen).unwrap(), "Gladiators");
        assert_eq!(r.remaining(), 0);

        // 0x2762 ArenaTeamEvent (u8 + 3x 9-bit string lens)
        let ev = ArenaTeamEventPkt {
            event_id: arena_team_event::JOINED_SS,
            params: ["Thrall".into(), "Horde".into(), String::new()],
        };
        let raw = ev.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::ArenaTeamEvent as u16
        );
        assert_eq!(r.read_uint8().unwrap(), arena_team_event::JOINED_SS);
        let l0 = r.read_bits(9).unwrap() as usize;
        let l1 = r.read_bits(9).unwrap() as usize;
        let l2 = r.read_bits(9).unwrap() as usize;
        assert_eq!(r.read_string(l0).unwrap(), "Thrall");
        assert_eq!(r.read_string(l1).unwrap(), "Horde");
        assert_eq!(r.read_string(l2).unwrap(), "");
        assert_eq!(r.remaining(), 0);

        // 0x2763 ArenaTeamCommandResult (u8 cmd, u8 err, 7-bit team, 6-bit player)
        let res = ArenaTeamCommandResultPkt {
            command: arena_team_command::INVITE_SS,
            error: arena_team_command::ERR_OK,
            team_name: "Alpha".into(),
            player_name: "Bob".into(),
        };
        let raw = res.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::ArenaTeamCommandResult as u16
        );
        assert_eq!(r.read_uint8().unwrap(), arena_team_command::INVITE_SS);
        assert_eq!(r.read_uint8().unwrap(), arena_team_command::ERR_OK);
        let tl = r.read_bits(7).unwrap() as usize;
        let pl = r.read_bits(6).unwrap() as usize;
        assert_eq!(r.read_string(tl).unwrap(), "Alpha");
        assert_eq!(r.read_string(pl).unwrap(), "Bob");
        assert_eq!(r.remaining(), 0);

        // 0x2920 QueryArenaTeamResponse (found + not-found)
        let found = QueryArenaTeamResponsePkt {
            team_id: 9,
            data: Some(QueryArenaTeamResponseData {
                team_id: 9,
                team_size: 3,
                background_color: 0x11223344,
                emblem_style: 2,
                emblem_color: 0x55667788,
                border_style: 4,
                border_color: 0x99AABBCC,
                name: "Trio".into(),
            }),
        };
        let raw = found.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::QueryArenaTeamResponse as u16
        );
        assert_eq!(r.read_uint32().unwrap(), 9);
        assert!(r.read_bit().unwrap());
        r.reset_bits();
        assert_eq!(r.read_uint32().unwrap(), 9);
        assert_eq!(r.read_uint32().unwrap(), 3);
        assert_eq!(r.read_uint32().unwrap(), 0x11223344);
        assert_eq!(r.read_uint32().unwrap(), 2);
        assert_eq!(r.read_uint32().unwrap(), 0x55667788);
        assert_eq!(r.read_uint32().unwrap(), 4);
        assert_eq!(r.read_uint32().unwrap(), 0x99AABBCC);
        let nl = r.read_bits(7).unwrap() as usize;
        assert_eq!(r.read_string(nl).unwrap(), "Trio");
        assert_eq!(r.remaining(), 0);

        let missing = QueryArenaTeamResponsePkt {
            team_id: 99,
            data: None,
        };
        let raw = missing.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::QueryArenaTeamResponse as u16
        );
        assert_eq!(r.read_uint32().unwrap(), 99);
        assert!(!r.read_bit().unwrap());
        assert_eq!(r.remaining(), 0);
    }
}
