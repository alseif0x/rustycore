// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK 3.4.3 Calendar server packets (`CalendarPackets.cpp`, Wave P2.204 / `#48`).
//!
//! All `SMSG_CALENDAR_*` opcodes route over `CONNECTION_TYPE_REALM` (`Opcodes.cpp:1187-1206`).

use super::*;

/// C++ `WorldPackets::Calendar::CalendarSendCalendarEventInfo` (`CalendarPackets.cpp:20-35`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarSendCalendarEventInfo {
    pub event_id: u64,
    pub event_type: u8,
    pub date_packed: u32,
    pub flags: u32,
    pub texture_id: i32,
    pub event_club_id: u64,
    pub owner_guid: ObjectGuid,
    pub event_name: String,
}

impl CalendarSendCalendarEventInfo {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.event_id);
        pkt.write_uint8(self.event_type);
        pkt.write_uint32(self.date_packed);
        pkt.write_uint32(self.flags);
        pkt.write_int32(self.texture_id);
        pkt.write_uint64(self.event_club_id);
        pkt.write_packed_guid(&self.owner_guid);
        pkt.write_bits(self.event_name.len().min(0xFF) as u32, 8);
        pkt.flush_bits();
        pkt.write_string(&self.event_name);
    }
}

/// C++ `WorldPackets::Calendar::CalendarSendCalendarRaidLockoutInfo` (`CalendarPackets.cpp:37-45`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarSendCalendarRaidLockoutInfo {
    pub instance_id: u64,
    pub map_id: i32,
    pub difficulty_id: u32,
    pub expire_time: i32,
}

impl CalendarSendCalendarRaidLockoutInfo {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.instance_id);
        pkt.write_int32(self.map_id);
        pkt.write_uint32(self.difficulty_id);
        pkt.write_int32(self.expire_time);
    }
}

/// C++ `WorldPackets::Calendar::CalendarSendCalendarInviteInfo` (`CalendarPackets.cpp:47-59`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarSendCalendarInviteInfo {
    pub event_id: u64,
    pub invite_id: u64,
    pub status: u8,
    pub moderator: u8,
    pub invite_type: u8,
    pub inviter_guid: ObjectGuid,
    pub ignore_friend_and_guild_restriction: bool,
}

