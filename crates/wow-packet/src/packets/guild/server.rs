// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Server-to-client guild packets (`GuildPackets.cpp`, WotLK Classic 3.4.3).

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::{ServerPacket, WorldPacket};

use super::GUILD_BANK_MAX_TABS_WIRE;

/// One rank inside `SMSG_QUERY_GUILD_INFO_RESPONSE`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildInfoRank {
    pub rank_id: u32,
    pub rank_order: u32,
    pub rank_name: String,
}

/// Payload block inside `SMSG_QUERY_GUILD_INFO_RESPONSE`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildInfoData {
    pub guild_guid: ObjectGuid,
    pub virtual_realm_address: u32,
    pub guild_name: String,
    pub ranks: Vec<GuildInfoRank>,
    pub emblem_style: u32,
    pub emblem_color: u32,
    pub border_style: u32,
    pub border_color: u32,
    pub background_color: u32,
}

/// `SMSG_QUERY_GUILD_INFO_RESPONSE` (`GuildPackets.cpp:29-62`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueryGuildInfoResponse {
    pub guild_guid: ObjectGuid,
    pub info: Option<GuildInfoData>,
}

impl ServerPacket for QueryGuildInfoResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::QueryGuildInfoResponse;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guild_guid);
        pkt.write_bit(self.info.is_some());
        pkt.flush_bits();

        if let Some(info) = &self.info {
            pkt.write_packed_guid(&info.guild_guid);
            pkt.write_uint32(info.virtual_realm_address);
            pkt.write_uint32(info.ranks.len() as u32);
            pkt.write_uint32(info.emblem_style);
            pkt.write_uint32(info.emblem_color);
            pkt.write_uint32(info.border_style);
            pkt.write_uint32(info.border_color);
            pkt.write_uint32(info.background_color);
            pkt.write_bits(info.guild_name.len() as u32, 7);
            pkt.flush_bits();

            for rank in &info.ranks {
                pkt.write_uint32(rank.rank_id);
                pkt.write_uint32(rank.rank_order);
                pkt.write_bits(rank.rank_name.len() as u32, 7);
                pkt.flush_bits();
                pkt.write_string(&rank.rank_name);
            }

            pkt.write_string(&info.guild_name);
        }
    }
}

/// Profession slot inside `GuildRosterMemberData` (`GuildPackets.cpp:155-162`).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildRosterProfessionData {
    pub db_id: i32,
    pub rank: i32,
    pub step: i32,
}

/// Member row inside `SMSG_GUILD_ROSTER` / `SMSG_GUILD_ROSTER_UPDATE`.
///
/// Intentional 3.4.3.54261 wire-parity departure from `woltk-trinity-legacy`
/// `GuildPackets.cpp:164-198`: the live WotLK Classic `3.4.3.54261` client
/// reads `Name` / `Note` / `OfficerNote` immediately after the 24-bit
/// string-length/flags block and does NOT read a 12-byte `DungeonScoreSummary`
/// inside `GuildRosterMemberData` (verified against `WowClassic.exe 3.4.3.54261`
/// capture `endgame-multiplayer-qa-54261-2026-12-27`: omitting the 12-byte
/// retail `DungeonScoreSummary` removes the exact 12-byte-per-member shift that
/// previously zeroed member names and shifted `InfoText` 44 bytes early across
/// two members).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuildRosterMemberData {
    pub guid: ObjectGuid,
    pub rank_id: i32,
    pub area_id: i32,
    pub personal_achievement_points: i32,
    pub guild_reputation: i32,
    pub last_save: f32,
    pub profession: [GuildRosterProfessionData; 2],
    pub virtual_realm_address: u32,
    pub status: u8,
    pub level: u8,
    pub class_id: u8,
    pub gender: u8,
    pub guild_club_member_id: u64,
    pub race_id: u8,
    pub name: String,
    pub note: String,
    pub officer_note: String,
    pub authenticated: bool,
    pub sor_eligible: bool,
}

impl GuildRosterMemberData {
    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guid);
        pkt.write_int32(self.rank_id);
        pkt.write_int32(self.area_id);
        pkt.write_int32(self.personal_achievement_points);
        pkt.write_int32(self.guild_reputation);
        pkt.write_float(self.last_save);
        for prof in &self.profession {
            pkt.write_int32(prof.db_id);
            pkt.write_int32(prof.rank);
            pkt.write_int32(prof.step);
        }
        pkt.write_uint32(self.virtual_realm_address);
        pkt.write_uint8(self.status);
        pkt.write_uint8(self.level);
        pkt.write_uint8(self.class_id);
        pkt.write_uint8(self.gender);
        pkt.write_uint64(self.guild_club_member_id);
        pkt.write_uint8(self.race_id);

        pkt.write_bits(self.name.len() as u32, 6);
        pkt.write_bits(self.note.len() as u32, 8);
        pkt.write_bits(self.officer_note.len() as u32, 8);
        pkt.write_bit(self.authenticated);
        pkt.write_bit(self.sor_eligible);
        pkt.flush_bits();

        pkt.write_string(&self.name);
        pkt.write_string(&self.note);
        pkt.write_string(&self.officer_note);
    }
}

