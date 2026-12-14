// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Mail packets matching C++ 3.4.3 `Server/Packets/MailPackets.{h,cpp}`
//! and `ItemPacketsCommon.cpp:224-238`.

use wow_constants::mail::mail_message_type;
use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::packets::item::ItemInstance;
use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};

// ── Shared wire types ────────────────────────────────────────────────────────

/// C++ `WorldPackets::Item::ItemEnchantData` (`ItemPacketsCommon.cpp:224-231`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MailItemEnchantData {
    pub id: i32,
    pub expiration: u32,
    pub charges: i32,
    pub slot: u8,
}

impl MailItemEnchantData {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.id);
        pkt.write_uint32(self.expiration);
        pkt.write_int32(self.charges);
        pkt.write_uint8(self.slot);
    }
}

/// C++ `WorldPackets::Item::ItemGemData` (`ItemPacketsCommon.cpp:233-238`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MailItemGemData {
    pub slot: u8,
    pub item: ItemInstance,
}

impl MailItemGemData {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.slot);
        self.item.write(pkt);
    }
}

/// C++ `WorldPackets::Mail::MailAttachedItem` (`MailPackets.cpp:58-79`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MailAttachedItem {
    pub position: u8,
    pub attach_id: u64,
    pub item: ItemInstance,
    pub count: i32,
    pub charges: i32,
    pub max_durability: u32,
    pub durability: i32,
    pub unlocked: bool,
    pub enchants: Vec<MailItemEnchantData>,
    pub gems: Vec<MailItemGemData>,
}

impl MailAttachedItem {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.position);
        pkt.write_uint64(self.attach_id);
        pkt.write_int32(self.count);
        pkt.write_int32(self.charges);
        pkt.write_uint32(self.max_durability);
        pkt.write_int32(self.durability);
        self.item.write(pkt);
        pkt.write_bits(self.enchants.len() as u32, 4);
        pkt.write_bits(self.gems.len() as u32, 2);
        pkt.write_bit(self.unlocked);
        pkt.flush_bits();

        for gem in &self.gems {
            gem.write(pkt);
        }
        for en in &self.enchants {
            en.write(pkt);
        }
    }
}

/// C++ `WorldPackets::Mail::MailListEntry` (`MailPackets.cpp:119-161`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MailListEntry {
    pub mail_id: u64,
    pub sender_type: u8,
    pub sender_character: ObjectGuid,
    pub alt_sender_id: u32,
    pub cod: u64,
    pub stationery_id: i32,
    pub sent_money: u64,
    pub flags: i32,
    pub days_left: f32,
    pub mail_template_id: i32,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<MailAttachedItem>,
}

impl MailListEntry {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.mail_id);
        pkt.write_uint32(u32::from(self.sender_type));
        pkt.write_uint64(self.cod);
        pkt.write_int32(self.stationery_id);
        pkt.write_uint64(self.sent_money);
        pkt.write_int32(self.flags);
        pkt.write_float(self.days_left);
        pkt.write_int32(self.mail_template_id);
        pkt.write_uint32(self.attachments.len() as u32);

        match self.sender_type {
            mail_message_type::MAIL_NORMAL => {
                pkt.write_packed_guid(&self.sender_character);
            }
            mail_message_type::MAIL_AUCTION
            | mail_message_type::MAIL_CREATURE
            | mail_message_type::MAIL_GAMEOBJECT
            | mail_message_type::MAIL_CALENDAR
            | mail_message_type::MAIL_BLACKMARKET
            | mail_message_type::MAIL_COMMERCE_AUCTION
            | mail_message_type::MAIL_AUCTION_2
            | mail_message_type::MAIL_ARTISANS_CONSORTIUM => {
                pkt.write_int32(self.alt_sender_id as i32);
            }
            _ => {}
        }

        pkt.write_bits(self.subject.len() as u32, 8);
        pkt.write_bits(self.body.len() as u32, 13);
        pkt.flush_bits();

        for att in &self.attachments {
            att.write(pkt);
        }
        pkt.write_string(&self.subject);
        pkt.write_string(&self.body);
    }
}

// ── Server Packets ───────────────────────────────────────────────────────────

/// C++ `WorldPackets::Mail::MailListResult` (`SMSG_MAIL_LIST_RESULT`, `MailPackets.cpp:168-177`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MailListResult {
    pub total_num_records: i32,
    pub mails: Vec<MailListEntry>,
}

