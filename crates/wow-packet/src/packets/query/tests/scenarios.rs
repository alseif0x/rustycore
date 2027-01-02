//! Query packet regressions.
//!
//! Moved out of query.rs under #685; every test is unchanged.

use super::*;

#[test]
fn query_creature_response_not_found() {
    let resp = QueryCreatureResponse {
        creature_id: 12345,
        allow: false,
        stats: None,
    };
    let bytes = resp.to_bytes();
    // opcode(2) + creature_id(4) + bit(allow=false, flushed to 1 byte) = 7
    assert_eq!(bytes.len(), 7);
}

#[test]
fn query_corpse_location_reads_packed_player_guid_like_cpp() {
    let player = ObjectGuid::create_player(1, 0xAABB_CCDD);
    let mut w = WorldPacket::new_empty();
    w.write_uint16(ClientOpcodes::QueryCorpseLocationFromClient as u16);
    w.write_packed_guid(&player);
    let mut pkt = WorldPacket::from_bytes(w.data());
    pkt.skip_opcode();

    let query = QueryCorpseLocationFromClient::read(&mut pkt).unwrap();

    assert_eq!(query.player, player);
}

#[test]
fn corpse_location_not_found_writes_cpp_shape() {
    let player = ObjectGuid::create_player(1, 0xAABB_CCDD);
    let bytes = CorpseLocation::not_found_like_cpp(player).to_bytes();

    assert_eq!(
        bytes[0..2],
        (ServerOpcodes::CorpseLocation as u16).to_le_bytes()
    );
    let mut r = WorldPacket::from_bytes(&bytes[2..]);
    assert!(!r.read_bit().unwrap());
    assert_eq!(r.read_packed_guid().unwrap(), player);
    assert_eq!(r.read_int32().unwrap(), 0);
    assert_eq!(r.read_float().unwrap(), 0.0);
    assert_eq!(r.read_float().unwrap(), 0.0);
    assert_eq!(r.read_float().unwrap(), 0.0);
    assert_eq!(r.read_int32().unwrap(), 0);
    assert_eq!(r.read_packed_guid().unwrap(), ObjectGuid::EMPTY);
    assert_eq!(r.remaining(), 0);
}

#[test]
fn query_corpse_transport_reads_packed_guids_like_cpp() {
    let player = ObjectGuid::create_player(1, 0xAABB_CCDD);
    let transport = ObjectGuid::create_world_object(HighGuid::Transport, 0, 1, 571, 0, 77, 42);
    let mut w = WorldPacket::new_empty();
    w.write_uint16(ClientOpcodes::QueryCorpseTransport as u16);
    w.write_packed_guid(&player);
    w.write_packed_guid(&transport);
    let mut pkt = WorldPacket::from_bytes(w.data());
    pkt.skip_opcode();

    let query = QueryCorpseTransport::read(&mut pkt).unwrap();

    assert_eq!(query.player, player);
    assert_eq!(query.transport, transport);
}

#[test]
fn corpse_transport_query_not_found_writes_cpp_shape() {
    let player = ObjectGuid::create_player(1, 0xAABB_CCDD);
    let bytes = CorpseTransportQuery::not_found_like_cpp(player).to_bytes();

    assert_eq!(
        bytes[0..2],
        (ServerOpcodes::CorpseTransportQuery as u16).to_le_bytes()
    );
    let mut r = WorldPacket::from_bytes(&bytes[2..]);
    assert_eq!(r.read_packed_guid().unwrap(), player);
    assert_eq!(r.read_float().unwrap(), 0.0);
    assert_eq!(r.read_float().unwrap(), 0.0);
    assert_eq!(r.read_float().unwrap(), 0.0);
    assert_eq!(r.read_float().unwrap(), 0.0);
    assert_eq!(r.remaining(), 0);
}

#[test]
fn query_creature_response_found() {
    let mut stats = CreatureStats::default();
    stats.names[0] = "Test Creature".to_string();
    stats.creature_type = 1; // Beast
    stats.display = CreatureDisplayStats {
        displays: vec![CreatureXDisplay {
            creature_display_id: 856,
            scale: 1.0,
            probability: 1.0,
        }],
        total_probability: 1.0,
    };

    let resp = QueryCreatureResponse {
        creature_id: 100,
        allow: true,
        stats: Some(stats),
    };
    let bytes = resp.to_bytes();
    // Should be a reasonable size (name + fields)
    assert!(
        bytes.len() > 50,
        "Response too small: {} bytes",
        bytes.len()
    );
}

#[test]
fn query_creature_response_empty_string_lengths_match_cpp() {
    let resp = QueryCreatureResponse {
        creature_id: 100,
        allow: true,
        stats: Some(CreatureStats::default()),
    };
    let bytes = resp.to_bytes();

    // C++ writes 118 bits of string-length metadata after Allow, then
    // flushes to 15 bytes even when all strings are empty (length = 1).
    assert_eq!(bytes.len(), 106);
}