impl CalendarSendCalendarInviteInfo {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.event_id);
        pkt.write_uint64(self.invite_id);
        pkt.write_uint8(self.status);
        pkt.write_uint8(self.moderator);
        pkt.write_uint8(self.invite_type);
        pkt.write_packed_guid(&self.inviter_guid);
        pkt.write_bit(self.ignore_friend_and_guild_restriction);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Calendar::CalendarEventInviteInfo` (`CalendarPackets.cpp:61-77`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventInviteInfo {
    pub guid: ObjectGuid,
    pub invite_id: u64,
    pub level: u8,
    pub status: u8,
    pub moderator: u8,
    pub invite_type: u8,
    pub response_time_packed: u32,
    pub notes: String,
}

impl CalendarEventInviteInfo {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guid);
        pkt.write_uint64(self.invite_id);
        pkt.write_uint8(self.level);
        pkt.write_uint8(self.status);
        pkt.write_uint8(self.moderator);
        pkt.write_uint8(self.invite_type);
        pkt.write_uint32(self.response_time_packed);
        pkt.write_bits(self.notes.len().min(0xFF) as u32, 8);
        pkt.flush_bits();
        pkt.write_string(&self.notes);
    }
}

/// C++ `WorldPackets::Calendar::CalendarSendCalendar` (`CalendarPackets.cpp:262-279`, `0x268B`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarSendCalendar {
    pub server_time_packed: u32,
    pub invites: Vec<CalendarSendCalendarInviteInfo>,
    pub events: Vec<CalendarSendCalendarEventInfo>,
    pub raid_lockouts: Vec<CalendarSendCalendarRaidLockoutInfo>,
}

impl CalendarSendCalendar {
    pub fn empty_now() -> Self {
        Self::empty_at_unix(unix_timestamp())
    }

    pub fn empty_at_unix(unix_seconds: i64) -> Self {
        Self {
            server_time_packed: calendar_server_time_packed_from_unix_seconds_like_cpp(
                unix_seconds,
            ),
            invites: Vec::new(),
            events: Vec::new(),
            raid_lockouts: Vec::new(),
        }
    }
}

impl ServerPacket for CalendarSendCalendar {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarSendCalendar;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.server_time_packed);
        pkt.write_uint32(self.invites.len() as u32);
        pkt.write_uint32(self.events.len() as u32);
        pkt.write_uint32(self.raid_lockouts.len() as u32);
        for lockout in &self.raid_lockouts {
            lockout.write(pkt);
        }
        for invite in &self.invites {
            invite.write(pkt);
        }
        for event in &self.events {
            event.write(pkt);
        }
    }
}

/// C++ `WorldPackets::Calendar::CalendarSendEvent` (`CalendarPackets.cpp:281-304`, `0x268C`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarSendEvent {
    pub send_type: u8,
    pub owner_guid: ObjectGuid,
    pub event_id: u64,
    pub event_type: u8,
    pub texture_id: i32,
    pub flags: u32,
    pub date_packed: u32,
    pub lock_date_packed: u32,
    pub event_club_id: u64,
    pub invites: Vec<CalendarEventInviteInfo>,
    pub event_name: String,
    pub description: String,
}

impl ServerPacket for CalendarSendEvent {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarSendEvent;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.send_type);
        pkt.write_packed_guid(&self.owner_guid);
        pkt.write_uint64(self.event_id);
        pkt.write_uint8(self.event_type);
        pkt.write_int32(self.texture_id);
        pkt.write_uint32(self.flags);
        pkt.write_uint32(self.date_packed);
        pkt.write_uint32(self.lock_date_packed);
        pkt.write_uint64(self.event_club_id);
        pkt.write_uint32(self.invites.len() as u32);
        pkt.write_bits(self.event_name.len().min(0xFF) as u32, 8);
        pkt.write_bits(self.description.len().min(0x7FF) as u32, 11);
        pkt.flush_bits();
        for invite in &self.invites {
            invite.write(pkt);
        }
        pkt.write_string(&self.event_name);
        pkt.write_string(&self.description);
    }
}

/// C++ `WorldPackets::Calendar::CalendarInviteAdded` (`CalendarPackets.cpp:246-260`, `0x268E`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarInviteAdded {
    pub invite_guid: ObjectGuid,
    pub event_id: u64,
    pub invite_id: u64,
    pub level: u8,
    pub status: u8,
    pub invite_type: u8,
    pub response_time_packed: u32,
    pub clear_pending: bool,
}

impl ServerPacket for CalendarInviteAdded {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarInviteAdded;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.invite_guid);
        pkt.write_uint64(self.event_id);
        pkt.write_uint64(self.invite_id);
        pkt.write_uint8(self.level);
        pkt.write_uint8(self.status);
        pkt.write_uint8(self.invite_type);
        pkt.write_uint32(self.response_time_packed);
        pkt.write_bit(self.clear_pending);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Calendar::CalendarInviteAlert` (`CalendarPackets.cpp:306-327`, `0x2692`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarInviteAlert {
    pub event_id: u64,
    pub date_packed: u32,
    pub flags: u32,
    pub event_type: u8,
    pub texture_id: i32,
    pub event_club_id: u64,
    pub invite_id: u64,
    pub status: u8,
    pub moderator_status: u8,
    pub invited_by_guid: ObjectGuid,
    pub owner_guid: ObjectGuid,
    pub event_name: String,
}

impl ServerPacket for CalendarInviteAlert {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarInviteAlert;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.event_id);
        pkt.write_uint32(self.date_packed);
        pkt.write_uint32(self.flags);
        pkt.write_uint8(self.event_type);
        pkt.write_int32(self.texture_id);
        pkt.write_uint64(self.event_club_id);
        pkt.write_uint64(self.invite_id);
        pkt.write_uint8(self.status);
        pkt.write_uint8(self.moderator_status);
        pkt.write_packed_guid(&self.invited_by_guid);
        pkt.write_packed_guid(&self.owner_guid);
        pkt.write_bits(self.event_name.len().min(0xFF) as u32, 8);
        pkt.flush_bits();
        pkt.write_string(&self.event_name);
    }
}

