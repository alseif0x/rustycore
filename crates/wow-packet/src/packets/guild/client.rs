// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Client-to-server guild packets (`GuildPackets.cpp`, WotLK Classic 3.4.3).

use wow_constants::ClientOpcodes;
use wow_core::ObjectGuid;

use crate::{ClientPacket, PacketError, WorldPacket};

/// Wire-level bank tab slot count per guild rank in WotLK Classic `3.4.3.54261`.
///
/// Intentional 3.4.3.54261 wire-parity departure from `woltk-trinity-legacy`
/// `Guild.h:53` (`GUILD_BANK_MAX_TABS = 8`): `WowClassic.exe 3.4.3.54261`
/// reads/writes **6** `(tab_flags, tab_withdraw_item_limit)` pairs in both
/// `SMSG_GUILD_RANKS` (`0x29C9`, `0x14073b759: mov r14d, 0x6`) and
/// `CMSG_GUILD_SET_RANK_PERMISSIONS` (`0x3067`, `0x14075b60a: mov esi, 0x6`),
/// and clamps `GetGuildBankTabPermissions` to `6` (`0x141c23c69: cmp r9d, 0x6`).
/// Internal storage in `wow_social::guild::GUILD_BANK_MAX_TABS` remains `8`.
pub const GUILD_BANK_MAX_TABS_WIRE: usize = 6;

/// `CMSG_QUERY_GUILD_INFO` (`GuildPackets.cpp:20-24`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueryGuildInfo {
    pub guild_guid: ObjectGuid,
    pub player_guid: ObjectGuid,
}

impl ClientPacket for QueryGuildInfo {
    const OPCODE: ClientOpcodes = ClientOpcodes::QueryGuildInfo;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let guild_guid = pkt.read_packed_guid()?;
        let player_guid = pkt.read_packed_guid()?;
        Ok(Self {
            guild_guid,
            player_guid,
        })
    }
}

/// `CMSG_GUILD_GET_ROSTER` (empty body).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildGetRoster;

impl ClientPacket for GuildGetRoster {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildGetRoster;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// `CMSG_GUILD_LEAVE` (empty body).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildLeave;

impl ClientPacket for GuildLeave {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildLeave;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// `CMSG_GUILD_DELETE` (empty body).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildDelete;

impl ClientPacket for GuildDelete {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildDelete;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// `CMSG_GUILD_AUTO_DECLINE_INVITATION` (empty body).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildAutoDeclineInvitation;

impl ClientPacket for GuildAutoDeclineInvitation {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildAutoDeclineInvitation;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// `CMSG_GUILD_EVENT_LOG_QUERY` (empty body).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildEventLogQuery;

impl ClientPacket for GuildEventLogQuery {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildEventLogQuery;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// `CMSG_GUILD_PERMISSIONS_QUERY` (empty body).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GuildPermissionsQuery;

impl ClientPacket for GuildPermissionsQuery {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildPermissionsQuery;

    fn read(_pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self)
    }
}

/// `CMSG_GUILD_GET_RANKS` (`GuildPackets.cpp:419-422`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildGetRanks {
    pub guild_guid: ObjectGuid,
}

impl ClientPacket for GuildGetRanks {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildGetRanks;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            guild_guid: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_GUILD_INVITE_BY_NAME` (`GuildPackets.cpp:117-127`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildInviteByName {
    pub name: String,
    pub unused_910: Option<i32>,
}

impl ClientPacket for GuildInviteByName {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildInviteByName;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let name_len = pkt.read_bits(9)? as usize;
        let has_unused = pkt.read_bit()?;
        let name = pkt.read_string(name_len)?;
        let unused_910 = if has_unused {
            Some(pkt.read_int32()?)
        } else {
            None
        };
        Ok(Self { name, unused_910 })
    }
}

/// `CMSG_GUILD_OFFICER_REMOVE_MEMBER` (`GuildPackets.cpp:493-496`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildOfficerRemoveMember {
    pub removee: ObjectGuid,
}

impl ClientPacket for GuildOfficerRemoveMember {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildOfficerRemoveMember;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            removee: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_GUILD_PROMOTE_MEMBER` (`GuildPackets.cpp:488-491`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildPromoteMember {
    pub promotee: ObjectGuid,
}

impl ClientPacket for GuildPromoteMember {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildPromoteMember;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            promotee: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_GUILD_DEMOTE_MEMBER` (`GuildPackets.cpp:483-486`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildDemoteMember {
    pub demotee: ObjectGuid,
}

impl ClientPacket for GuildDemoteMember {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildDemoteMember;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            demotee: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_GUILD_ASSIGN_MEMBER_RANK` (`GuildPackets.cpp:408-412`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildAssignMemberRank {
    pub member: ObjectGuid,
    pub rank_order: i32,
}

impl ClientPacket for GuildAssignMemberRank {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildAssignMemberRank;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let member = pkt.read_packed_guid()?;
        let rank_order = pkt.read_int32()?;
        Ok(Self { member, rank_order })
    }
}

/// `CMSG_GUILD_SET_GUILD_MASTER` (`GuildPackets.cpp:913-917`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildSetGuildMaster {
    pub new_master_name: String,
}

impl ClientPacket for GuildSetGuildMaster {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildSetGuildMaster;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let len = pkt.read_bits(9)? as usize;
        Ok(Self {
            new_master_name: pkt.read_string(len)?,
        })
    }
}

/// `CMSG_GUILD_UPDATE_MOTD_TEXT` (`GuildPackets.cpp:93-97`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildUpdateMotdText {
    pub motd_text: String,
}

impl ClientPacket for GuildUpdateMotdText {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildUpdateMotdText;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let len = pkt.read_bits(11)? as usize;
        Ok(Self {
            motd_text: pkt.read_string(len)?,
        })
    }
}

/// `CMSG_GUILD_UPDATE_INFO_TEXT` (`GuildPackets.cpp:452-456`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildUpdateInfoText {
    pub info_text: String,
}

impl ClientPacket for GuildUpdateInfoText {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildUpdateInfoText;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let len = pkt.read_bits(11)? as usize;
        Ok(Self {
            info_text: pkt.read_string(len)?,
        })
    }
}

