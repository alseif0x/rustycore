//! ActivePlayerData::PetStable and dynamic-field update mask regressions (3.4.3.54261).

use super::*;

#[test]
fn active_player_pet_stable_values_update_flushes_has_value_bit_and_matches_54261() {
    let mut open = ActivePlayerDataValuesUpdate {
        num_stable_slots: 200,
        pet_stable: Some(StableInfoValuesUpdate {
            stable_info_mask: 0x07,
            pets: vec![StablePetInfoValuesUpdate {
                stable_pet_mask: 0xFF,
                pet_number: 101,
                creature_id: 299,
                display_id: 1177,
                experience_level: 80,
                name: "Wolf".to_string(),
                pet_flags: 0x01,
                pet_loyalty: 0,
            }],
            pets_update_mask: None,
            stable_master: ObjectGuid::EMPTY,
        }),
        ..Default::default()
    };
    set_active_player_bit(&mut open, 102);
    set_active_player_bit(&mut open, 122);
    set_active_player_bit(&mut open, 123);

    let mut open_pkt = WorldPacket::new_empty();
    write_active_player_data_values_update_section(&mut open_pkt, &open);
    assert_eq!(
        open_pkt.into_data(),
        vec![
            0x08, 0x00, 0x00, 0x00, // group0: block 3
            0x00, 0x00, // group1
            0x0C, 0x00, 0x00, 0x40, // block 3: bits 102, 122, 123
            200,  // NumStableSlots (bit 123)
            0x80, // PetStable.has_value() = 1 flushed to full byte (54261 0x14250c59e)
            0xE0, 0x00, 0x00, 0x00,
            0x30, // StableInfo fresh BitReader: mask(7) + len(1) + pet0
            0xFF, // StablePetInfo mask
            101, 0, 0, 0, // PetNumber
            0x2B, 0x01, 0, 0, // CreatureID (299)
            0x99, 0x04, 0, 0, // DisplayID (1177)
            80, 0, 0, 0,    // ExperienceLevel
            0x01, // PetFlags
            0x00, // PetLoyalty
            4, b'W', b'o', b'l', b'f', // Name
            0x00, 0x00, // StableMaster = EMPTY
        ]
    );

    // CloseInteraction clears StableMaster only (mask 0x05): must also flush `0x80`
    // before `0xA0` (`0b101 << 5`) + empty packed GUID.
    let mut close = ActivePlayerDataValuesUpdate {
        pet_stable: Some(StableInfoValuesUpdate {
            stable_info_mask: 0x05,
            pets: Vec::new(),
            pets_update_mask: None,
            stable_master: ObjectGuid::EMPTY,
        }),
        ..Default::default()
    };
    set_active_player_bit(&mut close, 102);
    set_active_player_bit(&mut close, 122);

    let mut close_pkt = WorldPacket::new_empty();
    write_active_player_data_values_update_section(&mut close_pkt, &close);
    assert_eq!(
        close_pkt.into_data(),
        vec![
            0x08, 0x00, 0x00, 0x00, // group0: block 3
            0x00, 0x00, // group1
            0x04, 0x00, 0x00, 0x40, // block 3: bits 102, 122
            0x80, // PetStable.has_value() = 1 flushed to full byte
            0xA0, // StableInfo mask = 0x05 (parent + StableMaster)
            0x00, 0x00, // StableMaster = EMPTY
        ]
    );

    // Partial mask verifies 54261 order: PetFlags (0x40) & PetLoyalty (0x80) precede Name (0x20).
    let mut partial = WorldPacket::new_empty();
    write_stable_pet_info_values_update(
        &mut partial,
        &StablePetInfoValuesUpdate {
            stable_pet_mask: 0x01 | 0x02 | 0x40 | 0x80 | 0x20,
            pet_number: 9,
            pet_flags: 0x02,
            pet_loyalty: 5,
            name: "Cat".to_string(),
            ..Default::default()
        },
    );
    assert_eq!(
        partial.into_data(),
        vec![0xE3, 9, 0, 0, 0, 0x02, 5, 3, b'C', b'a', b't']
    );
}

#[test]
fn dynamic_field_update_mask_honors_unfinished_bit_pack_for_size_gt_32() {
    // Unaligned (like StableInfo: 3-bit mask + 32-bit size = 35 bits -> wbit_pos == 3):
    // full 32-bit mask block must stay in the bit-packer (`ReadBits(32)` at 0x142519c86).
    let mut unaligned = WorldPacket::new_empty();
    unaligned.write_bits(0x07, 3);
    write_dynamic_field_update_mask(&mut unaligned, 35, Some(&[0xA5A5_5A5A, 0b101]));
    unaligned.flush_bits();
    let mut reader = WorldPacket::from_bytes(unaligned.data());
    assert_eq!(reader.read_bits(3).unwrap(), 0x07);
    assert_eq!(reader.read_bits(32).unwrap(), 35);
    assert_eq!(reader.read_bits(32).unwrap(), 0xA5A5_5A5A);
    assert_eq!(reader.read_bits(3).unwrap(), 0b101);
    assert_eq!(reader.remaining(), 0);

    // Byte-aligned (`!has_unfinished_bit_pack()`): full 32-bit block uses LE u32 (`0x142519c69`).
    let mut aligned = WorldPacket::new_empty();
    write_dynamic_field_update_mask(&mut aligned, 35, Some(&[0x1234_5678, 0b101]));
    aligned.flush_bits();
    let mut aligned_reader = WorldPacket::from_bytes(aligned.data());
    assert_eq!(aligned_reader.read_bits(32).unwrap(), 35);
    assert_eq!(aligned_reader.read_uint32().unwrap(), 0x1234_5678);
    assert_eq!(aligned_reader.read_bits(3).unwrap(), 0b101);
    assert_eq!(aligned_reader.remaining(), 0);
}
