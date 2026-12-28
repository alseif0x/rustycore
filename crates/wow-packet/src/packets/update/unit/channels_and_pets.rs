//! Channels and pets packets.
//!
//! Separated from unit.rs under #689.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtifactPowerValuesUpdate {
    pub artifact_power_id: i16,
    pub purchased_rank: u8,
    pub current_rank_with_bonus: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UnitChannelValuesUpdate {
    pub spell_id: i32,
    pub spell_visual_id: i32,
}

/// One pet entry in `ActivePlayerData::PetStable` (`UF::StablePetInfo`).
///
/// Intentional `3.4.3.54261` binary departure from `woltk-trinity-legacy`'s
/// Retail `PetSlot (u32)` layout (`UpdateFields.cpp:2730-2785`):
/// - `WowClassic.exe 3.4.3.54261` `StableInfo::ReadCreate` (`0x142506eb9..0x142506f9d`,
///   stride `0x94`) reads `PetNumber (u32)`, `CreatureID (u32)`, `DisplayID (u32)`,
///   `ExperienceLevel (u32)`, `PetFlags (u8)`, `PetLoyalty (u8)`, `Name (u8 len + bytes)`.
/// - `StableInfo::ReadUpdate` (`0x142519de1..0x142519ed8`) reads an 8-bit `changesMask`:
///   `0x01` parent, `0x02` `PetNumber`, `0x04` `CreatureID`, `0x08` `DisplayID`,
///   `0x10` `ExperienceLevel`, `0x40` `PetFlags`, `0x80` `PetLoyalty`, then `0x20`
///   (with `0x01`) `Name` (`u8 len + bytes`, inline buffer max 127 bytes + NUL).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StablePetInfoValuesUpdate {
    pub stable_pet_mask: u8,
    pub pet_number: u32,
    pub creature_id: u32,
    pub display_id: u32,
    pub experience_level: u32,
    pub name: String,
    pub pet_flags: u8,
    pub pet_loyalty: u8,
}

pub(in crate::packets::update) fn write_artifact_power_values_update(
    buf: &mut WorldPacket,
    data: &ArtifactPowerValuesUpdate,
) {
    buf.write_int16(data.artifact_power_id);
    buf.write_uint8(data.purchased_rank);
    buf.write_uint8(data.current_rank_with_bonus);
}

pub(super) fn write_unit_channel_values_update(
    buf: &mut WorldPacket,
    data: &UnitChannelValuesUpdate,
) {
    buf.write_int32(data.spell_id);
    buf.write_int32(data.spell_visual_id);
}

fn stable_pet_name_wire_bytes(name: &str) -> &[u8] {
    let mut len = name.len().min(127);
    while !name.is_char_boundary(len) {
        len -= 1;
    }
    &name.as_bytes()[..len]
}

/// Serialize one `UF::StablePetInfo` entry inside `ActivePlayerData::WriteCreate`
/// (`WowClassic.exe 3.4.3.54261` `StableInfo::ReadCreate`, `0x142506eb9..0x142506f9d`).
pub fn write_stable_pet_info_create(buf: &mut WorldPacket, data: &StablePetInfoValuesUpdate) {
    buf.write_uint32(data.pet_number);
    buf.write_uint32(data.creature_id);
    buf.write_uint32(data.display_id);
    buf.write_uint32(data.experience_level);
    buf.write_uint8(data.pet_flags);
    buf.write_uint8(data.pet_loyalty);
    let name = stable_pet_name_wire_bytes(&data.name);
    buf.write_uint8(name.len() as u8);
    buf.write_bytes(name);
}

pub fn write_stable_pet_info_values_update(
    buf: &mut WorldPacket,
    data: &StablePetInfoValuesUpdate,
) {
    let mask = data.stable_pet_mask;
    buf.write_bits(mask as u32, 8);

    buf.flush_bits();
    if mask & 0x01 != 0 {
        if mask & 0x02 != 0 {
            buf.write_uint32(data.pet_number);
        }
        if mask & 0x04 != 0 {
            buf.write_uint32(data.creature_id);
        }
        if mask & 0x08 != 0 {
            buf.write_uint32(data.display_id);
        }
        if mask & 0x10 != 0 {
            buf.write_uint32(data.experience_level);
        }
        if mask & 0x40 != 0 {
            buf.write_uint8(data.pet_flags);
        }
        if mask & 0x80 != 0 {
            buf.write_uint8(data.pet_loyalty);
        }
        if mask & 0x20 != 0 {
            let name = stable_pet_name_wire_bytes(&data.name);
            buf.write_uint8(name.len() as u8);
            buf.write_bytes(name);
        }
    }
    buf.flush_bits();
}
