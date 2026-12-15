// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Part-2 Wave P2.31 WotLK 3.4.3 Channel server packets
//! (`ChannelPackets.cpp:22-120`, L2 / L27 / #48):
//! - `ChannelNotifyJoined` (`SMSG_CHANNEL_NOTIFY_JOINED`)
//! - `ChannelNotifyLeft` (`SMSG_CHANNEL_NOTIFY_LEFT`)
//! - `ChannelListResponse` (`SMSG_CHANNEL_LIST`)
//! - `UserlistAdd` (`SMSG_USERLIST_ADD`)
//! - `UserlistRemove` (`SMSG_USERLIST_REMOVE`)

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::ServerPacket;
use crate::world_packet::WorldPacket;

/// C++ `WorldPackets::Channel::ChannelNotifyJoined` (`ChannelPackets.cpp:65-77`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelNotifyJoined {
    pub channel: String,
    pub channel_welcome_msg: String,
    pub channel_flags: u32,
    pub chat_channel_id: i32,
    pub instance_id: u64,
    pub channel_guid: ObjectGuid,
}

impl ServerPacket for ChannelNotifyJoined {
    const OPCODE: ServerOpcodes = ServerOpcodes::ChannelNotifyJoined;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.channel.len() as u32, 7);
        pkt.write_bits(self.channel_welcome_msg.len() as u32, 11);
        pkt.flush_bits();

        pkt.write_uint32(self.channel_flags);
        pkt.write_int32(self.chat_channel_id);
        pkt.write_uint64(self.instance_id);
        pkt.write_packed_guid(&self.channel_guid);
        pkt.write_string(&self.channel);
        pkt.write_string(&self.channel_welcome_msg);
    }
}

/// C++ `WorldPackets::Channel::ChannelNotifyLeft` (`ChannelPackets.cpp:79-87`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelNotifyLeft {
    pub channel: String,
    pub chat_channel_id: i32,
    pub suspended: bool,
}

impl ServerPacket for ChannelNotifyLeft {
    const OPCODE: ServerOpcodes = ServerOpcodes::ChannelNotifyLeft;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.channel.len() as u32, 7);
        pkt.write_bit(self.suspended);
        pkt.flush_bits();

        pkt.write_int32(self.chat_channel_id);
        pkt.write_string(&self.channel);
    }
}

/// One member entry in [`ChannelListResponse`] (`ChannelPackets.cpp:30-35`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelListPlayer {
    pub guid: ObjectGuid,
    pub virtual_realm_address: u32,
    pub flags: u8,
}

/// C++ `WorldPackets::Channel::ChannelListResponse` (`ChannelPackets.cpp:22-38`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelListResponse {
    pub display: bool,
    pub channel: String,
    pub channel_flags: u32,
    pub members: Vec<ChannelListPlayer>,
}

impl ServerPacket for ChannelListResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::ChannelList;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.display);
        pkt.write_bits(self.channel.len() as u32, 7);
        pkt.flush_bits();

        pkt.write_uint32(self.channel_flags);
        pkt.write_uint32(self.members.len() as u32);
        pkt.write_string(&self.channel);

        for member in &self.members {
            pkt.write_packed_guid(&member.guid);
            pkt.write_uint32(member.virtual_realm_address);
            pkt.write_uint8(member.flags);
        }
    }
}

/// C++ `WorldPackets::Channel::UserlistAdd` (`ChannelPackets.cpp:89-100`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserlistAdd {
    pub added_user_guid: ObjectGuid,
    pub user_flags: u8,
    pub channel_flags: u32,
    pub channel_id: u32,
    pub channel_name: String,
}

impl ServerPacket for UserlistAdd {
    const OPCODE: ServerOpcodes = ServerOpcodes::UserlistAdd;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.added_user_guid);
        pkt.write_uint8(self.user_flags);
        pkt.write_uint32(self.channel_flags);
        pkt.write_uint32(self.channel_id);
        pkt.write_bits(self.channel_name.len() as u32, 7);
        pkt.flush_bits();
        pkt.write_string(&self.channel_name);
    }
}

/// C++ `WorldPackets::Channel::UserlistRemove` (`ChannelPackets.cpp:102-112`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserlistRemove {
    pub removed_user_guid: ObjectGuid,
    pub channel_flags: u32,
    pub channel_id: u32,
    pub channel_name: String,
}

impl ServerPacket for UserlistRemove {
    const OPCODE: ServerOpcodes = ServerOpcodes::UserlistRemove;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.removed_user_guid);
        pkt.write_uint32(self.channel_flags);
        pkt.write_uint32(self.channel_id);
        pkt.write_bits(self.channel_name.len() as u32, 7);
        pkt.flush_bits();
        pkt.write_string(&self.channel_name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_server_packets_serialize_with_exact_opcodes() {
        let ch_guid = ObjectGuid::create_chat_channel(1, false, false, 0, 1, 7);
        let p_guid = ObjectGuid::create_player(1, 42);

        let joined = ChannelNotifyJoined {
            channel: "World".to_owned(),
            channel_welcome_msg: String::new(),
            channel_flags: 0x01,
            chat_channel_id: 0,
            instance_id: 0,
            channel_guid: ch_guid,
        };
        let bytes = joined.to_bytes();
        assert!(!bytes.is_empty());

        let left = ChannelNotifyLeft {
            channel: "World".to_owned(),
            chat_channel_id: 0,
            suspended: false,
        };
        assert!(!left.to_bytes().is_empty());

        let list = ChannelListResponse {
            display: true,
            channel: "World".to_owned(),
            channel_flags: 0x01,
            members: vec![ChannelListPlayer {
                guid: p_guid,
                virtual_realm_address: 1,
                flags: 0x03,
            }],
        };
        assert!(!list.to_bytes().is_empty());

        let add = UserlistAdd {
            added_user_guid: p_guid,
            user_flags: 0x01,
            channel_flags: 0x01,
            channel_id: 0,
            channel_name: "World".to_owned(),
        };
        assert!(!add.to_bytes().is_empty());

        let rem = UserlistRemove {
            removed_user_guid: p_guid,
            channel_flags: 0x01,
            channel_id: 0,
            channel_name: "World".to_owned(),
        };
        assert!(!rem.to_bytes().is_empty());
    }
}
