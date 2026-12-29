// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;
use wow_core::guid::HighGuid;

use super::*;
use crate::{ClientPacket, ServerPacket, WorldPacket};

fn client_pkt(opcode: ClientOpcodes, fill: impl FnOnce(&mut WorldPacket)) -> WorldPacket {
    let mut w = WorldPacket::new_empty();
    w.write_uint16(opcode as u16);
    fill(&mut w);
    let _ = w.read_uint16();
    w
}

#[test]
fn guild_client_packets_decode_exact_cpp_wire_layouts() {
    let guild_guid = ObjectGuid::create_guild(HighGuid::Guild, 1, 77);
    let player_guid = ObjectGuid::create_player(1, 42);

    // QueryGuildInfo
    let mut pkt = client_pkt(ClientOpcodes::QueryGuildInfo, |w| {
        w.write_packed_guid(&guild_guid);
        w.write_packed_guid(&player_guid);
    });
    let q = QueryGuildInfo::read(&mut pkt).unwrap();
    assert_eq!(q.guild_guid, guild_guid);
    assert_eq!(q.player_guid, player_guid);

    // GuildInviteByName with optional unused910
    let mut pkt = client_pkt(ClientOpcodes::GuildInviteByName, |w| {
        w.write_bits(6, 9);
        w.write_bit(true);
        w.flush_bits();
        w.write_string("Arthas");
        w.write_int32(99);
    });
    let inv = GuildInviteByName::read(&mut pkt).unwrap();
    assert_eq!(inv.name, "Arthas");
    assert_eq!(inv.unused_910, Some(99));

    // GuildSetMemberNote
    let mut pkt = client_pkt(ClientOpcodes::GuildSetMemberNote, |w| {
        w.write_packed_guid(&player_guid);
        w.write_bits(4, 8);
        w.write_bit(true);
        w.flush_bits();
        w.write_string("Tank");
    });
    let note = GuildSetMemberNote::read(&mut pkt).unwrap();
    assert_eq!(note.notee_guid, player_guid);
    assert_eq!(note.note, "Tank");
    assert!(note.is_public);

    // GuildAddRank (7-bit len, flush, i32 order, string)
    let mut pkt = client_pkt(ClientOpcodes::GuildAddRank, |w| {
        w.write_bits(6, 7);
        w.flush_bits();
        w.write_int32(5);
        w.write_string("Raider");
    });
    let add = GuildAddRank::read(&mut pkt).unwrap();
    assert_eq!(add.rank_order, 5);
    assert_eq!(add.name, "Raider");

    // GuildSetRankPermissions (3.4.3.54261: u32 rank_id, 6 tabs, old_flags before 7-bit name)
    assert_eq!(GUILD_BANK_MAX_TABS_WIRE, 6);
    let mut pkt = client_pkt(ClientOpcodes::GuildSetRankPermissions, |w| {
        w.write_uint32(1);
        w.write_int32(1);
        w.write_uint32(0x1234);
        w.write_uint32(500);
        for i in 0..GUILD_BANK_MAX_TABS_WIRE {
            w.write_uint32(i as u32);
            w.write_uint32((i * 10) as u32);
        }
        w.write_uint32(0x00FF);
        w.write_bits(7, 7);
        w.flush_bits();
        w.write_string("Officer");
    });
    let perm = GuildSetRankPermissions::read(&mut pkt).unwrap();
    assert_eq!(perm.rank_id, 1);
    assert_eq!(perm.rank_order, 1);
    assert_eq!(perm.flags, 0x1234);
    assert_eq!(perm.withdraw_gold_limit, 500);
    assert_eq!(perm.rank_name, "Officer");
    assert_eq!(perm.tab_withdraw_item_limit[5], 50);
    assert_eq!(perm.old_flags, 0x00FF);

    // StoreGuildBankItem with optional container slot
    let banker = ObjectGuid::create_player(1, 900);
    let mut pkt = client_pkt(ClientOpcodes::StoreGuildBankItem, |w| {
        w.write_packed_guid(&banker);
        w.write_uint8(2);
        w.write_uint8(14);
        w.write_uint8(3);
        w.write_bit(true);
        w.flush_bits();
        w.write_uint8(19);
    });
    let store = StoreGuildBankItem::read(&mut pkt).unwrap();
    assert_eq!(store.0.bank_tab, 2);
    assert_eq!(store.0.bank_slot, 14);
    assert_eq!(store.0.container_slot, Some(19));
}

