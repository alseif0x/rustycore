// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! C++ 3.4.3 `LFGPackets.{h,cpp}` server packet codecs (`SMSG_LFG_JOIN_RESULT`,
//! `SMSG_LFG_QUEUE_STATUS`, `SMSG_LFG_ROLE_CHECK_UPDATE`, `SMSG_LFG_PROPOSAL_UPDATE`,
//! `SMSG_LFG_TELEPORT_DENIED`, `SMSG_LFG_LIST_SEARCH_RESULTS`,
//! `SMSG_LFG_LIST_APPLY_TO_GROUP_RESULT`, Part-2 Wave P2.4 / #48).

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::packets::item::ItemInstance;
use crate::packets::misc::{LfgBlackList, LfgRideTicket};
use crate::{ServerPacket, WorldPacket};

/// `SMSG_LFG_JOIN_RESULT` (`0x2A1C`, `LFGPackets.cpp:271-290`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfgJoinResult {
    pub ticket: LfgRideTicket,
    pub result: u8,
    pub result_detail: u8,
    pub black_list: Vec<LfgBlackList>,
    pub black_list_names: Vec<String>,
}

impl ServerPacket for LfgJoinResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgJoinResult;

    fn write(&self, pkt: &mut WorldPacket) {
        self.ticket.write_like_cpp(pkt);
        pkt.write_uint8(self.result);
        pkt.write_uint8(self.result_detail);
        pkt.write_uint32(self.black_list.len() as u32);
        pkt.write_uint32(self.black_list_names.len() as u32);

        for bl in &self.black_list {
            bl.write_like_cpp(pkt);
        }
        for name in &self.black_list_names {
            pkt.write_bits((name.len() + 1) as u32, 24);
        }
        if !self.black_list_names.is_empty() {
            pkt.flush_bits();
        }
        for name in &self.black_list_names {
            if !name.is_empty() {
                pkt.write_string(name);
                pkt.write_uint8(0);
            }
        }
    }
}

/// `SMSG_LFG_QUEUE_STATUS` (`0x2A20`, `LFGPackets.cpp:292-307`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfgQueueStatus {
    pub ticket: LfgRideTicket,
    pub slot: u32,
    pub avg_wait_time_me: u32,
    pub avg_wait_time: u32,
    pub avg_wait_time_by_role: [u32; 3],
    pub last_needed: [u8; 3],
    pub queued_time: u32,
}

impl ServerPacket for LfgQueueStatus {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgQueueStatus;

    fn write(&self, pkt: &mut WorldPacket) {
        self.ticket.write_like_cpp(pkt);
        pkt.write_uint32(self.slot);
        pkt.write_uint32(self.avg_wait_time_me);
        pkt.write_uint32(self.avg_wait_time);
        for i in 0..3 {
            pkt.write_uint32(self.avg_wait_time_by_role[i]);
            pkt.write_uint8(self.last_needed[i]);
        }
        pkt.write_uint32(self.queued_time);
    }
}

/// One member inside `SMSG_LFG_ROLE_CHECK_UPDATE` (`LFGPackets.cpp:235-244`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LfgRoleCheckUpdateMember {
    pub guid: ObjectGuid,
    pub roles_desired: u8,
    pub level: u8,
    pub role_check_complete: bool,
}

/// `SMSG_LFG_ROLE_CHECK_UPDATE` (`0x2A21`, `LFGPackets.cpp:246-269`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfgRoleCheckUpdate {
    pub party_index: u8,
    pub role_check_status: u8,
    pub join_slots: Vec<u32>,
    pub bg_queue_ids: Vec<u64>,
    pub group_finder_activity_id: i32,
    pub is_beginning: bool,
    pub is_requeue: bool,
    pub members: Vec<LfgRoleCheckUpdateMember>,
}

impl ServerPacket for LfgRoleCheckUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgRoleCheckUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.party_index);
        pkt.write_uint8(self.role_check_status);
        pkt.write_uint32(self.join_slots.len() as u32);
        pkt.write_uint32(self.bg_queue_ids.len() as u32);
        pkt.write_int32(self.group_finder_activity_id);
        pkt.write_uint32(self.members.len() as u32);

        for slot in &self.join_slots {
            pkt.write_uint32(*slot);
        }
        for qid in &self.bg_queue_ids {
            pkt.write_uint64(*qid);
        }

        pkt.write_bit(self.is_beginning);
        pkt.write_bit(self.is_requeue);
        pkt.flush_bits();

        for m in &self.members {
            pkt.write_packed_guid(&m.guid);
            pkt.write_uint8(m.roles_desired);
            pkt.write_uint8(m.level);
            pkt.write_bit(m.role_check_complete);
            pkt.flush_bits();
        }
    }
}

