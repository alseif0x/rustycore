// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Auction House server packets matching C++ 3.4.3 `Server/Packets/AuctionHousePackets.{h,cpp}`.

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::packets::item::ItemInstance;
use crate::packets::mail::{MailItemEnchantData, MailItemGemData, MailListEntry};
use crate::{ServerPacket, WorldPacket};

#[cfg(test)]
mod list_54261;

/// C++ `WorldPackets::AuctionHouse::AuctionBucketKey` (`AuctionHousePackets.cpp:64-79`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AuctionBucketKey {
    pub item_id: u32,
    pub item_level: u16,
    pub battle_pet_species_id: Option<u16>,
    pub suffix_item_name_description_id: Option<u16>,
}

impl AuctionBucketKey {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.item_id, 20);
        pkt.write_bit(self.battle_pet_species_id.is_some());
        pkt.write_bits(u32::from(self.item_level), 11);
        pkt.write_bit(self.suffix_item_name_description_id.is_some());
        pkt.flush_bits();

        if let Some(species) = self.battle_pet_species_id {
            pkt.write_uint16(species);
        }
        if let Some(suffix) = self.suffix_item_name_description_id {
            pkt.write_uint16(suffix);
        }
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionItem` (`AuctionHousePackets.cpp:187-260`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionItem {
    pub item: Option<ItemInstance>,
    pub count: i32,
    pub charges: i32,
    pub flags: i32,
    pub auction_id: i32,
    pub owner: ObjectGuid,
    pub min_bid: Option<u64>,
    pub min_increment: Option<u64>,
    pub buyout_price: Option<u64>,
    pub unit_price: Option<u64>,
    pub duration_left: i32,
    pub delete_reason: u8,
    pub censor_server_side_info: bool,
    pub censor_bid_info: bool,
    pub item_guid: ObjectGuid,
    pub owner_account_id: ObjectGuid,
    pub end_time: i32,
    pub bidder: Option<ObjectGuid>,
    pub bid_amount: Option<u64>,
    pub enchantments: Vec<MailItemEnchantData>,
    pub gems: Vec<MailItemGemData>,
    pub auction_bucket_key: Option<AuctionBucketKey>,
    pub creator: Option<ObjectGuid>,
}

impl AuctionItem {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.item.is_some());
        pkt.write_bits(self.enchantments.len() as u32, 4);
        pkt.write_bits(self.gems.len() as u32, 2);
        pkt.write_bit(self.min_bid.is_some());
        pkt.write_bit(self.min_increment.is_some());
        pkt.write_bit(self.buyout_price.is_some());
        pkt.write_bit(self.unit_price.is_some());
        pkt.write_bit(self.censor_server_side_info);
        pkt.write_bit(self.censor_bid_info);
        pkt.write_bit(self.auction_bucket_key.is_some());
        pkt.write_bit(self.creator.is_some());
        if !self.censor_bid_info {
            pkt.write_bit(self.bidder.is_some());
            pkt.write_bit(self.bid_amount.is_some());
        }
        pkt.flush_bits();

        if let Some(ref item) = self.item {
            item.write(pkt);
        }

        pkt.write_int32(self.count);
        pkt.write_int32(self.charges);
        pkt.write_int32(self.flags);
        pkt.write_int32(self.auction_id);
        pkt.write_packed_guid(&self.owner);
        pkt.write_int32(self.duration_left);
        pkt.write_uint8(self.delete_reason);

        for enchant in &self.enchantments {
            enchant.write(pkt);
        }
        if let Some(min_bid) = self.min_bid {
            pkt.write_uint64(min_bid);
        }
        if let Some(min_inc) = self.min_increment {
            pkt.write_uint64(min_inc);
        }
        if let Some(buyout) = self.buyout_price {
            pkt.write_uint64(buyout);
        }
        if let Some(unit_price) = self.unit_price {
            pkt.write_uint64(unit_price);
        }
        if !self.censor_server_side_info {
            pkt.write_packed_guid(&self.item_guid);
            pkt.write_packed_guid(&self.owner_account_id);
            pkt.write_int32(self.end_time);
        }
        if let Some(ref creator) = self.creator {
            pkt.write_packed_guid(creator);
        }
        if !self.censor_bid_info {
            if let Some(ref bidder) = self.bidder {
                pkt.write_packed_guid(bidder);
            }
            if let Some(bid_amount) = self.bid_amount {
                pkt.write_uint64(bid_amount);
            }
        }
        for gem in &self.gems {
            gem.write(pkt);
        }
        if let Some(ref key) = self.auction_bucket_key {
            key.write(pkt);
        }
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionOwnerNotification` (`AuctionHousePackets.cpp:145-152`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionOwnerNotification {
    pub auction_id: i32,
    pub bid_amount: u64,
    pub item: ItemInstance,
}

impl AuctionOwnerNotification {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.auction_id);
        pkt.write_uint64(self.bid_amount);
        self.item.write(pkt);
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionBidderNotification` (`AuctionHousePackets.cpp:277-285`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionBidderNotification {
    pub auction_house_id: i32,
    pub auction_id: i32,
    pub bidder: ObjectGuid,
    pub item: ItemInstance,
}

impl AuctionBidderNotification {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.auction_house_id);
        pkt.write_int32(self.auction_id);
        pkt.write_packed_guid(&self.bidder);
        self.item.write(pkt);
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionCommandResult` (`SMSG_AUCTION_COMMAND_RESULT`, `AuctionHousePackets.cpp:542-554`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionCommandResult {
    pub auction_id: i32,
    pub command: i32,
    pub error_code: i32,
    pub bag_result: i32,
    pub guid: ObjectGuid,
    pub min_increment: u64,
    pub money: u64,
    pub desired_delay: u32,
}

impl ServerPacket for AuctionCommandResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionCommandResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.auction_id);
        pkt.write_int32(self.command);
        pkt.write_int32(self.error_code);
        pkt.write_int32(self.bag_result);
        pkt.write_packed_guid(&self.guid);
        pkt.write_uint64(self.min_increment);
        pkt.write_uint64(self.money);
        pkt.write_uint32(self.desired_delay);
    }
}

