//! Object update-block regressions, part 5 of 5.
//!
//! Moved out of the update_tests.rs root under #640; every test is unchanged.

use super::*;

#[test]
fn active_player_movement_block_adds_721_bytes() {
    // Self-view packets include a 721-byte ActivePlayer block in
    // BuildMovementUpdate: 1 byte (3 bits + flush) + 180 action buttons (720 bytes).
    // Non-self packets don't have this block.
    let guid = ObjectGuid::create_player(1, 42);
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let self_pkt = UpdateObject::create_player(
        guid,
        1,
        1,
        0,
        1,
        49,
        &pos,
        0,
        12,
        true,
        [(0, 0, 0); 19],
        [ObjectGuid::EMPTY; 141],
        PlayerCombatStats::default(),
        Vec::new(),
        0,
        Vec::new(),
    );
    let other_pkt = UpdateObject::create_player(
        guid,
        1,
        1,
        0,
        1,
        49,
        &pos,
        0,
        12,
        false,
        [(0, 0, 0); 19],
        [ObjectGuid::EMPTY; 141],
        PlayerCombatStats::default(),
        Vec::new(),
        0,
        Vec::new(),
    );
    let self_bytes = self_pkt.to_bytes();
    let other_bytes = other_pkt.to_bytes();

    // The difference between self and non-self should include:
    // - 721 bytes from ActivePlayer movement block
    // - plus the ActivePlayerData values block difference
    // The ActivePlayer movement block alone is 721 bytes.
    let diff = self_bytes.len() - other_bytes.len();
    assert!(
        diff > 721,
        "Self/non-self difference ({}) should be > 721 (ActivePlayer block)",
        diff
    );
}

#[test]
fn active_player_movement_block_writes_loaded_action_buttons_like_cpp() {
    let guid = ObjectGuid::create_player(1, 42);
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let mut pkt = UpdateObject::create_player(
        guid,
        1,
        1,
        0,
        1,
        49,
        &pos,
        0,
        12,
        true,
        [(0, 0, 0); 19],
        [ObjectGuid::EMPTY; 141],
        PlayerCombatStats::default(),
        Vec::new(),
        0,
        Vec::new(),
    );
    let sentinel = 0xA1B2_C3D4u32;
    let mut action_buttons = [0; MAX_ACTION_BUTTONS];
    action_buttons[17] = sentinel;
    pkt.set_player_action_buttons_like_cpp(action_buttons);

    let bytes = pkt.to_bytes();
    let sentinel_bytes = sentinel.to_le_bytes();
    assert!(
        bytes.windows(4).any(|window| window == sentinel_bytes),
        "C++ ActivePlayer movement block writes Player::m_actionButtons into self CREATE"
    );
}

#[test]
fn player_create_and_unit_values_publish_summon_and_empty_clear_like_cpp() {
    let guid = ObjectGuid::create_player(1, 42);
    let pos = Position::new(0.0, 0.0, 0.0, 0.0);
    let summon = ObjectGuid::new(0x0102_0304, 0x0506_0708);
    for is_self in [false, true] {
        let mut create = UpdateObject::create_player(
            guid,
            1,
            1,
            0,
            1,
            49,
            &pos,
            0,
            12,
            is_self,
            [(0, 0, 0); 19],
            [ObjectGuid::EMPTY; 141],
            PlayerCombatStats::default(),
            Vec::new(),
            0,
            Vec::new(),
        );
        create.set_player_summon_guid_like_cpp(summon);
        let UpdateBlock::CreateObject { create_data, .. } = &create.blocks[0] else {
            panic!("create_player should emit one CreateObject block");
        };
        assert_eq!(create_data.summon, summon);
        for flags in [0, 1] {
            let mut create_unit_data = WorldPacket::new_empty();
            create_data.write_unit_data(&mut create_unit_data, flags);
            let mut expected_summon = WorldPacket::new_empty();
            expected_summon.write_packed_guid(&summon);
            let start = 46;
            let end = start + expected_summon.data().len();
            assert_eq!(
                &create_unit_data.data()[start..end],
                expected_summon.data(),
                "UnitData::Summon follows the fixed prefix and Charm for flags {flags}"
            );
        }
    }

    for summon in [summon, ObjectGuid::EMPTY] {
        let mut update = UnitDataValuesDeltaUpdate::default();
        update.unit_data_mask[0] = (1 << 0) | (1 << 12);
        update.summon = summon;
        let mut bytes = WorldPacket::new_empty();
        write_full_unit_values_update_block(&mut bytes, &ObjectGuid::EMPTY, &update);
        let mut expected = WorldPacket::new_empty();
        expected.write_packed_guid(&summon);
        let expected = expected.into_data();
        let bytes = bytes.into_data();
        assert_eq!(bytes[0], UpdateType::Values as u8);
        assert_eq!(&bytes[1..3], &[0, 0]);
        assert_eq!(
            u32::from_le_bytes(bytes[3..7].try_into().unwrap()),
            (4 + 5 + expected.len()) as u32
        );
        assert_eq!(
            u32::from_le_bytes(bytes[7..11].try_into().unwrap()),
            VALUES_TYPE_UNIT
        );
        assert_eq!(&bytes[11..16], &[0x01, 0x00, 0x00, 0x10, 0x01]);
        assert_eq!(&bytes[16..], expected.as_slice());
        assert_eq!(bytes.len(), 16 + expected.len());
    }
}