#[test]
fn guild_server_packets_encode_exact_cpp_wire_layouts() {
    let guild_guid = ObjectGuid::create_guild(HighGuid::Guild, 1, 77);
    let player_guid = ObjectGuid::create_player(1, 42);
    let other_guid = ObjectGuid::create_player(1, 43);

    // QueryGuildInfoResponse (Some)
    let resp = QueryGuildInfoResponse {
        guild_guid,
        info: Some(GuildInfoData {
            guild_guid,
            virtual_realm_address: 0x0101_0001,
            guild_name: "Silver Hand".to_owned(),
            ranks: vec![GuildInfoRank {
                rank_id: 0,
                rank_order: 0,
                rank_name: "Guild Master".to_owned(),
            }],
            emblem_style: 1,
            emblem_color: 2,
            border_style: 3,
            border_color: 4,
            background_color: 5,
        }),
    };
    let mut reader = WorldPacket::from_bytes(&resp.to_bytes());
    assert_eq!(
        reader.read_uint16().unwrap(),
        ServerOpcodes::QueryGuildInfoResponse as u16
    );
    assert_eq!(reader.read_packed_guid().unwrap(), guild_guid);
    assert!(reader.read_bit().unwrap());
    assert_eq!(reader.read_packed_guid().unwrap(), guild_guid);
    assert_eq!(reader.read_uint32().unwrap(), 0x0101_0001);
    assert_eq!(reader.read_uint32().unwrap(), 1);
    for expected in [1u32, 2, 3, 4, 5] {
        assert_eq!(reader.read_uint32().unwrap(), expected);
    }
    let gname_len = reader.read_bits(7).unwrap() as usize;
    assert_eq!(reader.read_uint32().unwrap(), 0);
    assert_eq!(reader.read_uint32().unwrap(), 0);
    let rname_len = reader.read_bits(7).unwrap() as usize;
    assert_eq!(reader.read_string(rname_len).unwrap(), "Guild Master");
    assert_eq!(reader.read_string(gname_len).unwrap(), "Silver Hand");
    assert_eq!(reader.remaining(), 0);

    // GuildEventPlayerLeft (Removed == true)
    let left = GuildEventPlayerLeft {
        leaver_guid: other_guid,
        leaver_virtual_realm_address: 1,
        leaver_name: "Rookie".to_owned(),
        removed: true,
        remover_guid: player_guid,
        remover_virtual_realm_address: 1,
        remover_name: "Leader".to_owned(),
    };
    let mut reader = WorldPacket::from_bytes(&left.to_bytes());
    assert_eq!(
        reader.read_uint16().unwrap(),
        ServerOpcodes::GuildEventPlayerLeft as u16
    );
    assert!(reader.read_bit().unwrap());
    let leaver_len = reader.read_bits(6).unwrap() as usize;
    let remover_len = reader.read_bits(6).unwrap() as usize;
    assert_eq!(reader.read_packed_guid().unwrap(), player_guid);
    assert_eq!(reader.read_uint32().unwrap(), 1);
    assert_eq!(reader.read_string(remover_len).unwrap(), "Leader");
    assert_eq!(reader.read_packed_guid().unwrap(), other_guid);
    assert_eq!(reader.read_uint32().unwrap(), 1);
    assert_eq!(reader.read_string(leaver_len).unwrap(), "Rookie");
    assert_eq!(reader.remaining(), 0);

    // GuildRoster with 1 member
    let roster = GuildRoster {
        num_accounts: 1,
        create_date: 0x0102_0304,
        guild_flags: 0,
        welcome_text: "Hello!".to_owned(),
        info_text: "Info".to_owned(),
        member_data: vec![GuildRosterMemberData {
            guid: player_guid,
            rank_id: 0,
            area_id: 12,
            level: 80,
            class_id: 2,
            race_id: 1,
            name: "Arthas".to_owned(),
            note: "GM".to_owned(),
            officer_note: "Lead".to_owned(),
            ..Default::default()
        }],
    };
    let bytes = roster.to_bytes();
    let mut reader = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        reader.read_uint16().unwrap(),
        ServerOpcodes::GuildRoster as u16
    );
    assert_eq!(reader.read_int32().unwrap(), 1);
    assert_eq!(reader.read_uint32().unwrap(), 0x0102_0304);
    assert_eq!(reader.read_int32().unwrap(), 0);
    assert_eq!(reader.read_uint32().unwrap(), 1);
    let welcome_len = reader.read_bits(11).unwrap() as usize;
    let info_len = reader.read_bits(11).unwrap() as usize;

    assert_eq!(reader.read_packed_guid().unwrap(), player_guid);
    assert_eq!(reader.read_int32().unwrap(), 0);
    assert_eq!(reader.read_int32().unwrap(), 12);
    assert_eq!(reader.read_int32().unwrap(), 0);
    assert_eq!(reader.read_int32().unwrap(), 0);
    let _last_save = reader.read_float().unwrap();
    for _ in 0..2 {
        let _ = (
            reader.read_int32().unwrap(),
            reader.read_int32().unwrap(),
            reader.read_int32().unwrap(),
        );
    }
    assert_eq!(reader.read_uint32().unwrap(), 0);
    assert_eq!(reader.read_uint8().unwrap(), 0);
    assert_eq!(reader.read_uint8().unwrap(), 80);
    assert_eq!(reader.read_uint8().unwrap(), 2);
    assert_eq!(reader.read_uint8().unwrap(), 0);
    assert_eq!(reader.read_uint64().unwrap(), 0);
    assert_eq!(reader.read_uint8().unwrap(), 1);
    let name_len = reader.read_bits(6).unwrap() as usize;
    let note_len = reader.read_bits(8).unwrap() as usize;
    let officer_note_len = reader.read_bits(8).unwrap() as usize;
    assert!(!reader.read_bit().unwrap());
    assert!(!reader.read_bit().unwrap());

    // WotLK Classic 3.4.3.54261 reads member strings directly after the bit block
    // without a retail 12-byte DungeonScoreSummary.
    assert_eq!(reader.read_string(name_len).unwrap(), "Arthas");
    assert_eq!(reader.read_string(note_len).unwrap(), "GM");
    assert_eq!(reader.read_string(officer_note_len).unwrap(), "Lead");
    assert_eq!(reader.read_string(welcome_len).unwrap(), "Hello!");
    assert_eq!(reader.read_string(info_len).unwrap(), "Info");
    assert_eq!(reader.remaining(), 0);

    // GuildRanks (0x29C9) with 2 ranks: WotLK Classic 3.4.3.54261 reads 6 bank tab pairs per rank
    let ranks_pkt = GuildRanks {
        ranks: vec![
            GuildRankData {
                rank_id: 0,
                rank_order: 0,
                flags: 0x00DD_FFBF,
                withdraw_gold_limit: u32::MAX,
                tab_flags: [u32::MAX; GUILD_BANK_MAX_TABS_WIRE],
                tab_withdraw_item_limit: [u32::MAX; GUILD_BANK_MAX_TABS_WIRE],
                rank_name: "Guild Master".to_owned(),
            },
            GuildRankData {
                rank_id: 1,
                rank_order: 1,
                flags: 0x0011_FFFF,
                withdraw_gold_limit: 500,
                tab_flags: [1, 2, 3, 4, 5, 6],
                tab_withdraw_item_limit: [10, 20, 30, 40, 50, 60],
                rank_name: "Officer".to_owned(),
            },
        ],
    };
    let bytes = ranks_pkt.to_bytes();
    let mut reader = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        reader.read_uint16().unwrap(),
        ServerOpcodes::GuildRanks as u16
    );
    assert_eq!(reader.read_uint32().unwrap(), 2);
    for (expected_id, expected_order, expected_name) in
        [(0u8, 0i32, "Guild Master"), (1u8, 1i32, "Officer")]
    {
        assert_eq!(reader.read_uint8().unwrap(), expected_id);
        assert_eq!(reader.read_int32().unwrap(), expected_order);
        let _flags = reader.read_uint32().unwrap();
        let _withdraw_gold = reader.read_uint32().unwrap();
        for _ in 0..6 {
            let _tab_flags = reader.read_uint32().unwrap();
            let _tab_limit = reader.read_uint32().unwrap();
        }
        let name_len = reader.read_bits(7).unwrap() as usize;
        assert_eq!(reader.read_string(name_len).unwrap(), expected_name);
    }
    assert_eq!(reader.remaining(), 0);
}
