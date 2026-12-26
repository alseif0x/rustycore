// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Exact `3.4.3.54261` client-disassembly wire verification tests for:
//! - `SMSG_AUCTION_LIST_ITEMS_RESULT` (`0x2863`, reader `0x1406b7f20` + `0x14070b070`)
//! - `SMSG_AUCTION_LIST_OWNER_ITEMS_RESULT` (`0x287C`, reader `0x1406b7df0` + `0x14070b070`)
//! - `SMSG_AUCTION_LIST_BIDDER_ITEMS_RESULT` (`0x287D`, reader `0x1406b7df0` + `0x14070b070`)
//! - `SMSG_AUCTION_LIST_PENDING_SALES_RESULT` (`0x26F5`, reader `0x1406b8170` + `0x14070c6e0`)

use wow_constants::ServerOpcodes;
use wow_constants::mail::{mail_check_mask, mail_message_type, mail_stationery};
use wow_core::ObjectGuid;

use super::{
    AuctionBucketKey, AuctionItem, AuctionListBiddedItemsResult, AuctionListItemsResult,
    AuctionListOwnedItemsResult, AuctionListPendingSalesResult,
};
use crate::packets::item::{ItemBonuses, ItemInstance, ItemMod, ItemModList};
use crate::packets::mail::{MailItemEnchantData, MailItemGemData, MailListEntry};
use crate::{PacketError, ServerPacket, WorldPacket};

fn read_item_instance_54261(pkt: &mut WorldPacket) -> Result<ItemInstance, PacketError> {
    let item_id = pkt.read_int32()?;
    let random_properties_seed = pkt.read_int32()?;
    let random_properties_id = pkt.read_int32()?;
    let has_bonus = pkt.read_bit()?;
    pkt.reset_bits();
    let mod_count = pkt.read_bits(6)? as usize;
    pkt.reset_bits();
    let mut values = Vec::with_capacity(mod_count);
    for _ in 0..mod_count {
        let value = pkt.read_int32()?;
        let modifier_type = pkt.read_uint8()?;
        values.push(ItemMod::new(value, modifier_type));
    }
    let item_bonus = if has_bonus {
        let context = pkt.read_uint8()?;
        let bonus_len = pkt.read_uint32()? as usize;
        let mut bonus_list_ids = Vec::with_capacity(bonus_len);
        for _ in 0..bonus_len {
            bonus_list_ids.push(pkt.read_uint32()? as i32);
        }
        Some(ItemBonuses {
            context,
            bonus_list_ids,
        })
    } else {
        None
    };
    Ok(ItemInstance {
        item_id,
        random_properties_seed,
        random_properties_id,
        item_bonus,
        modifications: ItemModList { values },
    })
}

fn read_bucket_key_54261(pkt: &mut WorldPacket) -> Result<AuctionBucketKey, PacketError> {
    let item_id = pkt.read_bits(20)?;
    let has_species = pkt.read_bit()?;
    let item_level = pkt.read_bits(11)? as u16;
    let has_suffix = pkt.read_bit()?;
    pkt.reset_bits();
    let battle_pet_species_id = if has_species {
        Some(pkt.read_uint16()?)
    } else {
        None
    };
    let suffix_item_name_description_id = if has_suffix {
        Some(pkt.read_uint16()?)
    } else {
        None
    };
    Ok(AuctionBucketKey {
        item_id,
        item_level,
        battle_pet_species_id,
        suffix_item_name_description_id,
    })
}