#[test]
fn player_create_respects_party_member_empath_and_unit_all_flags_like_cpp() {
    let guid = ObjectGuid::create_player(1, 77);
    let pos = Position::new(1.0, 2.0, 3.0, 0.5);
    let mut stats = PlayerCombatStats::default();
    stats.min_damage = 11.0;
    stats.max_damage = 22.0;
    stats.base_armor = 100;
    stats.school_resistances = [1, 2, 3, 4, 5, 6];

    let make_create = |stats: PlayerCombatStats| {
        UpdateObject::create_player(
            guid,
            1,
            1,
            0,
            10,
            49,
            &pos,
            0,
            12,
            false,
            [(0, 0, 0); 19],
            [ObjectGuid::EMPTY; 141],
            stats,
            Vec::new(),
            0,
            Vec::new(),
        )
    };

    let mut base_create = make_create(stats.clone());
    let UpdateBlock::CreateObject {
        create_data: base_data,
        ..
    } = &base_create.blocks[0]
    else {
        panic!("expected player CreateObject block");
    };

    // Baseline non-self values create uses flags=0x00 and omits QuestLog and ActivePlayerData.
    let mut base_values = WorldPacket::new_empty();
    base_data.write_values_create(&mut base_values, false);
    assert_eq!(base_values.data()[4], 0x00);

    // Setting PARTY_MEMBER (0x02) + quest_log emits flags=0x02 and QuestLog[25] (1600 bytes)
    // without emitting ActivePlayerData.
    let mut party_create = make_create(stats);
    party_create.set_player_update_field_flags_like_cpp(0x02);
    party_create.set_player_quest_log_like_cpp(vec![(1234, 1, 0, [0; 24])]);
    let UpdateBlock::CreateObject {
        create_data: party_data,
        ..
    } = &party_create.blocks[0]
    else {
        panic!("expected player CreateObject block");
    };
    let mut party_values = WorldPacket::new_empty();
    party_data.write_values_create(&mut party_values, false);
    assert_eq!(party_values.data()[4], 0x02);
    assert_eq!(
        party_values.data().len(),
        base_values.data().len() + 25 * (4 + 4 + 24 * 2 + 8),
        "PARTY_MEMBER adds exactly QuestLog[25] without ActivePlayerData"
    );
    assert!(
        party_values
            .data()
            .windows(4)
            .any(|w| w == 1234u32.to_le_bytes()),
        "QuestLog entry quest_id must be serialized for PARTY_MEMBER"
    );

    // EMPATH (0x08) adds 4 damage floats (16 bytes) + Resistances[7] (28 bytes) = 44 bytes.
    let mut unit_none = WorldPacket::new_empty();
    base_data.write_unit_data(&mut unit_none, 0x00);
    let mut unit_empath = WorldPacket::new_empty();
    base_data.write_unit_data(&mut unit_empath, 0x08);
    assert_eq!(unit_empath.data().len(), unit_none.data().len() + 44);
    assert!(
        unit_empath
            .data()
            .windows(4)
            .any(|w| w == 11.0f32.to_le_bytes()),
        "EMPATH serializes MinDamage"
    );
    assert!(
        unit_empath
            .data()
            .windows(4)
            .any(|w| w == 100i32.to_le_bytes()),
        "EMPATH serializes Resistances"
    );

    // UNIT_ALL (0x04) adds PowerRegenFlatModifier[10] + PowerRegenInterruptedFlatModifier[10] (80 bytes).
    let mut unit_all = WorldPacket::new_empty();
    base_data.write_unit_data(&mut unit_all, 0x04);
    assert_eq!(unit_all.data().len(), unit_none.data().len() + 80);

    // Sanity-check set_player_update_field_flags_like_cpp on the original create packet.
    base_create.set_player_update_field_flags_like_cpp(0x0A);
    let UpdateBlock::CreateObject { create_data, .. } = &base_create.blocks[0] else {
        panic!("expected player CreateObject block");
    };
    assert_eq!(create_data.update_field_flags, Some(0x0A));
}