/// `SMSG_GUILD_ROSTER` (`GuildPackets.cpp:64-81`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuildRoster {
    pub num_accounts: i32,
    pub create_date: u32,
    pub guild_flags: i32,
    pub welcome_text: String,
    pub info_text: String,
    pub member_data: Vec<GuildRosterMemberData>,
}

impl ServerPacket for GuildRoster {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildRoster;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.num_accounts);
        pkt.write_uint32(self.create_date);
        pkt.write_int32(self.guild_flags);
        pkt.write_uint32(self.member_data.len() as u32);
        pkt.write_bits(self.welcome_text.len() as u32, 11);
        pkt.write_bits(self.info_text.len() as u32, 11);
        pkt.flush_bits();

        for member in &self.member_data {
            member.write(pkt);
        }

        pkt.write_string(&self.welcome_text);
        pkt.write_string(&self.info_text);
    }
}

/// `SMSG_GUILD_ROSTER_UPDATE` (`GuildPackets.cpp:83-91`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuildRosterUpdate {
    pub member_data: Vec<GuildRosterMemberData>,
}

impl ServerPacket for GuildRosterUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildRosterUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.member_data.len() as u32);
        for member in &self.member_data {
            member.write(pkt);
        }
    }
}

/// `SMSG_GUILD_INVITE` (`GuildPackets.cpp:129-153`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GuildInvite {
    pub inviter_name: String,
    pub guild_name: String,
    pub old_guild_name: String,
    pub inviter_virtual_realm_address: u32,
    pub guild_virtual_realm_address: u32,
    pub guild_guid: ObjectGuid,
    pub old_guild_virtual_realm_address: u32,
    pub old_guild_guid: ObjectGuid,
    pub emblem_style: u32,
    pub emblem_color: u32,
    pub border_style: u32,
    pub border_color: u32,
    pub background: u32,
    pub achievement_points: i32,
}

impl ServerPacket for GuildInvite {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildInvite;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.inviter_name.len() as u32, 6);
        pkt.write_bits(self.guild_name.len() as u32, 7);
        pkt.write_bits(self.old_guild_name.len() as u32, 7);
        pkt.flush_bits();

        pkt.write_uint32(self.inviter_virtual_realm_address);
        pkt.write_uint32(self.guild_virtual_realm_address);
        pkt.write_packed_guid(&self.guild_guid);
        pkt.write_uint32(self.old_guild_virtual_realm_address);
        pkt.write_packed_guid(&self.old_guild_guid);
        pkt.write_uint32(self.emblem_style);
        pkt.write_uint32(self.emblem_color);
        pkt.write_uint32(self.border_style);
        pkt.write_uint32(self.border_color);
        pkt.write_uint32(self.background);
        pkt.write_int32(self.achievement_points);

        pkt.write_string(&self.inviter_name);
        pkt.write_string(&self.guild_name);
        pkt.write_string(&self.old_guild_name);
    }
}

/// `SMSG_GUILD_EVENT_PRESENCE_CHANGE` (`GuildPackets.cpp:210-223`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildEventPresenceChange {
    pub guid: ObjectGuid,
    pub virtual_realm_address: u32,
    pub name: String,
    pub logged_on: bool,
    pub mobile: bool,
}

impl ServerPacket for GuildEventPresenceChange {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventPresenceChange;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guid);
        pkt.write_uint32(self.virtual_realm_address);
        pkt.write_bits(self.name.len() as u32, 6);
        pkt.write_bit(self.logged_on);
        pkt.write_bit(self.mobile);
        pkt.flush_bits();
        pkt.write_string(&self.name);
    }
}

/// `SMSG_GUILD_EVENT_MOTD` (`GuildPackets.cpp:225-233`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildEventMotd {
    pub motd_text: String,
}

impl ServerPacket for GuildEventMotd {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventMotd;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.motd_text.len() as u32, 11);
        pkt.flush_bits();
        pkt.write_string(&self.motd_text);
    }
}

/// `SMSG_GUILD_EVENT_PLAYER_JOINED` (`GuildPackets.cpp:235-246`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildEventPlayerJoined {
    pub guid: ObjectGuid,
    pub virtual_realm_address: u32,
    pub name: String,
}