/// `SMSG_AUCTION_LIST_ITEMS_RESULT` (`0x2863`).
///
/// Exact `3.4.3.54261` client reader `0x1406b7f20` + `0x14070b070`:
/// `items.len() as u32`, `total_count: u32`, `desired_delay: u32`,
/// `only_usable: 1-bit` (MSB of 1 byte, `shr al, 7`), then each `AuctionItem`.
///
/// Legacy Retail 8.3+ struct fields (`unknown_830`, `list_type`, `has_more_results`,
/// `bucket_key`) are retained for source-compatibility with existing callers and
/// are intentionally NOT written on the `3.4.3.54261` wire.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionListItemsResult {
    pub items: Vec<AuctionItem>,
    pub unknown_830: u32,
    pub total_count: u32,
    pub desired_delay: u32,
    pub list_type: u8,
    pub has_more_results: bool,
    pub only_usable: bool,
    pub bucket_key: AuctionBucketKey,
}

impl ServerPacket for AuctionListItemsResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionListItemsResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.items.len() as u32);
        pkt.write_uint32(self.total_count);
        pkt.write_uint32(self.desired_delay);
        pkt.write_bit(self.only_usable);
        pkt.flush_bits();
        for item in &self.items {
            item.write(pkt);
        }
    }
}

/// Populated `SMSG_AUCTION_LIST_BIDDER_ITEMS_RESULT` (`0x287D`).
///
/// Exact `3.4.3.54261` client reader `0x1406b7df0` + `0x14070b070`:
/// `items.len() as u32`, `total_count: u32`, `desired_delay: u32`, then each `AuctionItem`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionListBiddedItemsResult {
    pub items: Vec<AuctionItem>,
    pub total_count: u32,
    pub desired_delay: u32,
}

impl ServerPacket for AuctionListBiddedItemsResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionListBidderItemsResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.items.len() as u32);
        pkt.write_uint32(self.total_count);
        pkt.write_uint32(self.desired_delay);
        for item in &self.items {
            item.write(pkt);
        }
    }
}

/// Populated `SMSG_AUCTION_LIST_OWNER_ITEMS_RESULT` (`0x287C`).
///
/// Exact `3.4.3.54261` client reader `0x1406b7df0` + `0x14070b070`:
/// `items.len() as u32`, `total_count: u32`, `desired_delay: u32`, then each `AuctionItem`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionListOwnedItemsResult {
    pub items: Vec<AuctionItem>,
    pub total_count: u32,
    pub desired_delay: u32,
}

impl ServerPacket for AuctionListOwnedItemsResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionListOwnerItemsResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.items.len() as u32);
        pkt.write_uint32(self.total_count);
        pkt.write_uint32(self.desired_delay);
        for item in &self.items {
            item.write(pkt);
        }
    }
}

/// Populated `SMSG_AUCTION_LIST_PENDING_SALES_RESULT` (`0x26F5`).
///
/// Exact `3.4.3.54261` client reader `0x1406b8170` + `0x14070c6e0`:
/// `mails.len() as u32`, `total_num_records: u32`, then each `MailListEntry`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AuctionListPendingSalesResult {
    pub mails: Vec<MailListEntry>,
    pub total_num_records: u32,
}