impl ServerPacket for MailListResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::MailListResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.mails.len() as u32);
        pkt.write_int32(self.total_num_records);
        for mail in &self.mails {
            mail.write(pkt);
        }
    }
}

/// C++ `WorldPackets::Mail::MailCommandResult` (`SMSG_MAIL_COMMAND_RESULT`, `MailPackets.cpp:219-229`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MailCommandResult {
    pub mail_id: u64,
    pub command: i32,
    pub error_code: i32,
    pub bag_result: i32,
    pub attach_id: u64,
    pub qty_in_inventory: i32,
}

impl ServerPacket for MailCommandResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::MailCommandResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.mail_id);
        pkt.write_int32(self.command);
        pkt.write_int32(self.error_code);
        pkt.write_int32(self.bag_result);
        pkt.write_uint64(self.attach_id);
        pkt.write_int32(self.qty_in_inventory);
    }
}

/// C++ `WorldPackets::Mail::NotifyReceivedMail` (`SMSG_NOTIFY_RECEIVED_MAIL`, `MailPackets.cpp:300-305`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct NotifyReceivedMail {
    pub delay: f32,
}

impl ServerPacket for NotifyReceivedMail {
    const OPCODE: ServerOpcodes = ServerOpcodes::NotifyReceivedMail;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_float(self.delay);
    }
}

// ── Client Packets ───────────────────────────────────────────────────────────

/// C++ `WorldPackets::Mail::MailGetList` (`CMSG_MAIL_GET_LIST`, `MailPackets.cpp:163-166`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailGetList {
    pub mailbox: ObjectGuid,
}

impl ClientPacket for MailGetList {
    const OPCODE: ClientOpcodes = ClientOpcodes::MailGetList;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let mailbox = pkt.read_packed_guid()?;
        Ok(Self { mailbox })
    }
}

/// C++ `WorldPackets::Mail::SendMail::StructSendMail::MailAttachment` (`MailPackets.cpp:185-190`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendMailAttachment {
    pub attach_position: u8,
    pub item_guid: ObjectGuid,
}

/// C++ `WorldPackets::Mail::SendMail` (`CMSG_SEND_MAIL`, `MailPackets.cpp:192-211`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendMail {
    pub mailbox: ObjectGuid,
    pub stationery_id: i32,
    pub send_money: i64,
    pub cod: i64,
    pub target: String,
    pub subject: String,
    pub body: String,
    pub attachments: Vec<SendMailAttachment>,
}

impl ClientPacket for SendMail {
    const OPCODE: ClientOpcodes = ClientOpcodes::SendMail;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let mailbox = pkt.read_packed_guid()?;
        let stationery_id = pkt.read_int32()?;
        let send_money = pkt.read_int64()?;
        let cod = pkt.read_int64()?;

        let target_len = pkt.read_bits(9)? as usize;
        let subject_len = pkt.read_bits(9)? as usize;
        let body_len = pkt.read_bits(11)? as usize;
        let att_count = pkt.read_bits(5)? as usize;
        pkt.reset_bits();

        let target = pkt.read_string(target_len)?;
        let subject = pkt.read_string(subject_len)?;
        let body = pkt.read_string(body_len)?;

        let mut attachments = Vec::with_capacity(att_count);
        for _ in 0..att_count {
            let attach_position = pkt.read_uint8()?;
            let item_guid = pkt.read_packed_guid()?;
            attachments.push(SendMailAttachment {
                attach_position,
                item_guid,
            });
        }

        Ok(Self {
            mailbox,
            stationery_id,
            send_money,
            cod,
            target,
            subject,
            body,
            attachments,
        })
    }
}

/// C++ `WorldPackets::Mail::MailMarkAsRead` (`CMSG_MAIL_MARK_AS_READ`, `MailPackets.cpp:231-235`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailMarkAsRead {
    pub mailbox: ObjectGuid,
    pub mail_id: u64,
}

impl ClientPacket for MailMarkAsRead {
    const OPCODE: ClientOpcodes = ClientOpcodes::MailMarkAsRead;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let mailbox = pkt.read_packed_guid()?;
        let mail_id = pkt.read_uint64()?;
        Ok(Self { mailbox, mail_id })
    }
}