impl ServerPacket for GuildEventPlayerJoined {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventPlayerJoined;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guid);
        pkt.write_uint32(self.virtual_realm_address);
        pkt.write_bits(self.name.len() as u32, 6);
        pkt.flush_bits();
        pkt.write_string(&self.name);
    }
}

/// `SMSG_GUILD_EVENT_PLAYER_LEFT` (`GuildPackets.cpp:280-299`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildEventPlayerLeft {
    pub leaver_guid: ObjectGuid,
    pub leaver_virtual_realm_address: u32,
    pub leaver_name: String,
    pub removed: bool,
    pub remover_guid: ObjectGuid,
    pub remover_virtual_realm_address: u32,
    pub remover_name: String,
}

impl ServerPacket for GuildEventPlayerLeft {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventPlayerLeft;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.removed);
        pkt.write_bits(self.leaver_name.len() as u32, 6);
        if self.removed {
            pkt.write_bits(self.remover_name.len() as u32, 6);
            pkt.write_packed_guid(&self.remover_guid);
            pkt.write_uint32(self.remover_virtual_realm_address);
            pkt.write_string(&self.remover_name);
        }
        pkt.write_packed_guid(&self.leaver_guid);
        pkt.write_uint32(self.leaver_virtual_realm_address);
        pkt.write_string(&self.leaver_name);
    }
}

/// `SMSG_GUILD_EVENT_NEW_LEADER` (`GuildPackets.cpp:339-355`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildEventNewLeader {
    pub self_promoted: bool,
    pub old_leader_guid: ObjectGuid,
    pub old_leader_virtual_realm_address: u32,
    pub old_leader_name: String,
    pub new_leader_guid: ObjectGuid,
    pub new_leader_virtual_realm_address: u32,
    pub new_leader_name: String,
}

impl ServerPacket for GuildEventNewLeader {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventNewLeader;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.self_promoted);
        pkt.write_bits(self.old_leader_name.len() as u32, 6);
        pkt.write_bits(self.new_leader_name.len() as u32, 6);
        pkt.flush_bits();

        pkt.write_packed_guid(&self.old_leader_guid);
        pkt.write_uint32(self.old_leader_virtual_realm_address);
        pkt.write_packed_guid(&self.new_leader_guid);
        pkt.write_uint32(self.new_leader_virtual_realm_address);

        pkt.write_string(&self.old_leader_name);
        pkt.write_string(&self.new_leader_name);
    }
}

/// `SMSG_GUILD_EVENT_DISBANDED` (empty body).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildEventDisbanded;

impl ServerPacket for GuildEventDisbanded {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventDisbanded;

    fn write(&self, _pkt: &mut WorldPacket) {}
}

/// `SMSG_GUILD_EVENT_RANKS_UPDATED` (empty body).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildEventRanksUpdated;

impl ServerPacket for GuildEventRanksUpdated {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventRanksUpdated;

    fn write(&self, _pkt: &mut WorldPacket) {}
}

/// `SMSG_GUILD_EVENT_RANK_CHANGED` (`GuildPackets.cpp:248-253`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildEventRankChanged {
    pub rank_id: u32,
}

impl ServerPacket for GuildEventRankChanged {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventRankChanged;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.rank_id);
    }
}

/// `SMSG_GUILD_SEND_RANK_CHANGE` (`GuildPackets.cpp:434-444`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildSendRankChange {
    pub officer: ObjectGuid,
    pub other: ObjectGuid,
    pub rank_id: u32,
    pub promote: bool,
}

impl ServerPacket for GuildSendRankChange {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildSendRankChange;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.officer);
        pkt.write_packed_guid(&self.other);
        pkt.write_uint32(self.rank_id);
        pkt.write_bit(self.promote);
        pkt.flush_bits();
    }
}

/// `SMSG_GUILD_MEMBER_UPDATE_NOTE` (`GuildPackets.cpp:468-481`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildMemberUpdateNote {
    pub member: ObjectGuid,
    pub note: String,
    pub is_public: bool,
}

impl ServerPacket for GuildMemberUpdateNote {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildMemberUpdateNote;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.member);
        pkt.write_bits(self.note.len() as u32, 8);
        pkt.write_bit(self.is_public);
        pkt.flush_bits();
        pkt.write_string(&self.note);
    }
}