/// C++ `WorldPackets::Calendar::CalendarInviteStatus` (`CalendarPackets.cpp:329-342`, `0x2690`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarInviteStatus {
    pub invite_guid: ObjectGuid,
    pub event_id: u64,
    pub date_packed: u32,
    pub flags: u32,
    pub status: u8,
    pub response_time_packed: u32,
    pub clear_pending: bool,
}

impl ServerPacket for CalendarInviteStatus {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarInviteStatus;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.invite_guid);
        pkt.write_uint64(self.event_id);
        pkt.write_uint32(self.date_packed);
        pkt.write_uint32(self.flags);
        pkt.write_uint8(self.status);
        pkt.write_uint32(self.response_time_packed);
        pkt.write_bit(self.clear_pending);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Calendar::CalendarInviteRemoved` (`CalendarPackets.cpp:344-354`, `0x268F`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarInviteRemoved {
    pub invite_guid: ObjectGuid,
    pub event_id: u64,
    pub flags: u32,
    pub clear_pending: bool,
}

impl ServerPacket for CalendarInviteRemoved {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarInviteRemoved;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.invite_guid);
        pkt.write_uint64(self.event_id);
        pkt.write_uint32(self.flags);
        pkt.write_bit(self.clear_pending);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Calendar::CalendarModeratorStatus` (`CalendarPackets.cpp:356-366`, `0x2691`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarModeratorStatus {
    pub invite_guid: ObjectGuid,
    pub event_id: u64,
    pub status: u8,
    pub clear_pending: bool,
}

impl ServerPacket for CalendarModeratorStatus {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarModeratorStatus;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.invite_guid);
        pkt.write_uint64(self.event_id);
        pkt.write_uint8(self.status);
        pkt.write_bit(self.clear_pending);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Calendar::CalendarInviteRemovedAlert` (`CalendarPackets.cpp:368-376`, `0x2694`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarInviteRemovedAlert {
    pub event_id: u64,
    pub date_packed: u32,
    pub flags: u32,
    pub status: u8,
}

impl ServerPacket for CalendarInviteRemovedAlert {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarInviteRemovedAlert;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.event_id);
        pkt.write_uint32(self.date_packed);
        pkt.write_uint32(self.flags);
        pkt.write_uint8(self.status);
    }
}

/// C++ `WorldPackets::Calendar::CalendarEventUpdatedAlert` (`CalendarPackets.cpp:378-399`, `0x2696`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventUpdatedAlert {
    pub event_club_id: u64,
    pub event_id: u64,
    pub original_date_packed: u32,
    pub date_packed: u32,
    pub lock_date_packed: u32,
    pub flags: u32,
    pub texture_id: u32,
    pub event_type: u8,
    pub clear_pending: bool,
    pub event_name: String,
    pub description: String,
}

impl ServerPacket for CalendarEventUpdatedAlert {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarEventUpdatedAlert;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.event_club_id);
        pkt.write_uint64(self.event_id);
        pkt.write_uint32(self.original_date_packed);
        pkt.write_uint32(self.date_packed);
        pkt.write_uint32(self.lock_date_packed);
        pkt.write_uint32(self.flags);
        pkt.write_uint32(self.texture_id);
        pkt.write_uint8(self.event_type);
        pkt.write_bits(self.event_name.len().min(0xFF) as u32, 8);
        pkt.write_bits(self.description.len().min(0x7FF) as u32, 11);
        pkt.write_bit(self.clear_pending);
        pkt.flush_bits();
        pkt.write_string(&self.event_name);
        pkt.write_string(&self.description);
    }
}

/// C++ `WorldPackets::Calendar::CalendarEventRemovedAlert` (`CalendarPackets.cpp:401-410`, `0x2695`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarEventRemovedAlert {
    pub event_id: u64,
    pub date_packed: u32,
    pub clear_pending: bool,
}

impl ServerPacket for CalendarEventRemovedAlert {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarEventRemovedAlert;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.event_id);
        pkt.write_uint32(self.date_packed);
        pkt.write_bit(self.clear_pending);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Calendar::CalendarClearPendingAction` (`0x269D`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CalendarClearPendingAction;

impl ServerPacket for CalendarClearPendingAction {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarClearPendingAction;

    fn write(&self, _pkt: &mut WorldPacket) {}
}

/// One member entry inside `SMSG_CALENDAR_COMMUNITY_INVITE` (`CalendarPackets.cpp:461-471`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarCommunityInviteEntry {
    pub invite_guid: ObjectGuid,
    pub level: u8,
}

/// C++ `WorldPackets::Calendar::CalendarCommunityInvite` server response (`0x268D`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CalendarCommunityInviteResult {
    pub invites: Vec<CalendarCommunityInviteEntry>,
}