#[test]
fn creature_create_with_extras_honors_owner_empath_unit_all_pet_and_transport_like_cpp() {
    let guid = ObjectGuid::create_world_object(wow_core::guid::HighGuid::Pet, 0, 1, 0, 0, 416, 42);
    let owner_guid = ObjectGuid::create_player(1, 501);
    let vehicle_guid = ObjectGuid::create_creature_like_cpp(1, 0, 9000, 77);
    let pos = Position::new(10.0, 20.0, 30.0, 1.0);
    let data = CreatureCreateData {
        guid,
        entry: 416,
        display_id: 4449,
        native_display_id: 4449,
        display_scale: 1.0,
        native_x_display_scale: 1.0,
        bounding_radius: 0.5,
        combat_reach: 1.5,
        health: 100,
        max_health: 100,
        level: 10,
        faction_template: 35,
        npc_flags: 0,
        unit_flags: 0,
        unit_flags2: 0,
        unit_flags3: 0,
        aura_state: 0,
        damage_school: 0,
        scale: 1.0,
        unit_class: 1,
        display_power: 0,
        power: [0; 10],
        max_power: [0; 10],
        base_mana: 0,
        virtual_items: [(0, 0, 0); 3],
        base_attack_time: 2000,
        ranged_attack_time: 2000,
        movement_flags: 0,
        vehicle_id: 0,
        play_hover_anim: false,
        hover_height: 1.0,
        mount_display_id: 0,
        stand_state: 0,
        vis_flags: 0,
        anim_tier: 0,
        emote_state: 0,
        sheathe_state: 0,
        pvp_flags: 0,
        current_area_id: 0,
        speed_walk_rate: 1.0,
        speed_run_rate: 1.14286,
        ai_anim_kit_id: 0,
        movement_anim_kit_id: 0,
        melee_anim_kit_id: 0,
    };

    // None and Default extras produce byte-for-byte identical CREATE packets.
    let pkt_none = UpdateObject::create_creatures(
        vec![UpdateObject::create_creature_block(data.clone(), &pos)],
        0,
    )
    .to_bytes();
    let pkt_default = UpdateObject::create_creatures(
        vec![UpdateObject::create_creature_block_with_extras_like_cpp(
            data.clone(),
            &pos,
            None,
            Some(UnitCreateExtrasLikeCpp::default()),
        )],
        0,
    )
    .to_bytes();
    assert_eq!(pkt_none, pkt_default);

    // Exact byte deltas for EMPATH (+44), UNIT_ALL (+80), and OWNER (+304).
    let mut base_values = WorldPacket::new_empty();
    data.write_values_create_with_extras_like_cpp(&mut base_values, None);
    assert_eq!(base_values.data()[4], 0x00);

    let empath_extras = UnitCreateExtrasLikeCpp {
        update_field_flags: 0x08,
        min_damage: 14.5,
        max_damage: 21.5,
        resistances: [120, 5, 6, 7, 8, 9, 10],
        ..Default::default()
    };
    let mut empath_values = WorldPacket::new_empty();
    data.write_values_create_with_extras_like_cpp(&mut empath_values, Some(&empath_extras));
    assert_eq!(empath_values.data()[4], 0x08);
    assert_eq!(empath_values.data().len(), base_values.data().len() + 44);
    assert!(
        empath_values
            .data()
            .windows(4)
            .any(|w| w == 14.5f32.to_le_bytes())
    );
    assert!(
        empath_values
            .data()
            .windows(4)
            .any(|w| w == 120i32.to_le_bytes())
    );

    let unit_all_extras = UnitCreateExtrasLikeCpp {
        update_field_flags: 0x04,
        ..Default::default()
    };
    let mut unit_all_values = WorldPacket::new_empty();
    data.write_values_create_with_extras_like_cpp(&mut unit_all_values, Some(&unit_all_extras));
    assert_eq!(unit_all_values.data()[4], 0x04);
    assert_eq!(unit_all_values.data().len(), base_values.data().len() + 80);

    let owner_extras = UnitCreateExtrasLikeCpp {
        update_field_flags: 0x01,
        ..Default::default()
    };
    let mut owner_values = WorldPacket::new_empty();
    data.write_values_create_with_extras_like_cpp(&mut owner_values, Some(&owner_extras));
    assert_eq!(owner_values.data()[4], 0x01);
    assert_eq!(owner_values.data().len(), base_values.data().len() + 304);

    // Pet ownership + transport attachment serialize cleanly into the UpdateObject block.
    let pet_extras = UnitCreateExtrasLikeCpp {
        update_field_flags: 0x01,
        dynamic_flags: 0x0020,
        summoned_by: owner_guid,
        created_by: owner_guid,
        pet_number: 42,
        pet_experience: 150,
        pet_next_level_experience: 500,
        created_by_spell: 688,
        pet_flags: 0x03,
        transport: Some(TransportInfo {
            guid: vehicle_guid,
            x: 1.5,
            y: -2.0,
            z: 0.5,
            o: 0.75,
            seat: 1,
            time: 0,
            prev_time: None,
            vehicle_id: None,
        }),
        ..Default::default()
    };
    let pet_block = UpdateObject::create_creature_block_with_extras_like_cpp(
        data,
        &pos,
        None,
        Some(pet_extras),
    );
    let UpdateBlock::CreateCreature {
        movement, extras, ..
    } = &pet_block
    else {
        panic!("expected CreateCreature block");
    };
    assert_eq!(
        movement.transport.as_ref().map(|t| (t.guid, t.seat)),
        Some((vehicle_guid, 1))
    );
    assert_eq!(
        extras
            .as_ref()
            .map(|e| (e.update_field_flags, e.pet_number)),
        Some((0x01, 42))
    );
    let pet_bytes = UpdateObject::create_creatures(vec![pet_block], 0).to_bytes();
    assert!(pet_bytes.len() > pkt_none.len() + 304);
    assert!(
        pet_bytes.windows(4).any(|w| w == 688i32.to_le_bytes()),
        "CreatedBySpell must appear in pet CREATE bytes"
    );
}