/// One participant inside `SMSG_LFG_PROPOSAL_UPDATE` (`LFGPackets.cpp:362-373`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LfgProposalUpdatePlayer {
    pub roles: u8,
    pub me: bool,
    pub same_party: bool,
    pub my_party: bool,
    pub responded: bool,
    pub accepted: bool,
}

/// `SMSG_LFG_PROPOSAL_UPDATE` (`0x2A2D`, `LFGPackets.cpp:375-395`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfgProposalUpdate {
    pub ticket: LfgRideTicket,
    pub instance_id: u64,
    pub proposal_id: u32,
    pub slot: u32,
    pub state: i8,
    pub completed_mask: u32,
    pub encounter_mask: u32,
    pub unused: u8,
    pub valid_completed_mask: bool,
    pub proposal_silent: bool,
    pub is_requeue: bool,
    pub players: Vec<LfgProposalUpdatePlayer>,
}

impl ServerPacket for LfgProposalUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgProposalUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        self.ticket.write_like_cpp(pkt);
        pkt.write_uint64(self.instance_id);
        pkt.write_uint32(self.proposal_id);
        pkt.write_uint32(self.slot);
        pkt.write_int8(self.state);
        pkt.write_uint32(self.completed_mask);
        pkt.write_uint32(self.encounter_mask);
        pkt.write_uint32(self.players.len() as u32);
        pkt.write_uint8(self.unused);
        pkt.write_bit(self.valid_completed_mask);
        pkt.write_bit(self.proposal_silent);
        pkt.write_bit(self.is_requeue);
        pkt.flush_bits();

        for p in &self.players {
            pkt.write_uint8(p.roles);
            pkt.write_bit(p.me);
            pkt.write_bit(p.same_party);
            pkt.write_bit(p.my_party);
            pkt.write_bit(p.responded);
            pkt.write_bit(p.accepted);
            pkt.flush_bits();
        }
    }
}

/// `SMSG_LFG_TELEPORT_DENIED` (`0x2A32`, `LFGPackets.cpp:404-410`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LfgTeleportDenied {
    pub reason: u32,
}

impl ServerPacket for LfgTeleportDenied {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgTeleportDenied;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.reason, 4);
        pkt.flush_bits();
    }
}

/// `SMSG_LFG_LIST_SEARCH_RESULTS` (`0x2A1E`, `LFGPackets.cpp:412-421`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LfgListSearchResults {
    pub result_count: u32,
}

impl ServerPacket for LfgListSearchResults {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgListSearchResults;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.result_count);
    }
}

/// `SMSG_LFG_LIST_APPLY_TO_GROUP_RESULT` (`0x2A29`, `LFGPackets.cpp:437-442`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LfgListApplyToGroupResult {
    pub result: u8,
    pub application_id: u64,
}

impl ServerPacket for LfgListApplyToGroupResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgListApplyToGroupResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.result);
        pkt.write_uint64(self.application_id);
    }
}

/// One item or currency reward inside `SMSG_LFG_PLAYER_REWARD` (`LFGPackets.cpp:309-322`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfgPlayerRewardEntry {
    pub reward_item: Option<ItemInstance>,
    pub reward_currency: Option<i32>,
    pub quantity: u32,
    pub bonus_quantity: i32,
}

impl LfgPlayerRewardEntry {
    #[must_use]
    pub fn item(item_id: i32, quantity: u32, bonus_quantity: i32) -> Self {
        Self {
            reward_item: Some(ItemInstance {
                item_id,
                ..ItemInstance::default()
            }),
            reward_currency: None,
            quantity,
            bonus_quantity,
        }
    }

    #[must_use]
    pub fn currency(currency_id: i32, quantity: u32, bonus_quantity: i32) -> Self {
        Self {
            reward_item: None,
            reward_currency: Some(currency_id),
            quantity,
            bonus_quantity,
        }
    }
}

/// `SMSG_LFG_PLAYER_REWARD` (`0x2A38`, `LFGPackets.cpp:324-336`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LfgPlayerReward {
    pub queued_slot: u32,
    pub actual_slot: u32,
    pub reward_money: i32,
    pub added_xp: i32,
    pub rewards: Vec<LfgPlayerRewardEntry>,
}

