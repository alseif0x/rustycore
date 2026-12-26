// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! WotLK `3.4.3.54261` Death Knight rune wire packets.
//!
//! Verified against `WowClassic.exe` `3.4.3.54261` decrypted `.text` readers and
//! TrinityCore 3.4.3 `SpellPackets.cpp` / `Opcodes.cpp`:
//! - `0x140718f40`: `RuneData` (`Start: u8`, `Count: u8`, `Cooldowns.len(): u32`, `Cooldowns: [u8]`)
//! - `0x140749b3e`: `SMSG_RESYNC_RUNES` (`0x2C5C`, `CONNECTION_TYPE_REALM`): `RuneData`
//! - `0x140749bad`: `SMSG_CONVERT_RUNE` (`0x2C5D`, `CONNECTION_TYPE_REALM`): `RuneData`, `Index: u32`, `RuneType: u32`
//! - `SMSG_ADD_RUNE_POWER` (`0x26B8`, `CONNECTION_TYPE_INSTANCE`, `SpellPackets.cpp:933-938`): `AddedRunesMask: u32`
//! - `SMSG_RUNE_REGEN_DEBUG` (`0x25B6`, `CONNECTION_TYPE_REALM`): `Count: u32`, `RuneRegen: [i32]`

use wow_constants::ServerOpcodes;

use crate::ServerPacket;
use crate::world_packet::{PacketError, WorldPacket};

use super::RuneData;

/// Upper bound when decoding wire `RuneData::Cooldowns` (WotLK DK uses 6 slots;
/// TrinityCore `MAX_RUNES` is 7).
const MAX_RUNE_COOLDOWNS_WIRE_LIKE_CPP: usize = 16;

/// Upper bound when decoding wire `SMSG_RUNE_REGEN_DEBUG` entries.
const MAX_RUNE_REGEN_DEBUG_ENTRIES_WIRE_LIKE_CPP: usize = 64;

/// `3.4.3.54261` wire `RuneData` (`0x140718f40`, `SpellPackets.cpp:341-350`).
///
/// Layout:
/// - `start: u8` — 6-bit mask of ready runes before the transition (or `0x3F` on resync/create).
/// - `count: u8` — 6-bit mask of ready runes after the transition (`bit i = 1` iff slot `i` is ready).
/// - `cooldowns_len: u32` — byte length of `cooldowns`.
/// - `cooldowns: [u8; cooldowns_len]` — per-slot elapsed recharge progress (`0` = freshly spent, `255` = ready).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RuneDataWireLikeCpp {
    pub start: u8,
    pub count: u8,
    pub cooldowns: Vec<u8>,
}

impl RuneDataWireLikeCpp {
    #[must_use]
    pub fn from_rune_data(data: &RuneData) -> Self {
        Self {
            start: data.start,
            count: data.count,
            cooldowns: data.cooldowns.clone(),
        }
    }

    #[must_use]
    pub fn into_rune_data(self) -> RuneData {
        RuneData {
            start: self.start,
            count: self.count,
            cooldowns: self.cooldowns,
        }
    }

    pub fn write(&self, pkt: &mut WorldPacket) {
        assert!(
            self.cooldowns.len() <= u32::MAX as usize,
            "RuneData cooldowns count exceeds u32::MAX"
        );
        pkt.write_uint8(self.start);
        pkt.write_uint8(self.count);
        pkt.write_uint32(self.cooldowns.len() as u32);
        if !self.cooldowns.is_empty() {
            pkt.write_bytes(&self.cooldowns);
        }
    }

    pub fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let start = pkt.read_uint8()?;
        let count = pkt.read_uint8()?;
        let len = pkt.read_uint32()? as usize;
        if len > MAX_RUNE_COOLDOWNS_WIRE_LIKE_CPP {
            return Err(PacketError::InvalidArrayCapacity {
                requested: len,
                max: MAX_RUNE_COOLDOWNS_WIRE_LIKE_CPP,
            });
        }
        let cooldowns = if len == 0 {
            Vec::new()
        } else {
            pkt.read_bytes(len)?
        };
        Ok(Self {
            start,
            count,
            cooldowns,
        })
    }
}

impl From<RuneData> for RuneDataWireLikeCpp {
    fn from(data: RuneData) -> Self {
        Self {
            start: data.start,
            count: data.count,
            cooldowns: data.cooldowns,
        }
    }
}

impl From<RuneDataWireLikeCpp> for RuneData {
    fn from(data: RuneDataWireLikeCpp) -> Self {
        data.into_rune_data()
    }
}

/// Write `RuneData` in exact `3.4.3.54261` `0x140718f40` wire layout.
pub fn write_rune_data_wire_like_cpp(pkt: &mut WorldPacket, runes: &RuneData) {
    assert!(
        runes.cooldowns.len() <= u32::MAX as usize,
        "RuneData cooldowns count exceeds u32::MAX"
    );
    pkt.write_uint8(runes.start);
    pkt.write_uint8(runes.count);
    pkt.write_uint32(runes.cooldowns.len() as u32);
    if !runes.cooldowns.is_empty() {
        pkt.write_bytes(&runes.cooldowns);
    }
}