#[test]
fn query_game_object_response_not_found() {
    let resp = QueryGameObjectResponse {
        game_object_id: 999,
        guid: ObjectGuid::EMPTY,
        allow: false,
        stats: None,
    };
    let bytes = resp.to_bytes();
    // C++ always writes uint32(statsData.size()), even when Allow=false.
    assert!(bytes.len() > 6);
    assert_eq!(&bytes[bytes.len() - 4..], &[0, 0, 0, 0]);
}

#[test]
fn query_game_object_response_writes_data34_and_content_tuning() {
    let mut stats = GameObjectStats::default();
    stats.names[0] = "Test GameObject".to_string();
    stats.data[34] = 0x1122_3344;
    stats.content_tuning_id = 0x5566_7788;

    let resp = QueryGameObjectResponse {
        game_object_id: 100,
        guid: ObjectGuid::EMPTY,
        allow: true,
        stats: Some(stats),
    };

    let bytes = resp.to_bytes();
    assert!(bytes.windows(4).any(|w| w == 0x1122_3344i32.to_le_bytes()));
    assert!(bytes.windows(4).any(|w| w == 0x5566_7788i32.to_le_bytes()));
}

#[test]
fn query_page_text_reads_cpp_page_id_then_packed_item_guid() {
    let guid = ObjectGuid::create_world_object(wow_core::guid::HighGuid::Item, 0, 1, 0, 0, 7, 9);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint32(123);
    pkt.write_packed_guid(&guid);

    let query = QueryPageText::read(&mut pkt).unwrap();
    assert_eq!(query.page_text_id, 123);
    assert_eq!(query.item_guid, guid);
}

#[test]
fn query_page_text_response_writes_cpp_allow_false_shape() {
    let bytes = QueryPageTextResponse {
        page_text_id: 123,
        allow: false,
        pages: Vec::new(),
    }
    .to_bytes();

    assert_eq!(
        bytes[0..2],
        (ServerOpcodes::QueryPageTextResponse as u16).to_le_bytes()
    );
    assert_eq!(&bytes[2..6], &123_u32.to_le_bytes());
    assert_eq!(bytes[6], 0x00);
    assert_eq!(bytes.len(), 7);
}

#[test]
fn query_page_text_response_writes_pages_like_cpp() {
    let bytes = QueryPageTextResponse {
        page_text_id: 123,
        allow: true,
        pages: vec![PageTextInfo {
            id: 123,
            next_page_id: 124,
            player_condition_id: -5,
            flags: 7,
            text: "abc".to_string(),
        }],
    }
    .to_bytes();

    assert_eq!(
        bytes[0..2],
        (ServerOpcodes::QueryPageTextResponse as u16).to_le_bytes()
    );
    assert_eq!(&bytes[2..6], &123_u32.to_le_bytes());
    assert_eq!(bytes[6], 0x80);
    assert_eq!(&bytes[7..11], &1_u32.to_le_bytes());
    assert_eq!(&bytes[11..15], &123_u32.to_le_bytes());
    assert_eq!(&bytes[15..19], &124_u32.to_le_bytes());
    assert_eq!(&bytes[19..23], &(-5_i32).to_le_bytes());
    assert_eq!(bytes[23], 7);
    assert_eq!(bytes[24], 0x00);
    assert_eq!(bytes[25], 0x30);
    assert_eq!(&bytes[26..29], b"abc");
    assert_eq!(bytes.len(), 29);
}

#[test]
fn item_text_query_reads_cpp_packed_item_guid() {
    let guid = ObjectGuid::create_world_object(wow_core::guid::HighGuid::Item, 0, 1, 0, 0, 7, 9);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_uint16(ClientOpcodes::ItemTextQuery as u16);
    pkt.write_packed_guid(&guid);
    pkt.reset_read();
    pkt.skip_opcode();

    let query = ItemTextQuery::read(&mut pkt).unwrap();
    assert_eq!(query.id, guid);
    assert_eq!(pkt.remaining(), 0);
}

#[test]
fn query_item_text_response_writes_cpp_invalid_shape() {
    let guid = ObjectGuid::create_world_object(wow_core::guid::HighGuid::Item, 0, 1, 0, 0, 7, 9);
    let bytes = QueryItemTextResponse::invalid_like_cpp(guid).to_bytes();

    let mut expected_guid = WorldPacket::new_empty();
    expected_guid.write_packed_guid(&guid);
    let expected_guid_bytes = expected_guid.data();

    assert_eq!(
        bytes[0..2],
        (ServerOpcodes::QueryItemTextResponse as u16).to_le_bytes()
    );
    assert_eq!(bytes[2], 0x00);
    assert_eq!(bytes[3], 0x00);
    assert_eq!(bytes[4], 0x00);
    assert_eq!(&bytes[5..], expected_guid_bytes);
    assert_eq!(bytes.len(), 5 + expected_guid_bytes.len());

    let mut pkt = WorldPacket::from_bytes(&bytes[5..]);
    assert_eq!(pkt.read_packed_guid().unwrap(), guid);
    assert_eq!(pkt.remaining(), 0);
}