impl ServerPacket for LfgPlayerReward {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgPlayerReward;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.queued_slot);
        pkt.write_uint32(self.actual_slot);
        pkt.write_int32(self.reward_money);
        pkt.write_int32(self.added_xp);
        pkt.write_uint32(self.rewards.len() as u32);
        for reward in &self.rewards {
            pkt.write_bit(reward.reward_item.is_some());
            pkt.write_bit(reward.reward_currency.is_some());
            if let Some(ref item) = reward.reward_item {
                item.write(pkt);
            }
            pkt.write_uint32(reward.quantity);
            pkt.write_int32(reward.bonus_quantity);
            if let Some(currency_id) = reward.reward_currency {
                pkt.write_int32(currency_id);
            }
        }
    }
}

/// `SMSG_ROLE_CHOSEN` (`0x2A39`, `LFGPackets.h:240-250`, `LFGPackets.cpp:225-233`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LfgRoleChosen {
    pub player: ObjectGuid,
    pub role_mask: u8,
    pub accepted: bool,
}

impl ServerPacket for LfgRoleChosen {
    const OPCODE: ServerOpcodes = ServerOpcodes::RoleChosen;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.player);
        pkt.write_uint8(self.role_mask);
        pkt.write_bit(self.accepted);
        pkt.flush_bits();
    }
}

/// `SMSG_DAILY_QUESTS_RESET` (`0x2A80`, `QuestPackets.cpp:663-668`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DailyQuestsReset {
    pub count: i32,
}

impl ServerPacket for DailyQuestsReset {
    const OPCODE: ServerOpcodes = ServerOpcodes::DailyQuestsReset;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.count);
    }
}

/// `SMSG_LFG_OFFER_CONTINUE` (`0x2A34`, `LFGPackets.h:411-419`, `LFGPackets.cpp:397-400`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LfgOfferContinue {
    /// Wire LFG dungeon entry (`GetLFGDungeonEntry(dungeonId)`).
    pub slot: u32,
}

impl ServerPacket for LfgOfferContinue {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgOfferContinue;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.slot);
    }
}

/// C++ `WorldPackets::LFG::LfgBootInfo` (`LFGPackets.h:348-362`, `LFGPackets.cpp:338-353`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfgBootInfo {
    pub vote_in_progress: bool,
    pub vote_passed: bool,
    pub my_vote_completed: bool,
    pub my_vote: bool,
    pub target: ObjectGuid,
    pub total_votes: u32,
    pub boot_votes: u32,
    pub time_left: i32,
    pub votes_needed: u32,
    pub reason: String,
}

/// C++ `WorldPackets::LFG::LfgBootPlayer` (`SMSG_LFG_BOOT_PLAYER = 0x2A35`,
/// `LFGPackets.h:364-371`, `LFGPackets.cpp:355-360`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfgBootPlayer {
    pub info: LfgBootInfo,
}