/// Rank row inside `SMSG_GUILD_RANKS` (`0x29C9`, `GuildPackets.cpp:378-397`).
///
/// Intentional 3.4.3.54261 wire-parity departure from `woltk-trinity-legacy`
/// `Guild.h:53` (`GUILD_BANK_MAX_TABS = 8`): `WowClassic.exe 3.4.3.54261`
/// (`0x14073b667..0x14073b82d`, `0x14073b759: mov r14d, 0x6`) reads **6**
/// `(tab_flags, tab_withdraw_item_limit)` pairs per rank (`GUILD_BANK_MAX_TABS_WIRE = 6`).
/// Emitting 8 pairs shifted every rank by 16 bytes, corrupting rank names and
/// hiding non-GM ranks so `GetGuildRosterInfo` returned `nil` for `rank_id != 0`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildRankData {
    pub rank_id: u8,
    pub rank_order: i32,
    pub flags: u32,
    pub withdraw_gold_limit: u32,
    pub tab_flags: [u32; GUILD_BANK_MAX_TABS_WIRE],
    pub tab_withdraw_item_limit: [u32; GUILD_BANK_MAX_TABS_WIRE],
    pub rank_name: String,
}

/// `SMSG_GUILD_RANKS` (`GuildPackets.cpp:424-432`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GuildRanks {
    pub ranks: Vec<GuildRankData>,
}

impl ServerPacket for GuildRanks {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildRanks;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.ranks.len() as u32);
        for rank in &self.ranks {
            pkt.write_uint8(rank.rank_id);
            pkt.write_int32(rank.rank_order);
            pkt.write_uint32(rank.flags);
            pkt.write_uint32(rank.withdraw_gold_limit);
            for i in 0..GUILD_BANK_MAX_TABS_WIRE {
                pkt.write_uint32(rank.tab_flags[i]);
                pkt.write_uint32(rank.tab_withdraw_item_limit[i]);
            }
            pkt.write_bits(rank.rank_name.len() as u32, 7);
            pkt.flush_bits();
            pkt.write_string(&rank.rank_name);
        }
    }
}

/// One event row inside `SMSG_GUILD_EVENT_LOG_QUERY_RESULTS`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildEventLogEntryWire {
    pub player_guid: ObjectGuid,
    pub other_guid: ObjectGuid,
    pub transaction_type: u8,
    pub rank_id: u8,
    pub transaction_date: u32,
}

/// `SMSG_GUILD_EVENT_LOG_QUERY_RESULTS` (`GuildPackets.cpp:262-278`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GuildEventLogQueryResults {
    pub entries: Vec<GuildEventLogEntryWire>,
}

impl ServerPacket for GuildEventLogQueryResults {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventLogQueryResults;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.entries.len() as u32);
        for entry in &self.entries {
            pkt.write_packed_guid(&entry.player_guid);
            pkt.write_packed_guid(&entry.other_guid);
            pkt.write_uint8(entry.transaction_type);
            pkt.write_uint8(entry.rank_id);
            pkt.write_uint32(entry.transaction_date);
        }
    }
}

/// One bank tab permission row inside `SMSG_GUILD_PERMISSIONS_QUERY_RESULTS`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildRankTabPermissionsWire {
    pub flags: i32,
    pub withdraw_item_limit: i32,
}

/// `SMSG_GUILD_PERMISSIONS_QUERY_RESULTS` (`GuildPackets.cpp:301-316`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct GuildPermissionsQueryResults {
    pub rank_id: u32,
    pub flags: i32,
    pub withdraw_gold_limit: i32,
    pub num_tabs: i32,
    pub tabs: Vec<GuildRankTabPermissionsWire>,
}

impl ServerPacket for GuildPermissionsQueryResults {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildPermissionsQueryResults;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.rank_id);
        pkt.write_int32(self.flags);
        pkt.write_int32(self.withdraw_gold_limit);
        pkt.write_int32(self.num_tabs);
        pkt.write_uint32(self.tabs.len() as u32);
        for tab in &self.tabs {
            pkt.write_int32(tab.flags);
            pkt.write_int32(tab.withdraw_item_limit);
        }
    }
}

/// `SMSG_PLAYER_SAVE_GUILD_EMBLEM` (`GuildPackets.cpp:946-951`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayerSaveGuildEmblem {
    pub error: i32,
}

impl ServerPacket for PlayerSaveGuildEmblem {
    const OPCODE: ServerOpcodes = ServerOpcodes::PlayerSaveGuildEmblem;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.error);
    }
}

/// `SMSG_GUILD_NAME_CHANGED` (`GuildPackets.cpp:961-969`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildNameChanged {
    pub guild_guid: ObjectGuid,
    pub guild_name: String,
}

impl ServerPacket for GuildNameChanged {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildNameChanged;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guild_guid);
        pkt.write_bits(self.guild_name.len() as u32, 7);
        pkt.flush_bits();
        pkt.write_string(&self.guild_name);
    }
}