#[test]
fn query_item_text_response_writes_cpp_valid_text_then_id() {
    let guid = ObjectGuid::create_world_object(wow_core::guid::HighGuid::Item, 0, 1, 0, 0, 7, 9);
    let bytes = QueryItemTextResponse::valid_like_cpp(guid, "abc").to_bytes();

    let mut expected_guid = WorldPacket::new_empty();
    expected_guid.write_packed_guid(&guid);
    let expected_guid_bytes = expected_guid.data();

    assert_eq!(
        bytes[0..2],
        (ServerOpcodes::QueryItemTextResponse as u16).to_le_bytes()
    );
    assert_eq!(bytes[2], 0x80);
    assert_eq!(bytes[3], 0x00);
    assert_eq!(bytes[4], 0x18);
    assert_eq!(&bytes[5..8], b"abc");
    assert_eq!(&bytes[8..], expected_guid_bytes);
    assert_eq!(bytes.len(), 8 + expected_guid_bytes.len());

    let mut pkt = WorldPacket::from_bytes(&bytes[8..]);
    assert_eq!(pkt.read_packed_guid().unwrap(), guid);
    assert_eq!(pkt.remaining(), 0);
}

#[test]
fn query_pet_name_reads_cpp_packed_unit_guid() {
    let guid = ObjectGuid::create_world_object(wow_core::guid::HighGuid::Pet, 0, 1, 571, 0, 7, 9);
    let mut pkt = WorldPacket::new_empty();
    pkt.write_packed_guid(&guid);

    let query = QueryPetName::read(&mut pkt).unwrap();
    assert_eq!(query.unit_guid, guid);

    // Exact live 3.4.3.54261 capture frame (2B opcode 0x3275 + 7B PackedGuid).
    let live = [0x75_u8, 0x32, 0x08, 0xa3, 0x55, 0xc0, 0x4a, 0x04, 0x28];
    let mut live_pkt = WorldPacket::from_bytes(&live);
    live_pkt.skip_opcode();
    let parsed_live = QueryPetName::read(&mut live_pkt).expect("live 54261 QueryPetName");
    assert!(!parsed_live.unit_guid.is_empty());
    assert_eq!(live_pkt.remaining(), 0);
}

#[test]
fn query_pet_name_response_writes_cpp_allow_false_shape() {
    let guid = ObjectGuid::create_world_object(wow_core::guid::HighGuid::Pet, 0, 1, 571, 0, 7, 9);
    let bytes = QueryPetNameResponse::not_allowed(guid).to_bytes();

    let mut pkt = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::QueryPetNameResponse as u16
    );
    assert_eq!(pkt.read_packed_guid().unwrap(), guid);
    assert!(!pkt.read_bit().unwrap());
    assert_eq!(pkt.remaining(), 0);
}

#[test]
fn query_pet_name_response_writes_name_timestamp_and_declined_like_cpp() {
    let guid = ObjectGuid::create_world_object(wow_core::guid::HighGuid::Pet, 0, 1, 571, 0, 7, 9);
    let response = QueryPetNameResponse {
        unit_guid: guid,
        allow: true,
        has_declined: true,
        declined_names: PetDeclinedNamesLikeCpp {
            names: [
                "Alpha".to_string(),
                "Beta".to_string(),
                "Gamma".to_string(),
                "Delta".to_string(),
                "Epsilon".to_string(),
            ],
        },
        timestamp: 123_456,
        name: "Misha".to_string(),
    };

    let bytes = response.to_bytes();
    let mut pkt = WorldPacket::from_bytes(&bytes);
    assert_eq!(
        pkt.read_uint16().unwrap(),
        ServerOpcodes::QueryPetNameResponse as u16
    );
    assert_eq!(pkt.read_packed_guid().unwrap(), guid);
    assert!(pkt.read_bit().unwrap());
    assert!(bytes.windows(4).any(|w| w == 123_456_u32.to_le_bytes()));
    assert!(bytes.windows(5).any(|w| w == b"Misha"));
    assert!(bytes.windows(5).any(|w| w == b"Alpha"));
    assert!(bytes.windows(7).any(|w| w == b"Epsilon"));
}