/// C++ `WorldPackets::Mail::MailDelete` (`CMSG_MAIL_DELETE`, `MailPackets.cpp:237-241`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailDelete {
    pub mail_id: u64,
    pub delete_reason: i32,
}

impl ClientPacket for MailDelete {
    const OPCODE: ClientOpcodes = ClientOpcodes::MailDelete;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let mail_id = pkt.read_uint64()?;
        let delete_reason = pkt.read_int32()?;
        Ok(Self {
            mail_id,
            delete_reason,
        })
    }
}

/// C++ `WorldPackets::Mail::MailReturnToSender` (`CMSG_MAIL_RETURN_TO_SENDER`, `MailPackets.cpp:213-217`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailReturnToSender {
    pub mail_id: u64,
    pub sender_guid: ObjectGuid,
}

impl ClientPacket for MailReturnToSender {
    const OPCODE: ClientOpcodes = ClientOpcodes::MailReturnToSender;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let mail_id = pkt.read_uint64()?;
        let sender_guid = pkt.read_packed_guid()?;
        Ok(Self {
            mail_id,
            sender_guid,
        })
    }
}

/// C++ `WorldPackets::Mail::MailTakeItem` (`CMSG_MAIL_TAKE_ITEM`, `MailPackets.cpp:243-248`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailTakeItem {
    pub mailbox: ObjectGuid,
    pub mail_id: u64,
    pub attach_id: u64,
}

impl ClientPacket for MailTakeItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::MailTakeItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let mailbox = pkt.read_packed_guid()?;
        let mail_id = pkt.read_uint64()?;
        let attach_id = pkt.read_uint64()?;
        Ok(Self {
            mailbox,
            mail_id,
            attach_id,
        })
    }
}

/// C++ `WorldPackets::Mail::MailTakeMoney` (`CMSG_MAIL_TAKE_MONEY`, `MailPackets.cpp:250-255`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailTakeMoney {
    pub mailbox: ObjectGuid,
    pub mail_id: u64,
    pub money: u64,
}

impl ClientPacket for MailTakeMoney {
    const OPCODE: ClientOpcodes = ClientOpcodes::MailTakeMoney;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let mailbox = pkt.read_packed_guid()?;
        let mail_id = pkt.read_uint64()?;
        let money = pkt.read_uint64()?;
        Ok(Self {
            mailbox,
            mail_id,
            money,
        })
    }
}

/// C++ `WorldPackets::Mail::MailCreateTextItem` (`CMSG_MAIL_CREATE_TEXT_ITEM`, `MailPackets.cpp:179-183`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailCreateTextItem {
    pub mailbox: ObjectGuid,
    pub mail_id: u64,
}