impl ServerPacket for AuctionListPendingSalesResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionListPendingSalesResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.mails.len() as u32);
        pkt.write_uint32(self.total_num_records);
        for mail in &self.mails {
            mail.write(pkt);
        }
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionReplicateResponse` (`SMSG_AUCTION_REPLICATE_RESPONSE`, `AuctionHousePackets.cpp:681-694`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionReplicateResponse {
    pub result: u32,
    pub desired_delay: u32,
    pub change_number_global: u32,
    pub change_number_cursor: u32,
    pub change_number_tombstone: u32,
    pub items: Vec<AuctionItem>,
}

impl ServerPacket for AuctionReplicateResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionReplicateResponse;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.result);
        pkt.write_uint32(self.desired_delay);
        pkt.write_uint32(self.change_number_global);
        pkt.write_uint32(self.change_number_cursor);
        pkt.write_uint32(self.change_number_tombstone);
        pkt.write_uint32(self.items.len() as u32);
        for item in &self.items {
            item.write(pkt);
        }
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionWonNotification` (`SMSG_AUCTION_WON_NOTIFICATION`, `AuctionHousePackets.cpp:696-701`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionWonNotification {
    pub info: AuctionBidderNotification,
}

impl ServerPacket for AuctionWonNotification {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionWonNotification;

    fn write(&self, pkt: &mut WorldPacket) {
        self.info.write(pkt);
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionOutbidNotification` (`SMSG_AUCTION_OUTBID_NOTIFICATION`, `AuctionHousePackets.cpp:663-670`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionOutbidNotification {
    pub info: AuctionBidderNotification,
    pub bid_amount: u64,
    pub min_increment: u64,
}

impl ServerPacket for AuctionOutbidNotification {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionOutbidNotification;

    fn write(&self, pkt: &mut WorldPacket) {
        self.info.write(pkt);
        pkt.write_uint64(self.bid_amount);
        pkt.write_uint64(self.min_increment);
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionClosedNotification` (`SMSG_AUCTION_CLOSED_NOTIFICATION`, `AuctionHousePackets.cpp:532-540`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AuctionClosedNotification {
    pub info: AuctionOwnerNotification,
    pub proceeds_mail_delay: f32,
    pub sold: bool,
}

impl ServerPacket for AuctionClosedNotification {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionClosedNotification;

    fn write(&self, pkt: &mut WorldPacket) {
        self.info.write(pkt);
        pkt.write_float(self.proceeds_mail_delay);
        pkt.write_bit(self.sold);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::AuctionHouse::AuctionOwnerBidNotification` (`SMSG_AUCTION_OWNER_BID_NOTIFICATION`, `AuctionHousePackets.cpp:672-679`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AuctionOwnerBidNotification {
    pub info: AuctionOwnerNotification,
    pub min_increment: u64,
    pub bidder: ObjectGuid,
}

impl ServerPacket for AuctionOwnerBidNotification {
    const OPCODE: ServerOpcodes = ServerOpcodes::AuctionOwnerBidNotification;

    fn write(&self, pkt: &mut WorldPacket) {
        self.info.write(pkt);
        pkt.write_uint64(self.min_increment);
        pkt.write_packed_guid(&self.bidder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_constants::auction::{AuctionCommandLikeCpp, AuctionResultLikeCpp};

    #[test]
    fn auction_command_result_and_notifications_encode_cpp_layout() {
        let cmd = AuctionCommandResult {
            auction_id: 42,
            command: AuctionCommandLikeCpp::PlaceBid as i32,
            error_code: AuctionResultLikeCpp::Ok as i32,
            bag_result: 0,
            guid: ObjectGuid::EMPTY,
            min_increment: 500,
            money: 10_000,
            desired_delay: 150,
        };
        let bytes = cmd.to_bytes();
        let mut r = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::AuctionCommandResult as u16
        );
        assert_eq!(r.read_int32().unwrap(), 42);
        assert_eq!(
            r.read_int32().unwrap(),
            AuctionCommandLikeCpp::PlaceBid as i32
        );
        assert_eq!(r.read_int32().unwrap(), AuctionResultLikeCpp::Ok as i32);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
        assert_eq!(r.read_uint64().unwrap(), 500);
        assert_eq!(r.read_uint64().unwrap(), 10_000);
        assert_eq!(r.read_uint32().unwrap(), 150);

        let owner = ObjectGuid::create_player(1, 9);
        let rep = AuctionReplicateResponse {
            result: 0,
            desired_delay: 300,
            change_number_global: 1,
            change_number_cursor: 1,
            change_number_tombstone: 0,
            items: vec![AuctionItem {
                item: Some(ItemInstance {
                    item_id: 2589,
                    ..Default::default()
                }),
                count: 20,
                auction_id: 42,
                owner,
                min_bid: Some(1_000),
                buyout_price: Some(5_000),
                duration_left: 43_200,
                censor_server_side_info: true,
                censor_bid_info: true,
                ..Default::default()
            }],
        };
        let rep_bytes = rep.to_bytes();
        let mut rr = WorldPacket::from_bytes(&rep_bytes);
        assert_eq!(
            rr.read_uint16().unwrap(),
            ServerOpcodes::AuctionReplicateResponse as u16
        );
        assert_eq!(rr.read_uint32().unwrap(), 0);
        assert_eq!(rr.read_uint32().unwrap(), 300);
        assert_eq!(rr.read_uint32().unwrap(), 1);
        assert_eq!(rr.read_uint32().unwrap(), 1);
        assert_eq!(rr.read_uint32().unwrap(), 0);
        assert_eq!(rr.read_uint32().unwrap(), 1);
    }
}