impl ServerPacket for LfgBootPlayer {
    const OPCODE: ServerOpcodes = ServerOpcodes::LfgBootPlayer;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.info.vote_in_progress);
        pkt.write_bit(self.info.vote_passed);
        pkt.write_bit(self.info.my_vote_completed);
        pkt.write_bit(self.info.my_vote);
        let reason_bytes = self.info.reason.as_bytes();
        let reason_len = reason_bytes.len().min(255);
        pkt.write_bits(reason_len as u32, 8);
        pkt.flush_bits();
        pkt.write_packed_guid(&self.info.target);
        pkt.write_uint32(self.info.total_votes);
        pkt.write_uint32(self.info.boot_votes);
        pkt.write_int32(self.info.time_left);
        pkt.write_uint32(self.info.votes_needed);
        pkt.write_bytes(&reason_bytes[..reason_len]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lfg_server_packets_match_cpp_opcodes_and_wire_headers() {
        let join = LfgJoinResult {
            ticket: LfgRideTicket {
                requester_guid: ObjectGuid::create_player(0, 7),
                id: 1,
                ride_type: 1,
                time: 1_700_000_000,
                unknown925: false,
            },
            result: 0,
            result_detail: 0,
            black_list: Vec::new(),
            black_list_names: Vec::new(),
        };
        let bytes = join.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::LfgJoinResult as u16
        );

        let search = LfgListSearchResults { result_count: 0 };
        let sbytes = search.to_bytes();
        assert_eq!(
            u16::from_le_bytes([sbytes[0], sbytes[1]]),
            ServerOpcodes::LfgListSearchResults as u16
        );
        assert_eq!(&sbytes[2..], &0u32.to_le_bytes());

        let apply = LfgListApplyToGroupResult {
            result: 1,
            application_id: 0,
        };
        let abytes = apply.to_bytes();
        assert_eq!(
            u16::from_le_bytes([abytes[0], abytes[1]]),
            ServerOpcodes::LfgListApplyToGroupResult as u16
        );
        assert_eq!(abytes[2], 1);
        assert_eq!(&abytes[3..], &0u64.to_le_bytes());

        let denied = LfgTeleportDenied { reason: 4 };
        let dbytes = denied.to_bytes();
        assert_eq!(
            u16::from_le_bytes([dbytes[0], dbytes[1]]),
            ServerOpcodes::LfgTeleportDenied as u16
        );
        assert_eq!(dbytes.len(), 3);

        let rew = LfgPlayerReward {
            queued_slot: (6u32 << 24) | 262,
            actual_slot: (1u32 << 24) | 202,
            reward_money: 13_2300,
            added_xp: 0,
            rewards: vec![
                LfgPlayerRewardEntry::currency(341, 2, 0),
                LfgPlayerRewardEntry::item(51999, 1, 0),
            ],
        };
        let rbytes = rew.to_bytes();
        assert_eq!(
            u16::from_le_bytes([rbytes[0], rbytes[1]]),
            ServerOpcodes::LfgPlayerReward as u16
        );
        assert_eq!(&rbytes[2..6], &((6u32 << 24) | 262).to_le_bytes());
        assert_eq!(&rbytes[18..22], &2u32.to_le_bytes());

        let reset = DailyQuestsReset { count: 4 };
        let qbytes = reset.to_bytes();
        assert_eq!(
            u16::from_le_bytes([qbytes[0], qbytes[1]]),
            ServerOpcodes::DailyQuestsReset as u16
        );
        assert_eq!(&qbytes[2..], &4i32.to_le_bytes());

        let chosen = LfgRoleChosen {
            player: ObjectGuid::create_player(1, 42),
            role_mask: 0x04,
            accepted: true,
        };
        let cbytes = chosen.to_bytes();
        assert_eq!(
            u16::from_le_bytes([cbytes[0], cbytes[1]]),
            ServerOpcodes::RoleChosen as u16
        );
        let mut reader = WorldPacket::from_bytes(&cbytes[2..]);
        assert_eq!(reader.read_packed_guid().unwrap(), chosen.player);
        assert_eq!(reader.read_uint8().unwrap(), 0x04);
        assert!(reader.read_bit().unwrap());

        let boot = LfgBootPlayer {
            info: LfgBootInfo {
                vote_in_progress: true,
                vote_passed: false,
                my_vote_completed: true,
                my_vote: true,
                target: ObjectGuid::create_player(1, 77),
                total_votes: 2,
                boot_votes: 1,
                time_left: 115,
                votes_needed: 3,
                reason: "AFK".to_string(),
            },
        };
        let bbytes = boot.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bbytes[0], bbytes[1]]),
            ServerOpcodes::LfgBootPlayer as u16
        );
        let mut breader = WorldPacket::from_bytes(&bbytes[2..]);
        assert!(breader.read_bit().unwrap());
        assert!(!breader.read_bit().unwrap());
        assert!(breader.read_bit().unwrap());
        assert!(breader.read_bit().unwrap());
        let reason_len = breader.read_bits(8).unwrap() as usize;
        assert_eq!(reason_len, 3);
        assert_eq!(breader.read_packed_guid().unwrap(), boot.info.target);
        assert_eq!(breader.read_uint32().unwrap(), 2);
        assert_eq!(breader.read_uint32().unwrap(), 1);
        assert_eq!(breader.read_int32().unwrap(), 115);
        assert_eq!(breader.read_uint32().unwrap(), 3);
        assert_eq!(breader.read_bytes(reason_len).unwrap(), b"AFK");

        let offer = LfgOfferContinue { slot: 0x0100_00F2 };
        let obytes = offer.to_bytes();
        assert_eq!(
            u16::from_le_bytes([obytes[0], obytes[1]]),
            ServerOpcodes::LfgOfferContinue as u16
        );
        let mut oreader = WorldPacket::from_bytes(&obytes[2..]);
        assert_eq!(oreader.read_uint32().unwrap(), 0x0100_00F2);
    }
}