impl ServerPacket for CalendarCommunityInviteResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::CalendarCommunityInvite;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.invites.len() as u32);
        for invite in &self.invites {
            pkt.write_packed_guid(&invite.invite_guid);
            pkt.write_uint8(invite.level);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_send_event_and_alerts_match_cpp_343_wire_layout() {
        let owner = ObjectGuid::create_player(1, 100);
        let guest = ObjectGuid::create_player(1, 200);
        let send_ev = CalendarSendEvent {
            send_type: 1,
            owner_guid: owner,
            event_id: 77,
            event_type: 0,
            texture_id: -1,
            flags: 0x400,
            date_packed: 0x1A2B_3C4D,
            lock_date_packed: 0,
            event_club_id: 9,
            invites: vec![CalendarEventInviteInfo {
                guid: guest,
                invite_id: 55,
                level: 80,
                status: 0,
                moderator: 1,
                invite_type: 1,
                response_time_packed: 0,
                notes: "tank".into(),
            }],
            event_name: "ICC".into(),
            description: "25H".into(),
        };
        let bytes = send_ev.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::CalendarSendEvent as u16
        );
        let mut p = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(p.read_uint8().unwrap(), 1);
        assert_eq!(p.read_packed_guid().unwrap(), owner);
        assert_eq!(p.read_uint64().unwrap(), 77);
        assert_eq!(p.read_uint8().unwrap(), 0);
        assert_eq!(p.read_int32().unwrap(), -1);
        assert_eq!(p.read_uint32().unwrap(), 0x400);
        assert_eq!(p.read_uint32().unwrap(), 0x1A2B_3C4D);
        assert_eq!(p.read_uint32().unwrap(), 0);
        assert_eq!(p.read_uint64().unwrap(), 9);
        assert_eq!(p.read_uint32().unwrap(), 1);
        let name_len = p.read_bits(8).unwrap() as usize;
        let desc_len = p.read_bits(11).unwrap() as usize;
        assert_eq!(p.read_packed_guid().unwrap(), guest);
        assert_eq!(p.read_uint64().unwrap(), 55);
        assert_eq!(p.read_uint8().unwrap(), 80);
        assert_eq!(p.read_uint8().unwrap(), 0);
        assert_eq!(p.read_uint8().unwrap(), 1);
        assert_eq!(p.read_uint8().unwrap(), 1);
        assert_eq!(p.read_uint32().unwrap(), 0);
        let note_len = p.read_bits(8).unwrap() as usize;
        assert_eq!(p.read_string(note_len).unwrap(), "tank");
        assert_eq!(p.read_string(name_len).unwrap(), "ICC");
        assert_eq!(p.read_string(desc_len).unwrap(), "25H");

        let clear = CalendarClearPendingAction.to_bytes();
        assert_eq!(clear.len(), 2);
        assert_eq!(
            u16::from_le_bytes([clear[0], clear[1]]),
            ServerOpcodes::CalendarClearPendingAction as u16
        );

        let comm = CalendarCommunityInviteResult {
            invites: vec![CalendarCommunityInviteEntry {
                invite_guid: guest,
                level: 80,
            }],
        }
        .to_bytes();
        let mut cp = WorldPacket::from_bytes(&comm[2..]);
        assert_eq!(cp.read_uint32().unwrap(), 1);
        assert_eq!(cp.read_packed_guid().unwrap(), guest);
        assert_eq!(cp.read_uint8().unwrap(), 80);
    }
}