/// `CMSG_GUILD_SET_MEMBER_NOTE` (`GuildPackets.cpp:458-466`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildSetMemberNote {
    pub notee_guid: ObjectGuid,
    pub note: String,
    pub is_public: bool,
}

impl ClientPacket for GuildSetMemberNote {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildSetMemberNote;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let notee_guid = pkt.read_packed_guid()?;
        let note_len = pkt.read_bits(8)? as usize;
        let is_public = pkt.read_bit()?;
        let note = pkt.read_string(note_len)?;
        Ok(Self {
            notee_guid,
            note,
            is_public,
        })
    }
}

/// `CMSG_GUILD_ADD_RANK` (`GuildPackets.cpp:399-406`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildAddRank {
    pub name: String,
    pub rank_order: i32,
}

impl ClientPacket for GuildAddRank {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildAddRank;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let name_len = pkt.read_bits(7)? as usize;
        let rank_order = pkt.read_int32()?;
        let name = pkt.read_string(name_len)?;
        Ok(Self { name, rank_order })
    }
}

/// `CMSG_GUILD_DELETE_RANK` (`GuildPackets.cpp:414-417`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildDeleteRank {
    pub rank_order: i32,
}

impl ClientPacket for GuildDeleteRank {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildDeleteRank;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            rank_order: pkt.read_int32()?,
        })
    }
}

/// `CMSG_GUILD_SHIFT_RANK` (`GuildPackets.cpp:446-450`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildShiftRank {
    pub rank_order: i32,
    pub shift_up: bool,
}

impl ClientPacket for GuildShiftRank {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildShiftRank;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let rank_order = pkt.read_int32()?;
        let shift_up = pkt.read_bit()?;
        Ok(Self {
            rank_order,
            shift_up,
        })
    }
}

/// `CMSG_GUILD_SET_RANK_PERMISSIONS` (`0x3067`, `GuildPackets.cpp:318-337`).
///
/// Intentional 3.4.3.54261 wire-parity departure from `woltk-trinity-legacy`
/// `GuildPackets.cpp:318-337`: `WowClassic.exe 3.4.3.54261` (`0x14075b5b0..0x14075b6a3`)
/// writes `rank_id` as `u32` (`0x14075b5dd`), `rank_order: i32`, `flags: u32`,
/// `withdraw_gold_limit: u32`, **6** `(tab_flags, tab_withdraw_item_limit)` pairs
/// (`0x14075b60a: mov esi, 0x6`), `old_flags: u32` **before** (`0x14075b635`) the
/// 7-bit `rank_name` length (`0x14075b665` -> `0x140758d20`) + `flush_bits` + bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildSetRankPermissions {
    pub rank_id: u32,
    pub rank_order: i32,
    pub flags: u32,
    pub withdraw_gold_limit: u32,
    pub tab_flags: [u32; GUILD_BANK_MAX_TABS_WIRE],
    pub tab_withdraw_item_limit: [u32; GUILD_BANK_MAX_TABS_WIRE],
    pub rank_name: String,
    pub old_flags: u32,
}

