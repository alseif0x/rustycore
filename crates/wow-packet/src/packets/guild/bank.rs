// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK 3.4.3 Guild Bank server wire packets (`GuildPackets.h`/`.cpp`):
//! - `SMSG_GUILD_BANK_QUERY_RESULTS` (`0x29DF`, `GuildPackets.cpp:612-651`)
//! - `SMSG_GUILD_BANK_LOG_QUERY_RESULTS` (`0x29E0`, `GuildPackets.cpp:805-841`)
//! - `SMSG_GUILD_BANK_TEXT_QUERY_RESULT` (`0x29E4`, `GuildPackets.cpp:848-858`)
//! - `SMSG_GUILD_MEMBER_DAILY_RESET` (`0x29E5`, `GuildPackets.h:578-584`)
//! - `SMSG_GUILD_EVENT_TAB_MODIFIED` (`0x29F5`, `GuildPackets.cpp:357-369`)
//! - `SMSG_GUILD_EVENT_TAB_TEXT_CHANGED` (`0x29F6`, `GuildPackets.cpp:371-376`)
//! - `SMSG_GUILD_EVENT_BANK_CONTENTS_CHANGED` (`0x29F8`, `GuildPackets.h:404-409`)

use wow_constants::ServerOpcodes;
use wow_core::ObjectGuid;

use crate::packets::item::ItemInstance;
use crate::{ServerPacket, WorldPacket};

/// C++ `WorldPackets::Item::ItemGemData` (`ItemPacketsCommon.cpp:233-238`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemGemDataWire {
    pub slot: u8,
    pub item: ItemInstance,
}

impl ItemGemDataWire {
    pub fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.slot);
        self.item.write(pkt);
    }
}

/// C++ `WorldPackets::Guild::GuildBankTabInfo` (`GuildPackets.cpp:622-631`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildBankTabInfoWire {
    pub tab_index: i32,
    pub name: String,
    pub icon: String,
}

/// C++ `WorldPackets::Guild::GuildBankItemInfo` (`GuildPackets.cpp:633-648`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildBankItemInfoWire {
    pub slot: i32,
    pub count: i32,
    pub enchantment_id: i32,
    pub charges: i32,
    pub on_use_enchantment_id: i32,
    pub flags: i32,
    pub item: ItemInstance,
    pub socket_enchant: Vec<ItemGemDataWire>,
    pub locked: bool,
}

/// C++ `WorldPackets::Guild::GuildBankQueryResults` (`0x29DF`, `GuildPackets.cpp:612-651`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildBankQueryResults {
    pub money: u64,
    pub tab: i32,
    pub withdrawals_remaining: i32,
    pub tab_info: Vec<GuildBankTabInfoWire>,
    pub item_info: Vec<GuildBankItemInfoWire>,
    pub full_update: bool,
}

impl ServerPacket for GuildBankQueryResults {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildBankQueryResults;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint64(self.money);
        pkt.write_int32(self.tab);
        pkt.write_int32(self.withdrawals_remaining);
        pkt.write_uint32(self.tab_info.len() as u32);
        pkt.write_uint32(self.item_info.len() as u32);
        pkt.write_bit(self.full_update);
        pkt.flush_bits();

        for tab in &self.tab_info {
            pkt.write_int32(tab.tab_index);
            pkt.write_bits(tab.name.len() as u32, 7);
            pkt.write_bits(tab.icon.len() as u32, 9);
            pkt.flush_bits();
            pkt.write_string(&tab.name);
            pkt.write_string(&tab.icon);
        }

        for item in &self.item_info {
            pkt.write_int32(item.slot);
            pkt.write_int32(item.count);
            pkt.write_int32(item.enchantment_id);
            pkt.write_int32(item.charges);
            pkt.write_int32(item.on_use_enchantment_id);
            pkt.write_int32(item.flags);
            item.item.write(pkt);
            let gem_count = item.socket_enchant.len().min(3);
            pkt.write_bits(gem_count as u32, 2);
            pkt.write_bit(item.locked);
            pkt.flush_bits();

            for gem in item.socket_enchant.iter().take(gem_count) {
                gem.write(pkt);
            }
        }
    }
}