/// Read `RuneData` in exact `3.4.3.54261` `0x140718f40` wire layout.
pub fn read_rune_data_wire_like_cpp(pkt: &mut WorldPacket) -> Result<RuneData, PacketError> {
    RuneDataWireLikeCpp::read(pkt).map(RuneDataWireLikeCpp::into_rune_data)
}

/// `SMSG_RESYNC_RUNES` (`0x2C5C`, `CONNECTION_TYPE_REALM`).
///
/// Verified against `54261` `0x140749b3e` (`call 0x140718f40`) and
/// `SpellPackets.cpp:926-931` / `Opcodes.cpp:2025`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ResyncRunesPkt {
    pub runes: RuneDataWireLikeCpp,
}

impl ResyncRunesPkt {
    pub fn read_body(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            runes: RuneDataWireLikeCpp::read(pkt)?,
        })
    }
}

impl ServerPacket for ResyncRunesPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ResyncRunes;

    fn write(&self, pkt: &mut WorldPacket) {
        self.runes.write(pkt);
    }
}

/// `SMSG_CONVERT_RUNE` (`0x2C5D`, `CONNECTION_TYPE_REALM`).
///
/// Verified against `54261` `0x140749bad`:
/// 1. `0x140749be8`: `call 0x140718f40` (`RuneData`)
/// 2. `0x140749bfd`: `call 0x1402c9a30` (`index: u32`)
/// 3. `0x140749c1b`: `call 0x1402c9a30` (`rune_type: u32`)
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ConvertRunePkt {
    pub runes: RuneDataWireLikeCpp,
    pub index: u32,
    pub rune_type: u32,
}

impl ConvertRunePkt {
    pub fn read_body(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let runes = RuneDataWireLikeCpp::read(pkt)?;
        let index = pkt.read_uint32()?;
        let rune_type = pkt.read_uint32()?;
        Ok(Self {
            runes,
            index,
            rune_type,
        })
    }
}

impl ServerPacket for ConvertRunePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ConvertRune;

    fn write(&self, pkt: &mut WorldPacket) {
        self.runes.write(pkt);
        pkt.write_uint32(self.index);
        pkt.write_uint32(self.rune_type);
    }
}

/// `SMSG_ADD_RUNE_POWER` (`0x26B8`, `CONNECTION_TYPE_INSTANCE`).
///
/// Verified against `SpellPackets.h:924-932`, `SpellPackets.cpp:933-938`,
/// and `Opcodes.cpp:1051`: single `u32` bitmask of activated rune slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AddRunePowerPkt {
    pub added_runes_mask: u32,
}

impl AddRunePowerPkt {
    pub fn read_body(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let added_runes_mask = pkt.read_uint32()?;
        Ok(Self { added_runes_mask })
    }
}

impl ServerPacket for AddRunePowerPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::AddRunePower;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.added_runes_mask);
    }
}

/// `SMSG_RUNE_REGEN_DEBUG` (`0x25B6`, `CONNECTION_TYPE_REALM`).
///
/// Wire layout: `u32` entry count followed by `[i32; count]` per-rune recharge
/// debug values (`Opcodes.cpp:2033`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RuneRegenDebugPkt {
    pub rune_regen: Vec<i32>,
}

impl RuneRegenDebugPkt {
    pub fn read_body(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let count = pkt.read_uint32()? as usize;
        if count > MAX_RUNE_REGEN_DEBUG_ENTRIES_WIRE_LIKE_CPP {
            return Err(PacketError::InvalidArrayCapacity {
                requested: count,
                max: MAX_RUNE_REGEN_DEBUG_ENTRIES_WIRE_LIKE_CPP,
            });
        }
        let mut rune_regen = Vec::with_capacity(count);
        for _ in 0..count {
            rune_regen.push(pkt.read_int32()?);
        }
        Ok(Self { rune_regen })
    }
}