impl ClientPacket for GuildSetRankPermissions {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildSetRankPermissions;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let rank_id = pkt.read_uint32()?;
        let rank_order = pkt.read_int32()?;
        let flags = pkt.read_uint32()?;
        let withdraw_gold_limit = pkt.read_uint32()?;
        let mut tab_flags = [0u32; GUILD_BANK_MAX_TABS_WIRE];
        let mut tab_withdraw_item_limit = [0u32; GUILD_BANK_MAX_TABS_WIRE];
        for i in 0..GUILD_BANK_MAX_TABS_WIRE {
            tab_flags[i] = pkt.read_uint32()?;
            tab_withdraw_item_limit[i] = pkt.read_uint32()?;
        }
        let old_flags = pkt.read_uint32()?;
        let rank_name_len = pkt.read_bits(7)? as usize;
        let rank_name = pkt.read_string(rank_name_len)?;
        Ok(Self {
            rank_id,
            rank_order,
            flags,
            withdraw_gold_limit,
            tab_flags,
            tab_withdraw_item_limit,
            rank_name,
            old_flags,
        })
    }
}

/// `CMSG_SAVE_GUILD_EMBLEM` (`GuildPackets.cpp:936-944`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SaveGuildEmblem {
    pub vendor: ObjectGuid,
    pub style: i32,
    pub color: i32,
    pub border_style: i32,
    pub border_color: i32,
    pub background_color: i32,
}

impl ClientPacket for SaveGuildEmblem {
    const OPCODE: ClientOpcodes = ClientOpcodes::SaveGuildEmblem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            vendor: pkt.read_packed_guid()?,
            style: pkt.read_int32()?,
            color: pkt.read_int32()?,
            border_style: pkt.read_int32()?,
            border_color: pkt.read_int32()?,
            background_color: pkt.read_int32()?,
        })
    }
}

/// `CMSG_GUILD_CHANGE_NAME_REQUEST` (`GuildPackets.cpp:498-502`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuildChangeNameRequest {
    pub new_name: String,
}

impl ClientPacket for GuildChangeNameRequest {
    const OPCODE: ClientOpcodes = ClientOpcodes::GuildChangeNameRequest;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let len = pkt.read_bits(7)? as usize;
        Ok(Self {
            new_name: pkt.read_string(len)?,
        })
    }
}

/// Shared payload shape for `StoreGuildBankItem` and `SwapItemWithGuildBankItem`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildBankContainerSlotMove {
    pub banker: ObjectGuid,
    pub bank_tab: u8,
    pub bank_slot: u8,
    pub container_item_slot: u8,
    pub container_slot: Option<u8>,
}

fn read_container_slot_move(
    pkt: &mut WorldPacket,
) -> Result<GuildBankContainerSlotMove, PacketError> {
    let banker = pkt.read_packed_guid()?;
    let bank_tab = pkt.read_uint8()?;
    let bank_slot = pkt.read_uint8()?;
    let container_item_slot = pkt.read_uint8()?;
    let has_container_slot = pkt.read_bit()?;
    let container_slot = if has_container_slot {
        Some(pkt.read_uint8()?)
    } else {
        None
    };
    Ok(GuildBankContainerSlotMove {
        banker,
        bank_tab,
        bank_slot,
        container_item_slot,
        container_slot,
    })
}

/// `CMSG_STORE_GUILD_BANK_ITEM` (`GuildPackets.cpp:667-679`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoreGuildBankItem(pub GuildBankContainerSlotMove);

impl ClientPacket for StoreGuildBankItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::StoreGuildBankItem;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self(read_container_slot_move(pkt)?))
    }
}

/// `CMSG_SWAP_ITEM_WITH_GUILD_BANK_ITEM` (`GuildPackets.cpp:681-693`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SwapItemWithGuildBankItem(pub GuildBankContainerSlotMove);

impl ClientPacket for SwapItemWithGuildBankItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::SwapItemWithGuildBankItem;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self(read_container_slot_move(pkt)?))
    }
}

/// `CMSG_SWAP_GUILD_BANK_ITEM_WITH_GUILD_BANK_ITEM` (`GuildPackets.cpp:695-702`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SwapGuildBankItemWithGuildBankItem {
    pub banker: ObjectGuid,
    pub bank_tab: [u8; 2],
    pub bank_slot: [u8; 2],
}

impl ClientPacket for SwapGuildBankItemWithGuildBankItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::SwapGuildBankItemWithGuildBankItem;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let banker = pkt.read_packed_guid()?;
        let t0 = pkt.read_uint8()?;
        let s0 = pkt.read_uint8()?;
        let t1 = pkt.read_uint8()?;
        let s1 = pkt.read_uint8()?;
        Ok(Self {
            banker,
            bank_tab: [t0, t1],
            bank_slot: [s0, s1],
        })
    }
}

/// `CMSG_MOVE_GUILD_BANK_ITEM` (`GuildPackets.cpp:704-711`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MoveGuildBankItem {
    pub banker: ObjectGuid,
    pub bank_tab: u8,
    pub bank_slot: u8,
    pub bank_tab1: u8,
    pub bank_slot1: u8,
}