/// C++ `WorldPackets::Guild::GuildBankLogEntry` (`GuildPackets.cpp:812-835`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildBankLogEntryWire {
    pub player_guid: ObjectGuid,
    pub time_offset: u32,
    pub entry_type: i8,
    pub money: Option<u64>,
    pub item_id: Option<i32>,
    pub count: Option<i32>,
    pub other_tab: Option<i8>,
}

/// C++ `WorldPackets::Guild::GuildBankLogQueryResults` (`0x29E0`, `GuildPackets.cpp:805-841`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildBankLogQueryResults {
    pub tab: i32,
    pub entries: Vec<GuildBankLogEntryWire>,
    pub weekly_bonus_money: Option<u64>,
}

impl ServerPacket for GuildBankLogQueryResults {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildBankLogQueryResults;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.tab);
        pkt.write_uint32(self.entries.len() as u32);
        pkt.write_bit(self.weekly_bonus_money.is_some());
        pkt.flush_bits();

        for entry in &self.entries {
            pkt.write_packed_guid(&entry.player_guid);
            pkt.write_uint32(entry.time_offset);
            pkt.write_int8(entry.entry_type);
            pkt.write_bit(entry.money.is_some());
            pkt.write_bit(entry.item_id.is_some());
            pkt.write_bit(entry.count.is_some());
            pkt.write_bit(entry.other_tab.is_some());
            pkt.flush_bits();

            if let Some(money) = entry.money {
                pkt.write_uint64(money);
            }
            if let Some(item_id) = entry.item_id {
                pkt.write_int32(item_id);
            }
            if let Some(count) = entry.count {
                pkt.write_int32(count);
            }
            if let Some(other_tab) = entry.other_tab {
                pkt.write_int8(other_tab);
            }
        }

        if let Some(weekly_bonus_money) = self.weekly_bonus_money {
            pkt.write_uint64(weekly_bonus_money);
        }
    }
}

/// C++ `WorldPackets::Guild::GuildBankTextQueryResult` (`0x29E4`, `GuildPackets.cpp:848-858`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildBankTextQueryResult {
    pub tab: i32,
    pub text: String,
}

impl ServerPacket for GuildBankTextQueryResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildBankTextQueryResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.tab);
        pkt.write_bits(self.text.len() as u32, 14);
        pkt.flush_bits();
        pkt.write_string(&self.text);
    }
}

/// C++ `WorldPackets::Guild::GuildEventTabModified` (`0x29F5`, `GuildPackets.cpp:357-369`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GuildEventTabModified {
    pub tab: i32,
    pub name: String,
    pub icon: String,
}

impl ServerPacket for GuildEventTabModified {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventTabModified;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.tab);
        pkt.write_bits(self.name.len() as u32, 7);
        pkt.write_bits(self.icon.len() as u32, 9);
        pkt.flush_bits();
        pkt.write_string(&self.name);
        pkt.write_string(&self.icon);
    }
}

/// C++ `WorldPackets::Guild::GuildEventTabTextChanged` (`0x29F6`, `GuildPackets.cpp:371-376`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuildEventTabTextChanged {
    pub tab: i32,
}

impl ServerPacket for GuildEventTabTextChanged {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventTabTextChanged;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.tab);
    }
}

/// C++ `WorldPackets::Guild::GuildMemberDailyReset` (`0x29E5`, `GuildPackets.h:578-584`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuildMemberDailyReset;

impl ServerPacket for GuildMemberDailyReset {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildMemberDailyReset;

    fn write(&self, _pkt: &mut WorldPacket) {}
}

/// C++ `WorldPackets::Guild::GuildEventBankContentsChanged` (`0x29F8`, `GuildPackets.h:404-409`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GuildEventBankContentsChanged;

impl ServerPacket for GuildEventBankContentsChanged {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildEventBankContentsChanged;