/// Exact byte/bit mirror of `WowClassic.exe` `3.4.3.54261` sub-reader `0x14070b070`.
fn read_auction_item_54261(pkt: &mut WorldPacket) -> Result<AuctionItem, PacketError> {
    // 0x14070b0a4..0x14070b102: Byte 0 (has_item:1, enchants:4, gems:2, has_min_bid:1).
    let b0 = pkt.read_uint8()?;
    let has_item = b0 >= 0x80;
    let enchant_count = ((b0 << 1) >> 4) as usize;
    let gem_count = ((b0 << 5) >> 6) as usize;
    let has_min_bid = (b0 << 7) >= 0x80;

    // 0x14070b10d..0x14070b1f9: Byte 1 (+ conditional Byte 2 when !censor_bid_info).
    let b1 = pkt.read_uint8()?;
    let has_min_increment = b1 >= 0x80;
    let has_buyout_price = (b1 << 1) >= 0x80;
    let has_unit_price = (b1 << 2) >= 0x80;
    let censor_server_side_info = (b1 << 3) >= 0x80;
    let censor_bid_info = (b1 << 4) >= 0x80;
    let has_bucket_key = (b1 << 5) >= 0x80;
    let has_creator = (b1 << 6) >= 0x80;
    let (has_bidder, has_bid_amount) = if !censor_bid_info {
        let has_bidder = (b1 << 7) >= 0x80;
        let b2 = pkt.read_uint8()?;
        let has_bid_amount = (b2 >> 7) != 0;
        (has_bidder, has_bid_amount)
    } else {
        (false, false)
    };

    let item = if has_item {
        Some(read_item_instance_54261(pkt)?)
    } else {
        None
    };
    let count = pkt.read_int32()?;
    let charges = pkt.read_int32()?;
    let flags = pkt.read_int32()?;
    let auction_id = pkt.read_int32()?;
    let owner = pkt.read_packed_guid()?;
    let duration_left = pkt.read_int32()?;
    let delete_reason = pkt.read_uint8()?;

    let mut enchantments = Vec::with_capacity(enchant_count);
    for _ in 0..enchant_count {
        enchantments.push(MailItemEnchantData {
            id: pkt.read_int32()?,
            expiration: pkt.read_uint32()?,
            charges: pkt.read_int32()?,
            slot: pkt.read_uint8()?,
        });
    }
    let min_bid = if has_min_bid {
        Some(pkt.read_uint64()?)
    } else {
        None
    };
    let min_increment = if has_min_increment {
        Some(pkt.read_uint64()?)
    } else {
        None
    };
    let buyout_price = if has_buyout_price {
        Some(pkt.read_uint64()?)
    } else {
        None
    };
    let unit_price = if has_unit_price {
        Some(pkt.read_uint64()?)
    } else {
        None
    };
    let (item_guid, owner_account_id, end_time) = if !censor_server_side_info {
        (
            pkt.read_packed_guid()?,
            pkt.read_packed_guid()?,
            pkt.read_int32()?,
        )
    } else {
        (ObjectGuid::EMPTY, ObjectGuid::EMPTY, 0)
    };
    let creator = if has_creator {
        Some(pkt.read_packed_guid()?)
    } else {
        None
    };
    let (bidder, bid_amount) = if !censor_bid_info {
        let bidder = if has_bidder {
            Some(pkt.read_packed_guid()?)
        } else {
            None
        };
        let bid_amount = if has_bid_amount {
            Some(pkt.read_uint64()?)
        } else {
            None
        };
        (bidder, bid_amount)
    } else {
        (None, None)
    };
    let mut gems = Vec::with_capacity(gem_count);
    for _ in 0..gem_count {
        let slot = pkt.read_uint8()?;
        let gem_item = read_item_instance_54261(pkt)?;
        gems.push(MailItemGemData {
            slot,
            item: gem_item,
        });
    }
    let auction_bucket_key = if has_bucket_key {
        Some(read_bucket_key_54261(pkt)?)
    } else {
        None
    };

    Ok(AuctionItem {
        item,
        count,
        charges,
        flags,
        auction_id,
        owner,
        min_bid,
        min_increment,
        buyout_price,
        unit_price,
        duration_left,
        delete_reason,
        censor_server_side_info,
        censor_bid_info,
        item_guid,
        owner_account_id,
        end_time,
        bidder,
        bid_amount,
        enchantments,
        gems,
        auction_bucket_key,
        creator,
    })
}