impl ServerPacket for RuneRegenDebugPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::RuneRegenDebug;

    fn write(&self, pkt: &mut WorldPacket) {
        assert!(
            self.rune_regen.len() <= u32::MAX as usize,
            "RuneRegenDebug count exceeds u32::MAX"
        );
        pkt.write_uint32(self.rune_regen.len() as u32);
        for &entry in &self.rune_regen {
            pkt.write_int32(entry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packets::update::{
        PlayerCombatStats, UpdateObject, write_active_player_movement_block_with_runes_like_cpp,
    };
    use wow_core::{ObjectGuid, Position};

    #[test]
    fn resync_runes_matches_54261_wire_layout() {
        let pkt = ResyncRunesPkt {
            runes: RuneDataWireLikeCpp {
                start: 0x3F,
                count: 0x3E,
                cooldowns: vec![0, 255, 255, 255, 255, 255],
            },
        };
        let bytes = pkt.to_bytes();
        assert_eq!(&bytes[..2], &0x2C5C_u16.to_le_bytes());
        assert_eq!(
            &bytes[2..],
            &[
                0x3F, // Start
                0x3E, // Count
                6, 0, 0, 0, // Cooldowns.len() = 6
                0, 255, 255, 255, 255, 255, // Cooldowns
            ]
        );
        let mut reader = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(ResyncRunesPkt::read_body(&mut reader).unwrap(), pkt);
    }

    #[test]
    fn convert_rune_matches_54261_wire_layout() {
        let pkt = ConvertRunePkt {
            runes: RuneDataWireLikeCpp {
                start: 0x3F,
                count: 0x3E,
                cooldowns: vec![0, 255, 255, 255, 255, 255],
            },
            index: 0,
            rune_type: 3, // Death rune
        };
        let bytes = pkt.to_bytes();
        assert_eq!(&bytes[..2], &0x2C5D_u16.to_le_bytes());
        assert_eq!(
            &bytes[2..],
            &[
                0x3F, 0x3E, 6, 0, 0, 0, 0, 255, 255, 255, 255, 255, // RuneData
                0, 0, 0, 0, // Index = 0
                3, 0, 0, 0, // RuneType = 3 (Death)
            ]
        );
        let mut reader = WorldPacket::from_bytes(&bytes[2..]);
        assert_eq!(ConvertRunePkt::read_body(&mut reader).unwrap(), pkt);
    }

    #[test]
    fn add_rune_power_and_regen_debug_match_54261_wire_layout() {
        let add = AddRunePowerPkt {
            added_runes_mask: 0x0000_0005,
        };
        let add_bytes = add.to_bytes();
        assert_eq!(&add_bytes[..2], &0x26B8_u16.to_le_bytes());
        assert_eq!(&add_bytes[2..], &5_u32.to_le_bytes());
        let mut reader = WorldPacket::from_bytes(&add_bytes[2..]);
        assert_eq!(AddRunePowerPkt::read_body(&mut reader).unwrap(), add);

        let dbg = RuneRegenDebugPkt {
            rune_regen: vec![10_000, 8_000, 10_000, 10_000, 10_000, 10_000],
        };
        let dbg_bytes = dbg.to_bytes();
        assert_eq!(&dbg_bytes[..2], &0x25B6_u16.to_le_bytes());
        assert_eq!(&dbg_bytes[2..6], &6_u32.to_le_bytes());
        let mut dbg_reader = WorldPacket::from_bytes(&dbg_bytes[2..]);
        assert_eq!(RuneRegenDebugPkt::read_body(&mut dbg_reader).unwrap(), dbg);
    }

    #[test]
    fn update_object_active_player_has_rune_state_matches_54261_0x14070df6f() {
        let buttons = [0_u32; 180];

        let mut without_runes = WorldPacket::new_empty();
        write_active_player_movement_block_with_runes_like_cpp(&mut without_runes, &buttons, None);
        let without_bytes = without_runes.into_data();
        // 3 bits: 0 (HasSceneInstanceIDs), 0 (HasRuneState), 1 (HasActionButtons) => 0b0010_0000 = 0x20
        assert_eq!(without_bytes[0], 0x20);
        assert_eq!(without_bytes.len(), 1 + 180 * 4);

        let rune_data = RuneData {
            start: 0x3F,
            count: 0x3F,
            cooldowns: vec![255, 255, 255, 255, 255, 255],
        };
        let mut with_runes = WorldPacket::new_empty();
        write_active_player_movement_block_with_runes_like_cpp(
            &mut with_runes,
            &buttons,
            Some(&rune_data),
        );
        let with_bytes = with_runes.into_data();
        // 3 bits: 0 (HasSceneInstanceIDs), 1 (HasRuneState), 1 (HasActionButtons) => 0b0110_0000 = 0x60
        assert_eq!(with_bytes[0], 0x60);
        assert_eq!(with_bytes.len(), 1 + (1 + 1 + 4 + 6) + 180 * 4);
        let mut reader = WorldPacket::from_bytes(&with_bytes[1..]);
        assert_eq!(
            read_rune_data_wire_like_cpp(&mut reader).unwrap(),
            rune_data
        );

        let guid = ObjectGuid::create_player(1, 55);
        let pos = Position::new(1.0, 2.0, 3.0, 0.0);
        let make_create = || {
            UpdateObject::create_player(
                guid,
                1,
                6,
                0,
                55,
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
            )
        };
        let base_create = make_create();
        let mut dk_create = make_create();
        dk_create.set_player_rune_state_like_cpp(Some(rune_data));
        let base_bytes = base_create.to_bytes();
        let dk_bytes = dk_create.to_bytes();
        // Adding a 6-rune RuneData block adds exactly 1 + 1 + 4 + 6 = 12 bytes to CREATE_OBJECT.
        assert_eq!(dk_bytes.len(), base_bytes.len() + 12);
    }
}