impl ClientPacket for MailCreateTextItem {
    const OPCODE: ClientOpcodes = ClientOpcodes::MailCreateTextItem;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let mailbox = pkt.read_packed_guid()?;
        let mail_id = pkt.read_uint64()?;
        Ok(Self { mailbox, mail_id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_constants::mail::{
        mail_check_mask, mail_response_result, mail_response_type, mail_stationery,
    };

    #[test]
    fn send_mail_client_packet_decodes_cpp_layout() {
        let mailbox = ObjectGuid::create_world_object(
            wow_core::guid::HighGuid::GameObject,
            0,
            1,
            0,
            0,
            144111,
            55,
        );
        let item_guid = ObjectGuid::create_item(1, 9001);
        let mut pkt = WorldPacket::new_empty();
        pkt.write_packed_guid(&mailbox);
        pkt.write_int32(mail_stationery::MAIL_STATIONERY_DEFAULT);
        pkt.write_int64(1500);
        pkt.write_int64(250);
        pkt.write_bits(6, 9); // "Arthas"
        pkt.write_bits(5, 9); // "Hello"
        pkt.write_bits(4, 11); // "Body"
        pkt.write_bits(1, 5);
        pkt.flush_bits();
        pkt.write_string("Arthas");
        pkt.write_string("Hello");
        pkt.write_string("Body");
        pkt.write_uint8(0);
        pkt.write_packed_guid(&item_guid);

        let mut reader = WorldPacket::from_bytes(pkt.data());
        let decoded = SendMail::read(&mut reader).expect("SendMail decode");
        assert_eq!(decoded.mailbox, mailbox);
        assert_eq!(
            decoded.stationery_id,
            mail_stationery::MAIL_STATIONERY_DEFAULT
        );
        assert_eq!(decoded.send_money, 1500);
        assert_eq!(decoded.cod, 250);
        assert_eq!(decoded.target, "Arthas");
        assert_eq!(decoded.subject, "Hello");
        assert_eq!(decoded.body, "Body");
        assert_eq!(decoded.attachments.len(), 1);
        assert_eq!(decoded.attachments[0].attach_position, 0);
        assert_eq!(decoded.attachments[0].item_guid, item_guid);
    }

    #[test]
    fn mail_list_result_command_result_and_notify_encode_cpp_layout() {
        let sender = ObjectGuid::create_player(1, 42);
        let list = MailListResult {
            total_num_records: 1,
            mails: vec![MailListEntry {
                mail_id: 77,
                sender_type: mail_message_type::MAIL_NORMAL,
                sender_character: sender,
                alt_sender_id: 0,
                cod: 500,
                stationery_id: mail_stationery::MAIL_STATIONERY_DEFAULT,
                sent_money: 1200,
                flags: mail_check_mask::MAIL_CHECK_MASK_HAS_BODY as i32,
                days_left: 29.5,
                mail_template_id: 0,
                subject: "Subj".into(),
                body: "Hello".into(),
                attachments: vec![MailAttachedItem {
                    position: 0,
                    attach_id: 9001,
                    item: ItemInstance {
                        item_id: 6948,
                        ..Default::default()
                    },
                    count: 1,
                    charges: 0,
                    max_durability: 0,
                    durability: 0,
                    unlocked: true,
                    enchants: vec![MailItemEnchantData {
                        id: 3789,
                        expiration: 0,
                        charges: 0,
                        slot: 0,
                    }],
                    gems: vec![],
                }],
            }],
        };
        let bytes = list.to_bytes();
        let mut r = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::MailListResult as u16
        );
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_int32().unwrap(), 1);
        assert_eq!(r.read_uint64().unwrap(), 77);
        assert_eq!(r.read_uint32().unwrap(), 0);
        assert_eq!(r.read_uint64().unwrap(), 500);
        assert_eq!(
            r.read_int32().unwrap(),
            mail_stationery::MAIL_STATIONERY_DEFAULT
        );
        assert_eq!(r.read_uint64().unwrap(), 1200);
        assert_eq!(
            r.read_int32().unwrap(),
            mail_check_mask::MAIL_CHECK_MASK_HAS_BODY as i32
        );
        assert!((r.read_float().unwrap() - 29.5).abs() < 1e-4);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_packed_guid().unwrap(), sender);
        assert_eq!(r.read_bits(8).unwrap(), 4);
        assert_eq!(r.read_bits(13).unwrap(), 5);
        r.reset_bits();
        assert_eq!(r.read_uint8().unwrap(), 0);
        assert_eq!(r.read_uint64().unwrap(), 9001);

        let cmd = MailCommandResult {
            mail_id: 77,
            command: mail_response_type::MAIL_ITEM_TAKEN,
            error_code: mail_response_result::MAIL_OK,
            bag_result: 0,
            attach_id: 9001,
            qty_in_inventory: 1,
        };
        let cmd_bytes = cmd.to_bytes();
        let mut cr = WorldPacket::from_bytes(&cmd_bytes);
        assert_eq!(
            cr.read_uint16().unwrap(),
            ServerOpcodes::MailCommandResult as u16
        );
        assert_eq!(cr.read_uint64().unwrap(), 77);
        assert_eq!(
            cr.read_int32().unwrap(),
            mail_response_type::MAIL_ITEM_TAKEN
        );
        assert_eq!(cr.read_int32().unwrap(), mail_response_result::MAIL_OK);
        assert_eq!(cr.read_int32().unwrap(), 0);
        assert_eq!(cr.read_uint64().unwrap(), 9001);
        assert_eq!(cr.read_int32().unwrap(), 1);

        let notify = NotifyReceivedMail { delay: 0.0 };
        let nb = notify.to_bytes();
        let mut nr = WorldPacket::from_bytes(&nb);
        assert_eq!(
            nr.read_uint16().unwrap(),
            ServerOpcodes::NotifyReceivedMail as u16
        );
        assert_eq!(nr.read_float().unwrap(), 0.0);
    }
}