impl ClientPacket for MoveGuildBankItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::MoveGuildBankItem;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            banker: pkt.read_packed_guid()?,
            bank_tab: pkt.read_uint8()?,
            bank_slot: pkt.read_uint8()?,
            bank_tab1: pkt.read_uint8()?,
            bank_slot1: pkt.read_uint8()?,
        })
    }
}

/// Shared payload shape for `MergeItemWithGuildBankItem`, `SplitItemToGuildBank`,
/// `MergeGuildBankItemWithItem`, and `SplitGuildBankItemToInventory`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildBankContainerStackMove {
    pub banker: ObjectGuid,
    pub bank_tab: u8,
    pub bank_slot: u8,
    pub container_item_slot: u8,
    pub stack_count: u32,
    pub container_slot: Option<u8>,
}

fn read_container_stack_move(
    pkt: &mut WorldPacket,
) -> Result<GuildBankContainerStackMove, PacketError> {
    let banker = pkt.read_packed_guid()?;
    let bank_tab = pkt.read_uint8()?;
    let bank_slot = pkt.read_uint8()?;
    let container_item_slot = pkt.read_uint8()?;
    let stack_count = pkt.read_uint32()?;
    let has_container_slot = pkt.read_bit()?;
    let container_slot = if has_container_slot {
        Some(pkt.read_uint8()?)
    } else {
        None
    };
    Ok(GuildBankContainerStackMove {
        banker,
        bank_tab,
        bank_slot,
        container_item_slot,
        stack_count,
        container_slot,
    })
}

/// `CMSG_MERGE_ITEM_WITH_GUILD_BANK_ITEM` (`GuildPackets.cpp:713-726`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MergeItemWithGuildBankItem(pub GuildBankContainerStackMove);

impl ClientPacket for MergeItemWithGuildBankItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::MergeItemWithGuildBankItem;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self(read_container_stack_move(pkt)?))
    }
}

/// `CMSG_SPLIT_ITEM_TO_GUILD_BANK` (`GuildPackets.cpp:728-741`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SplitItemToGuildBank(pub GuildBankContainerStackMove);

impl ClientPacket for SplitItemToGuildBank {
    const OPCODE: ClientOpcodes = ClientOpcodes::SplitItemToGuildBank;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self(read_container_stack_move(pkt)?))
    }
}

/// `CMSG_MERGE_GUILD_BANK_ITEM_WITH_ITEM` (`GuildPackets.cpp:743-756`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MergeGuildBankItemWithItem(pub GuildBankContainerStackMove);

impl ClientPacket for MergeGuildBankItemWithItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::MergeGuildBankItemWithItem;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self(read_container_stack_move(pkt)?))
    }
}

/// `CMSG_SPLIT_GUILD_BANK_ITEM_TO_INVENTORY` (`GuildPackets.cpp:758-771`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SplitGuildBankItemToInventory(pub GuildBankContainerStackMove);

impl ClientPacket for SplitGuildBankItemToInventory {
    const OPCODE: ClientOpcodes = ClientOpcodes::SplitGuildBankItemToInventory;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self(read_container_stack_move(pkt)?))
    }
}

/// Shared payload shape for `MergeGuildBankItemWithGuildBankItem` and `SplitGuildBankItem`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuildBankTabStackMove {
    pub banker: ObjectGuid,
    pub bank_tab: u8,
    pub bank_slot: u8,
    pub bank_tab1: u8,
    pub bank_slot1: u8,
    pub stack_count: u32,
}

fn read_tab_stack_move(pkt: &mut WorldPacket) -> Result<GuildBankTabStackMove, PacketError> {
    Ok(GuildBankTabStackMove {
        banker: pkt.read_packed_guid()?,
        bank_tab: pkt.read_uint8()?,
        bank_slot: pkt.read_uint8()?,
        bank_tab1: pkt.read_uint8()?,
        bank_slot1: pkt.read_uint8()?,
        stack_count: pkt.read_uint32()?,
    })
}

/// `CMSG_MERGE_GUILD_BANK_ITEM_WITH_GUILD_BANK_ITEM` (`GuildPackets.cpp:780-788`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MergeGuildBankItemWithGuildBankItem(pub GuildBankTabStackMove);

impl ClientPacket for MergeGuildBankItemWithGuildBankItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::MergeGuildBankItemWithGuildBankItem;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self(read_tab_stack_move(pkt)?))
    }
}

/// `CMSG_SPLIT_GUILD_BANK_ITEM` (`GuildPackets.cpp:790-798`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SplitGuildBankItem(pub GuildBankTabStackMove);

impl ClientPacket for SplitGuildBankItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::SplitGuildBankItem;
    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self(read_tab_stack_move(pkt)?))
    }
}