fn sample_auction_item(censor_server: bool, censor_bid: bool) -> AuctionItem {
    let owner = ObjectGuid::create_player(1, 42);
    let bidder = ObjectGuid::create_player(1, 99);
    let creator = ObjectGuid::create_player(1, 77);
    let item_guid = ObjectGuid::create_item(1, 5005);
    AuctionItem {
        item: Some(ItemInstance {
            item_id: 33_470,
            random_properties_seed: 123,
            random_properties_id: 456,
            item_bonus: None,
            modifications: ItemModList::default(),
        }),
        count: 20,
        charges: 0,
        flags: 0,
        auction_id: 88,
        owner,
        min_bid: Some(1_000),
        min_increment: Some(500),
        buyout_price: Some(5_000),
        unit_price: None,
        duration_left: 43_200,
        delete_reason: 0,
        censor_server_side_info: censor_server,
        censor_bid_info: censor_bid,
        item_guid: if censor_server {
            ObjectGuid::EMPTY
        } else {
            item_guid
        },
        owner_account_id: ObjectGuid::EMPTY,
        end_time: if censor_server { 0 } else { 1_700_043_200 },
        bidder: (!censor_bid).then_some(bidder),
        bid_amount: (!censor_bid).then_some(1_500),
        enchantments: vec![MailItemEnchantData {
            id: 3789,
            expiration: 0,
            charges: 0,
            slot: 0,
        }],
        gems: vec![MailItemGemData {
            slot: 0,
            item: ItemInstance {
                item_id: 40_111,
                ..Default::default()
            },
        }],
        auction_bucket_key: Some(AuctionBucketKey {
            item_id: 33_470,
            item_level: 75,
            battle_pet_species_id: None,
            suffix_item_name_description_id: None,
        }),
        creator: Some(creator),
    }
}

#[test]
fn sms_auction_list_items_result_54261_exact_disasm_layout() {
    let item_uncensored_bid = sample_auction_item(true, false);
    let item_censored_bid = sample_auction_item(false, true);
    let pkt = AuctionListItemsResult {
        items: vec![item_uncensored_bid.clone(), item_censored_bid.clone()],
        total_count: 137,
        desired_delay: 150,
        only_usable: true,
        ..Default::default()
    };

    let bytes = pkt.to_bytes();
    let mut r = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        r.read_uint16().unwrap(),
        ServerOpcodes::AuctionListItemsResult as u16
    );
    assert_eq!(r.read_uint32().unwrap(), 2); // items.len()
    assert_eq!(r.read_uint32().unwrap(), 137); // total_count
    assert_eq!(r.read_uint32().unwrap(), 150); // desired_delay
    // Client 0x1406b7f20 reads 1 byte and executes `shr al, 7` for only_usable.
    let only_usable_byte = r.read_uint8().unwrap();
    assert_eq!(only_usable_byte, 0x80);
    assert_eq!(only_usable_byte >> 7, 1);

    let decoded_0 = read_auction_item_54261(&mut r).unwrap();
    let decoded_1 = read_auction_item_54261(&mut r).unwrap();
    assert_eq!(decoded_0, item_uncensored_bid);
    assert_eq!(decoded_1, item_censored_bid);
    assert_eq!(r.remaining(), 0);

    // Also verify only_usable = false encodes 0x00.
    let empty = AuctionListItemsResult {
        items: Vec::new(),
        total_count: 0,
        desired_delay: 0,
        only_usable: false,
        ..Default::default()
    };
    let eb = empty.to_bytes();
    assert_eq!(eb.len(), 2 + 4 + 4 + 4 + 1);
    assert_eq!(eb[14], 0x00);
}

#[test]
fn sms_auction_list_owner_and_bidder_results_54261_exact_disasm_layout() {
    let item = sample_auction_item(false, false);

    // Owner result (0x287C, reader 0x1406b7df0): count, total_count, desired_delay, items (NO bit byte!).
    let owner_pkt = AuctionListOwnedItemsResult {
        items: vec![item.clone()],
        total_count: 4,
        desired_delay: 100,
    };
    let owner_bytes = owner_pkt.to_bytes();
    let mut or = WorldPacket::from_bytes(&owner_bytes);
    assert_eq!(
        or.read_uint16().unwrap(),
        ServerOpcodes::AuctionListOwnerItemsResult as u16
    );
    assert_eq!(or.read_uint32().unwrap(), 1);
    assert_eq!(or.read_uint32().unwrap(), 4);
    assert_eq!(or.read_uint32().unwrap(), 100);
    assert_eq!(read_auction_item_54261(&mut or).unwrap(), item);
    assert_eq!(or.remaining(), 0);

    // Bidder result (0x287D, reader 0x1406b7df0): identical payload layout with opcode 0x287D!
    let bidder_pkt = AuctionListBiddedItemsResult {
        items: vec![item.clone()],
        total_count: 4,
        desired_delay: 100,
    };
    let bidder_bytes = bidder_pkt.to_bytes();
    assert_eq!(
        u16::from_le_bytes([bidder_bytes[0], bidder_bytes[1]]),
        ServerOpcodes::AuctionListBidderItemsResult as u16
    );
    assert_eq!(&bidder_bytes[2..], &owner_bytes[2..]);
}

