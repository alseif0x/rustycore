// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Countdown timer packet (`SMSG_START_TIMER = 0x25A5`, `CONNECTION_TYPE_REALM`,
//! `MiscPackets.h:926-943`, `MiscPackets.cpp:752-759`).

use wow_constants::ServerOpcodes;

use crate::ServerPacket;
use crate::world_packet::WorldPacket;

/// C++ `WorldPackets::Misc::StartTimer::Pvp` (`MiscPackets.h:931`).
pub const TIMER_TYPE_PVP_LIKE_CPP: i32 = 0;
/// C++ `WorldPackets::Misc::StartTimer::ChallengeMode` (`MiscPackets.h:932`).
pub const TIMER_TYPE_CHALLENGE_MODE_LIKE_CPP: i32 = 1;
/// C++ `WorldPackets::Misc::StartTimer::PlayerCountdown` (`MiscPackets.h:933`).
pub const TIMER_TYPE_PLAYER_COUNTDOWN_LIKE_CPP: i32 = 2;

/// C++ `WorldPackets::Misc::StartTimer` (`SMSG_START_TIMER = 0x25A5`,
/// `CONNECTION_TYPE_REALM`, `MiscPackets.h:926-943`, `MiscPackets.cpp:752-759`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartTimer {
    pub total_time: i32,
    pub time_left: i32,
    pub timer_type: i32,
}

impl StartTimer {
    #[must_use]
    pub const fn new(total_time: i32, time_left: i32, timer_type: i32) -> Self {
        Self {
            total_time,
            time_left,
            timer_type,
        }
    }
}

impl ServerPacket for StartTimer {
    const OPCODE: ServerOpcodes = ServerOpcodes::StartTimer;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_int32(self.total_time);
        pkt.write_int32(self.time_left);
        pkt.write_int32(self.timer_type);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_timer_encodes_opcode_0x25a5_and_exact_14_byte_cpp_343_wire_frame() {
        let bytes = StartTimer::new(120, 110, TIMER_TYPE_PVP_LIKE_CPP).to_bytes();
        assert_eq!(bytes.len(), 14);

        let mut expected = Vec::with_capacity(14);
        expected.extend_from_slice(&0x25a5_u16.to_le_bytes());
        expected.extend_from_slice(&120_i32.to_le_bytes());
        expected.extend_from_slice(&110_i32.to_le_bytes());
        expected.extend_from_slice(&TIMER_TYPE_PVP_LIKE_CPP.to_le_bytes());
        assert_eq!(bytes, expected);

        for timer_type in [
            TIMER_TYPE_PVP_LIKE_CPP,
            TIMER_TYPE_CHALLENGE_MODE_LIKE_CPP,
            TIMER_TYPE_PLAYER_COUNTDOWN_LIKE_CPP,
        ] {
            let raw = StartTimer::new(60, 45, timer_type).to_bytes();
            assert_eq!(raw.len(), 14);
            let mut reader = WorldPacket::from_bytes(&raw);
            assert_eq!(reader.read_uint16().expect("opcode"), 0x25a5);
            assert_eq!(reader.read_int32().expect("total_time"), 60);
            assert_eq!(reader.read_int32().expect("time_left"), 45);
            assert_eq!(reader.read_int32().expect("timer_type"), timer_type);
            assert!(reader.is_empty());
        }
    }
}