    fn write(&self, _pkt: &mut WorldPacket) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guild_bank_query_results_wire_layout_matches_cpp_343() {
        let pkt = GuildBankQueryResults {
            money: 123_456,
            tab: 1,
            withdrawals_remaining: -1,
            tab_info: vec![GuildBankTabInfoWire {
                tab_index: 0,
                name: "Flasks".into(),
                icon: "INV_Potion".into(),
            }],
            item_info: vec![GuildBankItemInfoWire {
                slot: 4,
                count: 20,
                enchantment_id: 3789,
                charges: 0,
                on_use_enchantment_id: 0,
                flags: 0,
                item: ItemInstance {
                    item_id: 46_377,
                    ..Default::default()
                },
                socket_enchant: vec![ItemGemDataWire {
                    slot: 0,
                    item: ItemInstance {
                        item_id: 40_111,
                        ..Default::default()
                    },
                }],
                locked: false,
            }],
            full_update: true,
        };
        let bytes = pkt.to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::GuildBankQueryResults as u16
        );
        let mut r = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(r.read_uint64().unwrap(), 123_456);
        assert_eq!(r.read_int32().unwrap(), 1);
        assert_eq!(r.read_int32().unwrap(), -1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert!(r.read_bit().unwrap());
        r.reset_bits();
        assert_eq!(r.read_int32().unwrap(), 0);
        let name_len = r.read_bits(7).unwrap() as usize;
        let icon_len = r.read_bits(9).unwrap() as usize;
        r.reset_bits();
        assert_eq!(r.read_string(name_len).unwrap(), "Flasks");
        assert_eq!(r.read_string(icon_len).unwrap(), "INV_Potion");
        assert_eq!(r.read_int32().unwrap(), 4);
        assert_eq!(r.read_int32().unwrap(), 20);
        assert_eq!(r.read_int32().unwrap(), 3789);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.read_int32().unwrap(), 46_377);
    }

    #[test]
    fn guild_bank_log_text_and_events_wire_layout_matches_cpp_343() {
        let player = ObjectGuid::create_player(1, 77);
        let log_bytes = GuildBankLogQueryResults {
            tab: 8,
            entries: vec![GuildBankLogEntryWire {
                player_guid: player,
                time_offset: 42,
                entry_type: 4,
                money: Some(50_000),
                item_id: None,
                count: None,
                other_tab: None,
            }],
            weekly_bonus_money: None,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([log_bytes[0], log_bytes[1]]),
            ServerOpcodes::GuildBankLogQueryResults as u16
        );
        let mut r = WorldPacket::from_bytes(&log_bytes[2..]);
        assert_eq!(r.read_int32().unwrap(), 8);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert!(!r.read_bit().unwrap());
        r.reset_bits();
        assert_eq!(r.read_packed_guid().unwrap(), player);
        assert_eq!(r.read_uint32().unwrap(), 42);
        assert_eq!(r.read_int8().unwrap(), 4);
        assert!(r.read_bit().unwrap());
        assert!(!r.read_bit().unwrap());
        assert!(!r.read_bit().unwrap());
        assert!(!r.read_bit().unwrap());
        r.reset_bits();
        assert_eq!(r.read_uint64().unwrap(), 50_000);

        let text_bytes = GuildBankTextQueryResult {
            tab: 0,
            text: "Raid mats".into(),
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([text_bytes[0], text_bytes[1]]),
            ServerOpcodes::GuildBankTextQueryResult as u16
        );

        let mod_bytes = GuildEventTabModified {
            tab: 1,
            name: "Gems".into(),
            icon: "INV_Jewel".into(),
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([mod_bytes[0], mod_bytes[1]]),
            ServerOpcodes::GuildEventTabModified as u16
        );

        let txt_evt = GuildEventTabTextChanged { tab: 2 }.to_bytes();
        assert_eq!(txt_evt.len(), 6);
        assert_eq!(
            u16::from_le_bytes([txt_evt[0], txt_evt[1]]),
            ServerOpcodes::GuildEventTabTextChanged as u16
        );

        let reset_bytes = GuildMemberDailyReset.to_bytes();
        assert_eq!(reset_bytes.len(), 2);
        assert_eq!(
            u16::from_le_bytes([reset_bytes[0], reset_bytes[1]]),
            ServerOpcodes::GuildMemberDailyReset as u16
        );

        let contents_bytes = GuildEventBankContentsChanged.to_bytes();
        assert_eq!(contents_bytes.len(), 2);
        assert_eq!(
            u16::from_le_bytes([contents_bytes[0], contents_bytes[1]]),
            ServerOpcodes::GuildEventBankContentsChanged as u16
        );
    }
}