#[test]
fn sms_auction_list_pending_sales_result_54261_exact_disasm_layout() {
    let entry = MailListEntry {
        mail_id: 900_001,
        sender_type: mail_message_type::MAIL_AUCTION,
        sender_character: ObjectGuid::EMPTY,
        alt_sender_id: 2, // Alliance AH
        cod: 0,
        stationery_id: mail_stationery::MAIL_STATIONERY_AUCTION,
        sent_money: 4_750,
        flags: (mail_check_mask::MAIL_CHECK_MASK_COPIED | mail_check_mask::MAIL_CHECK_MASK_HAS_BODY)
            as i32,
        days_left: 3600.0 / 86_400.0,
        mail_template_id: 0,
        subject: "33470:0:2:88:20:0:0:0:0:0:0".to_string(),
        body: "99:5000:5000:200:250:0".to_string(),
        attachments: Vec::new(),
    };
    let pkt = AuctionListPendingSalesResult {
        mails: vec![entry.clone()],
        total_num_records: 1,
    };

    let bytes = pkt.to_bytes();
    let mut r = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        r.read_uint16().unwrap(),
        ServerOpcodes::AuctionListPendingSalesResult as u16
    );
    // 0x1406b8170 header: count (u32), total_num_records (u32).
    assert_eq!(r.read_uint32().unwrap(), 1);
    assert_eq!(r.read_uint32().unwrap(), 1);

    // 0x14070c6e0 exact field-by-field verification!
    assert_eq!(r.read_uint64().unwrap(), 900_001); // [r14+0x00] mail_id
    assert_eq!(
        r.read_uint32().unwrap(),
        u32::from(mail_message_type::MAIL_AUCTION)
    ); // [r14+0x08] sender_type
    assert_eq!(r.read_uint64().unwrap(), 0); // [r14+0x10] cod
    assert_eq!(
        r.read_int32().unwrap(),
        mail_stationery::MAIL_STATIONERY_AUCTION
    ); // [r14+0x18] stationery_id
    assert_eq!(r.read_uint64().unwrap(), 4_750); // [r14+0x20] sent_money
    assert_eq!(r.read_int32().unwrap(), entry.flags); // [r14+0x28] flags
    assert!((r.read_float().unwrap() - entry.days_left).abs() < 1e-6); // [r14+0x2c] days_left
    assert_eq!(r.read_int32().unwrap(), 0); // [r14+0x30] mail_template_id
    assert_eq!(r.read_uint32().unwrap(), 0); // [r14+0x2080] attachments.len()
    // Jump table 0x14070c8f0 case 2 (MAIL_AUCTION) -> 0x14070c807 read_u32 alt_sender_id.
    assert_eq!(r.read_uint32().unwrap(), 2);

    // 0x14070c82b / 0x14070c843 / 0x14070c85a: 3 raw bytes encoding 8-bit subject_len + 13-bit body_len.
    let subj_len = r.read_uint8().unwrap() as usize;
    let body_hi = r.read_uint8().unwrap() as usize;
    let body_lo = r.read_uint8().unwrap() as usize;
    let body_len = (body_hi << 5) | (body_lo >> 3);
    assert_eq!(subj_len, entry.subject.len());
    assert_eq!(body_len, entry.body.len());

    // 0x14070c8b1 + 0x14070c8cb: raw strings (no NUL).
    assert_eq!(r.read_string(subj_len).unwrap(), entry.subject);
    assert_eq!(r.read_string(body_len).unwrap(), entry.body);
    assert_eq!(r.remaining(), 0);
}