fn sample_creature_create_data(guid: ObjectGuid, entry: u32) -> CreatureCreateData {
    CreatureCreateData {
        guid,
        entry,
        display_id: 4449,
        native_display_id: 4449,
        display_scale: 1.0,
        native_x_display_scale: 1.0,
        bounding_radius: 0.5,
        combat_reach: 1.5,
        health: 100,
        max_health: 100,
        level: 10,
        faction_template: 35,
        npc_flags: 0,
        unit_flags: 0,
        unit_flags2: 0,
        unit_flags3: 0,
        aura_state: 0,
        damage_school: 0,
        scale: 1.0,
        unit_class: 1,
        display_power: 0,
        power: [0; 10],
        max_power: [0; 10],
        base_mana: 0,
        virtual_items: [(0, 0, 0); 3],
        base_attack_time: 2000,
        ranged_attack_time: 2000,
        movement_flags: 0,
        vehicle_id: 0,
        play_hover_anim: false,
        hover_height: 1.0,
        mount_display_id: 0,
        stand_state: 0,
        vis_flags: 0,
        anim_tier: 0,
        emote_state: 0,
        sheathe_state: 0,
        pvp_flags: 0,
        current_area_id: 0,
        speed_walk_rate: 1.0,
        speed_run_rate: 1.14286,
        ai_anim_kit_id: 0,
        movement_anim_kit_id: 0,
        melee_anim_kit_id: 0,
    }
}

