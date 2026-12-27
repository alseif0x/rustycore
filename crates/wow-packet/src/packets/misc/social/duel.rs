// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Duel lifecycle packets (`DuelPackets.cpp:30-79` / `DuelPackets.h`).

use super::*;

/// C++ `WorldPackets::Duel::DuelOutOfBounds` (`SMSG_DUEL_OUT_OF_BOUNDS`, `0x2942`, `INSTANCE`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DuelOutOfBounds;

impl ServerPacket for DuelOutOfBounds {
    const OPCODE: ServerOpcodes = ServerOpcodes::DuelOutOfBounds;

    fn write(&self, _pkt: &mut WorldPacket) {}
}

/// C++ `WorldPackets::Duel::DuelInBounds` (`SMSG_DUEL_IN_BOUNDS`, `0x2943`, `INSTANCE`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DuelInBounds;

impl ServerPacket for DuelInBounds {
    const OPCODE: ServerOpcodes = ServerOpcodes::DuelInBounds;

    fn write(&self, _pkt: &mut WorldPacket) {}
}

/// C++ `WorldPackets::Duel::DuelComplete` (`SMSG_DUEL_COMPLETE`, `0x2945`, `INSTANCE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuelComplete {
    pub started: bool,
}

impl ServerPacket for DuelComplete {
    const OPCODE: ServerOpcodes = ServerOpcodes::DuelComplete;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bit(self.started);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Duel::DuelWinner` (`SMSG_DUEL_WINNER`, `0x2946`, `INSTANCE`).
///
/// Wire layout (`DuelPackets.cpp:68-79`):
/// - `WriteBits(BeatenName.size(), 6)`
/// - `WriteBits(WinnerName.size(), 6)`
/// - `WriteBit(Fled)`
/// - `FlushBits()` (implicit before `uint32` in TrinityCore `ByteBuffer`)
/// - `uint32 BeatenVirtualRealmAddress`
/// - `uint32 WinnerVirtualRealmAddress`
/// - `WriteString(BeatenName)`
/// - `WriteString(WinnerName)`
///
/// Note on C++ 3.4.3 `Player::DuelComplete` (`Player.cpp:7555-7560`):
/// - For `DUEL_WON`, C++ populates `beaten_name = opponent->GetName()` (winner) and
///   `winner_name = this->GetName()` (loser) with `fled = false`, matching the 3.4.3
///   client's `DUEL_WINNER_KNOCKOUT` vs `DUEL_WINNER_RETREAT` string argument order.
/// - For `DUEL_FLED`, C++ populates `beaten_name = this->GetName()` (fleer) and
///   `winner_name = opponent->GetName()` (winner) with `fled = true`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuelWinner {
    pub beaten_name: String,
    pub winner_name: String,
    pub beaten_virtual_realm_address: u32,
    pub winner_virtual_realm_address: u32,
    pub fled: bool,
}

impl ServerPacket for DuelWinner {
    const OPCODE: ServerOpcodes = ServerOpcodes::DuelWinner;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.beaten_name.len() as u32, 6);
        pkt.write_bits(self.winner_name.len() as u32, 6);
        pkt.write_bit(self.fled);
        pkt.flush_bits();
        pkt.write_uint32(self.beaten_virtual_realm_address);
        pkt.write_uint32(self.winner_virtual_realm_address);
        pkt.write_string(&self.beaten_name);
        pkt.write_string(&self.winner_name);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duel_out_of_bounds_and_in_bounds_have_empty_payloads_like_cpp() {
        let oob = DuelOutOfBounds.to_bytes();
        let mut oob_pkt = WorldPacket::from_bytes(&oob);
        assert_eq!(
            oob_pkt.server_opcode(),
            Some(ServerOpcodes::DuelOutOfBounds)
        );
        oob_pkt.skip_opcode();
        assert_eq!(oob_pkt.remaining(), 0);

        let ib = DuelInBounds.to_bytes();
        let mut ib_pkt = WorldPacket::from_bytes(&ib);
        assert_eq!(ib_pkt.server_opcode(), Some(ServerOpcodes::DuelInBounds));
        ib_pkt.skip_opcode();
        assert_eq!(ib_pkt.remaining(), 0);
    }

    #[test]
    fn duel_complete_encodes_started_bit_like_cpp() {
        for started in [false, true] {
            let bytes = DuelComplete { started }.to_bytes();
            let mut pkt = WorldPacket::from_bytes(&bytes);
            assert_eq!(pkt.server_opcode(), Some(ServerOpcodes::DuelComplete));
            pkt.skip_opcode();
            assert_eq!(pkt.read_bit().unwrap(), started);
            assert_eq!(pkt.remaining(), 0);
        }
    }

    #[test]
    fn duel_winner_encodes_exact_343_wire_layout_like_cpp() {
        let bytes = DuelWinner {
            beaten_name: "Arthas".to_string(),
            winner_name: "Uther".to_string(),
            beaten_virtual_realm_address: 0x0102_0304,
            winner_virtual_realm_address: 0x0506_0708,
            fled: true,
        }
        .to_bytes();
        let mut pkt = WorldPacket::from_bytes(&bytes);
        assert_eq!(pkt.server_opcode(), Some(ServerOpcodes::DuelWinner));
        pkt.skip_opcode();
        let beaten_len = pkt.read_bits(6).unwrap() as usize;
        let winner_len = pkt.read_bits(6).unwrap() as usize;
        let fled = pkt.read_bit().unwrap();
        assert_eq!(beaten_len, 6);
        assert_eq!(winner_len, 5);
        assert!(fled);
        assert_eq!(pkt.read_uint32().unwrap(), 0x0102_0304);
        assert_eq!(pkt.read_uint32().unwrap(), 0x0506_0708);
        assert_eq!(pkt.read_string(beaten_len).unwrap(), "Arthas");
        assert_eq!(pkt.read_string(winner_len).unwrap(), "Uther");
        assert_eq!(pkt.remaining(), 0);
    }
}
