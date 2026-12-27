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

    let base_block =
        UpdateObject::create_creature_block_with_extras_like_cpp(data.clone(), &pos, None, None);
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
    assert_eq!(
        with_guid_bytes.len(),
        base_bytes.len() + 1 + packed_guid_len
    );
    assert!(
        with_guid_bytes
            .windows(packed_guid_len)
            .any(|w| w == guid_pkt.data())
    );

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

#[test]
fn non_creature_create_blocks_serialize_smooth_phasing_bit13_in_cpp_order() {
    let replace_guid = ObjectGuid::create_world_object(
        wow_core::guid::HighGuid::GameObject,
        0,
        1,
        571,
        0,
        180_000,
        77,
    );
    let mut guid_pkt = WorldPacket::new_empty();
    guid_pkt.write_packed_guid(&replace_guid);
    let packed_guid_bytes = guid_pkt.into_data();
    let packed_guid_len = packed_guid_bytes.len();
    let sp_with_guid = wow_entities::SmoothPhasingInfoLikeCpp {
        replace_object: Some(replace_guid),
        replace_active: true,
        stop_anim_kits: false,
        disabled: false,
    };
    let sp_disabled = wow_entities::SmoothPhasingInfoLikeCpp {
        disabled: true,
        ..sp_with_guid
    };

    // 1. GameObject (with WorldEffectID) & Transport
    let go_guid = ObjectGuid::create_world_object(
        wow_core::guid::HighGuid::GameObject,
        0,
        1,
        571,
        0,
        180_001,
        88,
    );
    let go_base = GameObjectCreateData {
        guid: go_guid,
        entry: 180_001,
        dynamic_flags: 0,
        display_id: 123,
        go_type: 5,
        position: Position::new(1.0, 2.0, 3.0, 0.5),
        rotation: [0.0, 0.0, 0.0, 1.0],
        anim_progress: 255,
        state: 1,
        art_kit: 0,
        created_by: ObjectGuid::EMPTY,
        faction_template: 0,
        gameobject_flags: 0,
        world_effect_id: 77,
        scale: 1.0,
        level: 0,
        parent_rotation: [0.0, 0.0, 0.0, 1.0],
        smooth_phasing: None,
        server_time_ms: None,
        pause_times: Vec::new(),
    };
    let mut go_sp = go_base.clone();
    go_sp.smooth_phasing = Some(sp_with_guid);
    let mut go_sp_disabled = go_base.clone();
    go_sp_disabled.smooth_phasing = Some(sp_disabled);

    let encode_go = |d: &GameObjectCreateData| {
        let mut b = WorldPacket::new_empty();
        write_gameobject_create_block(&mut b, UpdateType::CreateObject, &go_guid, d);
        b.into_data()
    };
    let go_plain = encode_go(&go_base);
    let go_encoded = encode_go(&go_sp);
    assert_eq!(go_encoded.len(), go_plain.len() + 1 + packed_guid_len);
    assert_eq!(go_encoded, encode_go(&go_sp_disabled));
    assert!(
        go_encoded
            .windows(packed_guid_len)
            .any(|w| w == packed_guid_bytes)
    );

    let encode_tr = |d: &GameObjectCreateData| {
        let mut b = WorldPacket::new_empty();
        write_transport_create_block(&mut b, UpdateType::CreateObject, &go_guid, d, 500);
        b.into_data()
    };
    let tr_plain = encode_tr(&go_base);
    let tr_encoded = encode_tr(&go_sp);
    assert_eq!(tr_encoded.len(), tr_plain.len() + 1 + packed_guid_len);
    assert!(
        tr_encoded
            .windows(packed_guid_len)
            .any(|w| w == packed_guid_bytes)
    );

    // 2. DynamicObject
    let dyn_base = DynamicObjectCreateData {
        guid: ObjectGuid::EMPTY,
        entry_id: 7001,
        dynamic_flags: 0,
        scale: 1.0,
        position: Position::new(1.0, 2.0, 3.0, 0.5),
        caster: ObjectGuid::EMPTY,
        dynamic_object_type: 2,
        spell_visual_id: 1,
        spell_id: 2,
        radius: 5.0,
        cast_time_ms: 100,
        smooth_phasing: None,
    };
    let dyn_sp = DynamicObjectCreateData {
        smooth_phasing: Some(sp_with_guid),
        ..dyn_base
    };
    let mut b0 = WorldPacket::new_empty();
    write_dynamic_object_create_block(&mut b0, &ObjectGuid::EMPTY, &dyn_base);
    let mut b1 = WorldPacket::new_empty();
    write_dynamic_object_create_block(&mut b1, &ObjectGuid::EMPTY, &dyn_sp);
    assert_eq!(b1.data().len(), b0.data().len() + 1 + packed_guid_len);
    // Bit 13 flips in byte index 5 (header: 1 update_type + 2 empty guid + 1 type_id + byte 1 of bits)
    assert_eq!(b1.data()[5] ^ b0.data()[5], 0x04);

    // 3. AreaTrigger
    let at_base = AreaTriggerCreateData {
        guid: ObjectGuid::EMPTY,
        entry_id: 9003,
        dynamic_flags: 0,
        scale: 1.0,
        position: Position::new(1.0, 2.0, 3.0, 0.5),
        time_since_created_ms: 10,
        roll_pitch_yaw: Position::ZERO,
        target_roll_pitch_yaw: Position::ZERO,
        create_properties_flags: 0,
        scale_curve_id: 0,
        morph_curve_id: 0,
        facing_curve_id: 0,
        move_curve_id: 0,
        shape: AreaTriggerShapeCreateData {
            shape_type: 0,
            data: [4.0, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            polygon_vertices: Vec::new(),
            polygon_vertices_target: Vec::new(),
        },
        spline_points: Vec::new(),
        orbit: None,
        override_scale_curve: ScaleCurveValuesUpdate {
            scale_curve_mask: 0,
            override_active: false,
            start_time_offset: 0,
            parameter_curve: 0,
            points: [(0.0, 0.0); 2],
        },
        extra_scale_curve: ScaleCurveValuesUpdate {
            scale_curve_mask: 0,
            override_active: false,
            start_time_offset: 0,
            parameter_curve: 0,
            points: [(0.0, 0.0); 2],
        },
        override_move_curve_x: ScaleCurveValuesUpdate {
            scale_curve_mask: 0,
            override_active: false,
            start_time_offset: 0,
            parameter_curve: 0,
            points: [(0.0, 0.0); 2],
        },
        override_move_curve_y: ScaleCurveValuesUpdate {
            scale_curve_mask: 0,
            override_active: false,
            start_time_offset: 0,
            parameter_curve: 0,
            points: [(0.0, 0.0); 2],
        },
        override_move_curve_z: ScaleCurveValuesUpdate {
            scale_curve_mask: 0,
            override_active: false,
            start_time_offset: 0,
            parameter_curve: 0,
            points: [(0.0, 0.0); 2],
        },
        caster: ObjectGuid::EMPTY,
        duration: 0,
        time_to_target: 0,
        time_to_target_scale: 0,
        time_to_target_extra_scale: 0,
        time_to_target_pos: 0,
        spell_id: 0,
        spell_for_visuals: 0,
        spell_visual_id: 0,
        bounds_radius_2d: 4.0,
        decal_properties_id: 0,
        creating_effect_guid: ObjectGuid::EMPTY,
        orbit_path_target: ObjectGuid::EMPTY,
        visual_anim: VisualAnimValuesUpdate {
            visual_anim_mask: 0,
            field_c: false,
            animation_data_id: 0,
            anim_kit_id: 0,
            anim_progress: 0,
        },
        smooth_phasing: None,
    };
    let mut at_sp = at_base.clone();
    at_sp.smooth_phasing = Some(sp_with_guid);
    let mut b0 = WorldPacket::new_empty();
    write_area_trigger_create_block(&mut b0, &ObjectGuid::EMPTY, &at_base);
    let mut b1 = WorldPacket::new_empty();
    write_area_trigger_create_block(&mut b1, &ObjectGuid::EMPTY, &at_sp);
    assert_eq!(b1.data().len(), b0.data().len() + 1 + packed_guid_len);
    assert_eq!(b1.data()[5] ^ b0.data()[5], 0x04);

    // 4. Corpse, 5. SceneObject (SmoothPhasing BEFORE SceneObject extension byte), 6. Conversation (BEFORE texture kit)
    let corpse_base = CorpseCreateData {
        guid: ObjectGuid::EMPTY,
        entry_id: 1,
        object_dynamic_flags: 0,
        scale: 1.0,
        position: Position::new(1.0, 2.0, 3.0, 4.0),
        corpse_dynamic_flags: 0,
        owner: ObjectGuid::EMPTY,
        party_guid: ObjectGuid::EMPTY,
        guild_guid: ObjectGuid::EMPTY,
        display_id: 1,
        items: [0; 19],
        race_id: 1,
        sex: 0,
        class: 1,
        customizations: Vec::new(),
        flags: 0,
        faction_template: 0,
        smooth_phasing: None,
    };
    let mut corpse_sp = corpse_base.clone();
    corpse_sp.smooth_phasing = Some(sp_with_guid);
    let mut b0 = WorldPacket::new_empty();
    write_corpse_create_block(
        &mut b0,
        UpdateType::CreateObject,
        &ObjectGuid::EMPTY,
        &corpse_base,
    );
    let mut b1 = WorldPacket::new_empty();
    write_corpse_create_block(
        &mut b1,
        UpdateType::CreateObject,
        &ObjectGuid::EMPTY,
        &corpse_sp,
    );
    assert_eq!(b1.data().len(), b0.data().len() + 1 + packed_guid_len);
    assert_eq!(b1.data()[5] ^ b0.data()[5], 0x04);

    let scene_base = SceneObjectCreateData {
        guid: ObjectGuid::EMPTY,
        entry_id: 77,
        dynamic_flags: 5,
        scale: 1.0,
        position: Position::new(1.0, 2.0, 3.0, 4.0),
        script_package_id: 99,
        rnd_seed_val: 1234,
        created_by: ObjectGuid::EMPTY,
        scene_type: 1,
        smooth_phasing: None,
    };
    let mut scene_sp = scene_base.clone();
    scene_sp.smooth_phasing = Some(sp_with_guid);
    let mut s0 = WorldPacket::new_empty();
    write_scene_object_create_block(&mut s0, &ObjectGuid::EMPTY, &scene_base);
    let mut s1 = WorldPacket::new_empty();
    write_scene_object_create_block(&mut s1, &ObjectGuid::EMPTY, &scene_sp);
    assert_eq!(s1.data().len(), s0.data().len() + 1 + packed_guid_len);
    // Stationary ends at offset 27; SmoothPhasing (1 flag byte + packed guid) comes BEFORE SceneObject extension byte!
    assert_eq!(s1.data()[27], 0b1010_0000); // replace_active=1, stop_anim_kits=0, has_guid=1
    assert_eq!(
        &s1.data()[28..28 + packed_guid_len],
        packed_guid_bytes.as_slice()
    );
    assert_eq!(s1.data()[28 + packed_guid_len], 0); // SceneObject two false bits follow SmoothPhasing

    let conv_base = ConversationCreateData {
        guid: ObjectGuid::EMPTY,
        entry_id: 88,
        dynamic_flags: 6,
        scale: 1.0,
        position: Position::new(1.0, 2.0, 3.0, 4.0),
        texture_kit_id: 321,
        lines: Vec::new(),
        actors: Vec::new(),
        last_line_end_time: 0,
        smooth_phasing: None,
    };
    let mut conv_sp = conv_base.clone();
    conv_sp.smooth_phasing = Some(sp_with_guid);
    let mut c0 = WorldPacket::new_empty();
    write_conversation_create_block(&mut c0, &ObjectGuid::EMPTY, &conv_base);
    let mut c1 = WorldPacket::new_empty();
    write_conversation_create_block(&mut c1, &ObjectGuid::EMPTY, &conv_sp);
    assert_eq!(c1.data().len(), c0.data().len() + 1 + packed_guid_len);
    // SmoothPhasing starts at offset 27, BEFORE Conversation HasTextureKit bit + TextureKitID!
    assert_eq!(c1.data()[27], 0b1010_0000);
    assert_eq!(
        &c1.data()[28..28 + packed_guid_len],
        packed_guid_bytes.as_slice()
    );
    assert_eq!(&c1.data()[28 + packed_guid_len..], &c0.data()[27..]);
}

#[test]
fn static_transport_create_block_serializes_server_time_bit7_and_pause_times_like_cpp() {
    let guid = ObjectGuid::create_transport(wow_core::guid::HighGuid::Transport, 99);
    let mut create = GameObjectCreateData {
        guid,
        entry: 176080,
        dynamic_flags: 0x0100,
        display_id: 3015,
        go_type: 11,
        position: Position::new(10.0, 20.0, 30.0, 1.5),
        rotation: [0.0, 0.0, 0.0, 1.0],
        anim_progress: 255,
        state: 25,
        art_kit: 0,
        created_by: ObjectGuid::EMPTY,
        faction_template: 0,
        gameobject_flags: 0,
        world_effect_id: 0,
        scale: 1.0,
        level: 50_000,
        parent_rotation: [0.0, 0.0, 0.0, 1.0],
        smooth_phasing: None,
        server_time_ms: Some(0x1122_3344),
        pause_times: vec![5_000, 12_000],
    };

    let mut block = WorldPacket::new_empty();
    write_gameobject_create_block(&mut block, UpdateType::CreateObject, &guid, &create);
    let raw = block.data().to_vec();
    let header_len =
        debug_create_header_len_like_cpp(UpdateType::CreateObject, &guid, TypeId::GameObject);
    let values_len = debug_gameobject_create_values_len_like_cpp(&create);
    let movement_bytes = raw.len() - header_len - values_len;
    assert_eq!(movement_bytes, 43);

    let mov = &raw[header_len..header_len + movement_bytes];
    assert_ne!(
        mov[0] & 0x01,
        0,
        "CreateObjectBits bit 7 (ServerTime) must be set"
    );
    assert_eq!(&mov[3..7], &2u32.to_le_bytes());
    assert_eq!(&mov[23..27], &0x1122_3344u32.to_le_bytes());
    assert_eq!(&mov[35..39], &5_000u32.to_le_bytes());
    assert_eq!(&mov[39..43], &12_000u32.to_le_bytes());

    create.server_time_ms = None;
    create.pause_times.clear();
    let mut plain = WorldPacket::new_empty();
    write_gameobject_create_block(&mut plain, UpdateType::CreateObject, &guid, &create);
    assert_eq!(plain.data().len() - header_len - values_len, 31);
}