#[test]
fn p2_101_smooth_phasing_wire_payload_matches_cpp_build_movement_update() {
    let guid = ObjectGuid::create_creature_like_cpp(1, 0, 9001, 1);
    let replace_guid = ObjectGuid::create_creature_like_cpp(1, 0, 9001, 2);
    let pos = Position::new(1.0, 2.0, 3.0, 0.5);
    let data = sample_creature_create_data(guid, 9001);

    let base_block = UpdateObject::create_creature_block_with_extras_like_cpp(
        data.clone(),
        &pos,
        None,
        None,
    );
    let base_bytes = UpdateObject::create_creatures(vec![base_block], 0).to_bytes();

    // `is_default_like_cpp` is false when `smooth_phasing` is present, and `disabled` is not serialized.
    let mut guid_pkt = WorldPacket::new_empty();
    guid_pkt.write_packed_guid(&replace_guid);
    let packed_guid_len = guid_pkt.data().len();

    let with_guid_extras = UnitCreateExtrasLikeCpp {
        smooth_phasing: Some(wow_entities::SmoothPhasingInfoLikeCpp {
            replace_object: Some(replace_guid),
            replace_active: true,
            stop_anim_kits: false,
            disabled: false,
        }),
        ..Default::default()
    };
    assert!(!with_guid_extras.is_default_like_cpp());
    let with_guid_block = UpdateObject::create_creature_block_with_extras_like_cpp(
        data.clone(),
        &pos,
        None,
        Some(with_guid_extras),
    );
    let with_guid_bytes = UpdateObject::create_creatures(vec![with_guid_block], 0).to_bytes();
    assert_eq!(with_guid_bytes.len(), base_bytes.len() + 1 + packed_guid_len);
    assert!(with_guid_bytes.windows(packed_guid_len).any(|w| w == guid_pkt.data()));

    let disabled_same_bytes = UpdateObject::create_creatures(
        vec![UpdateObject::create_creature_block_with_extras_like_cpp(
            data.clone(),
            &pos,
            None,
            Some(UnitCreateExtrasLikeCpp {
                smooth_phasing: Some(wow_entities::SmoothPhasingInfoLikeCpp {
                    replace_object: Some(replace_guid),
                    replace_active: true,
                    stop_anim_kits: false,
                    disabled: true,
                }),
                ..Default::default()
            }),
        )],
        0,
    )
    .to_bytes();
    assert_eq!(disabled_same_bytes, with_guid_bytes);

    let no_guid_bytes = UpdateObject::create_creatures(
        vec![UpdateObject::create_creature_block_with_extras_like_cpp(
            data,
            &pos,
            None,
            Some(UnitCreateExtrasLikeCpp {
                smooth_phasing: Some(wow_entities::SmoothPhasingInfoLikeCpp {
                    replace_object: None,
                    replace_active: false,
                    stop_anim_kits: true,
                    disabled: false,
                }),
                ..Default::default()
            }),
        )],
        0,
    )
    .to_bytes();
    assert_eq!(no_guid_bytes.len(), base_bytes.len() + 1);
    // Bit 13 of the 18-bit CreateObjectBits (byte index 1, bit 0x04 MSB-first) flips in both payloads.
    let diff_count = base_bytes
        .iter()
        .zip(no_guid_bytes.iter())
        .take_while(|(a, b)| a == b)
        .count();
    assert!(diff_count < base_bytes.len());
}