#[test]
fn query_player_names_read_enforces_cpp_array_capacity_50() {
    let mut ok_pkt = WorldPacket::new_empty();
    ok_pkt.write_uint32(50);
    for counter in 1..=50_i64 {
        ok_pkt.write_packed_guid(&ObjectGuid::create_player(1, counter));
    }
    let parsed =
        QueryPlayerNames::read(&mut ok_pkt).expect("50 GUIDs fit C++ Array<ObjectGuid, 50>");
    assert_eq!(parsed.players.len(), 50);
    assert_eq!(parsed.players[0], ObjectGuid::create_player(1, 1));
    assert_eq!(parsed.players[49], ObjectGuid::create_player(1, 50));

    let mut overflow_pkt = WorldPacket::new_empty();
    overflow_pkt.write_uint32(51);
    let err = QueryPlayerNames::read(&mut overflow_pkt)
        .err()
        .expect("51 GUIDs must be rejected like C++ PacketArrayMaxCapacityException");
    assert!(matches!(
        err,
        PacketError::InvalidArrayCapacity {
            requested: 51,
            max: 50
        }
    ));
}

#[test]
fn query_player_names_response_found_matches_cpp_exact_wire_bytes() {
    let guid = ObjectGuid::create_player(1, 42);
    let account_id = ObjectGuid::new((HighGuid::WowAccount as i64) << 58, 22);
    let bnet_account_id = ObjectGuid::new((HighGuid::BNetAccount as i64) << 58, 77);
    let declined_names = [
        "Gen".to_string(),
        "Dat".to_string(),
        "Acc".to_string(),
        "Ins".to_string(),
        "Pre".to_string(),
    ];
    let data = PlayerGuidLookupData {
        is_deleted: true,
        name: "TestPlayer".to_string(),
        race: 10,
        sex: 1,
        class: 3,
        level: 80,
        guid_actual: guid,
        account_id,
        bnet_account_id,
        guild_club_member_id: 0,
        virtual_realm_address: 0x0100_0001,
        declined_names: declined_names.clone(),
    };
    let missing_guid = ObjectGuid::create_player(1, 99);
    let resp = QueryPlayerNamesResponse {
        players: vec![
            NameCacheLookupResult {
                player: guid,
                result: 0,
                data: Some(data),
            },
            NameCacheLookupResult {
                player: missing_guid,
                result: 1,
                data: None,
            },
        ],
    };
    let bytes = resp.to_bytes();

    // Expected exact C++ byte stream from QueryPackets.cpp:209-271:
    // Opcode (u16 LE) + count (u32 LE = 2)
    let mut expected = Vec::new();
    expected.extend_from_slice(&(ServerOpcodes::QueryPlayerNamesResponse as u16).to_le_bytes());
    expected.extend_from_slice(&2_u32.to_le_bytes());

    // Entry 0: Result=0, packed Player GUID, bits: HasData=1, HasUnused920=0 -> 0x80
    expected.push(0);
    let mut tmp = WorldPacket::new_empty();
    tmp.write_packed_guid(&guid);
    expected.extend_from_slice(tmp.data());
    expected.push(0x80);

    // PlayerGuidLookupData bit block (MSB-first):
    // IsDeleted=1 (1b), Name.len=10=0b001010 (6b), 5x declined len=3=0b0000011 (35b)
    // Total = 42 bits -> 6 bytes padded with 6 trailing zero bits:
    // b0: 1_001010_0 = 0x94
    // b1: 000011_00 = 0x0C
    // b2: 00011_000 = 0x18
    // b3: 0011_0000 = 0x30
    // b4: 011_00000 = 0x60
    // b5: 11_000000 = 0xC0
    expected.extend_from_slice(&[0x94, 0x0C, 0x18, 0x30, 0x60, 0xC0]);
    for dn in &declined_names {
        expected.extend_from_slice(dn.as_bytes());
    }
    let mut guids_pkt = WorldPacket::new_empty();
    guids_pkt.write_packed_guid(&account_id);
    guids_pkt.write_packed_guid(&bnet_account_id);
    guids_pkt.write_packed_guid(&guid);
    expected.extend_from_slice(guids_pkt.data());
    expected.extend_from_slice(&0_u64.to_le_bytes()); // GuildClubMemberID
    expected.extend_from_slice(&0x0100_0001_u32.to_le_bytes()); // VirtualRealmAddress
    expected.extend_from_slice(&[10, 1, 3, 80, 0]); // Race, Sex, ClassID, Level, Unused915
    expected.extend_from_slice(b"TestPlayer");

    // Entry 1: Result=1, packed Player GUID, bits: HasData=0, HasUnused920=0 -> 0x00
    expected.push(1);
    let mut tmp2 = WorldPacket::new_empty();
    tmp2.write_packed_guid(&missing_guid);
    expected.extend_from_slice(tmp2.data());
    expected.push(0x00);

    assert_eq!(bytes, expected);
}
