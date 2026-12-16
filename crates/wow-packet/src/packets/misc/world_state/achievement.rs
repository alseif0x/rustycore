//! AchievementPackets.cpp, client build 54261.
use super::*;

#[derive(Clone, Copy, Debug)]
pub struct AchievementProgress {
    pub id: u32,
    pub quantity: u64,
    pub player: ObjectGuid,
    pub packed_date: u32,
}

impl AchievementProgress {
    fn write_through_elapsed(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.id);
        pkt.write_uint64(self.quantity);
        pkt.write_packed_guid(&self.player);
        pkt.write_uint32(0); // Unused_10_1_5
        pkt.write_uint32(0); // Untimed criterion flags
        pkt.write_uint32(self.packed_date);
        pkt.write_int64(0); // Duration<Seconds, int64>
    }
}

pub struct CriteriaUpdate(pub AchievementProgress);

impl ServerPacket for CriteriaUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::CriteriaUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        self.0.write_through_elapsed(pkt);
        pkt.write_int64(0); // CriteriaUpdate::CreationTime is Timestamp<int64>.
        pkt.write_bit(false);
        pkt.flush_bits();
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EarnedAchievement {
    pub id: u32,
    pub packed_date: u32,
    pub owner: ObjectGuid,
    pub realm: u32,
}

#[derive(Default)]
pub struct AllAchievementData {
    pub earned: Vec<EarnedAchievement>,
    pub progress: Vec<AchievementProgress>,
}

impl ServerPacket for AllAchievementData {
    const OPCODE: ServerOpcodes = ServerOpcodes::AllAchievementData;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.earned.len() as u32);
        pkt.write_uint32(self.progress.len() as u32);
        for earned in &self.earned {
            pkt.write_uint32(earned.id);
            pkt.write_uint32(earned.packed_date);
            pkt.write_packed_guid(&earned.owner);
            pkt.write_uint32(earned.realm);
            pkt.write_uint32(earned.realm);
        }
        for progress in &self.progress {
            progress.write_through_elapsed(pkt);
            pkt.write_int64(0); // TimeFromCreate
            pkt.write_bit(false);
            pkt.flush_bits();
        }
    }
}

pub struct AchievementEarned(pub EarnedAchievement);

impl ServerPacket for AchievementEarned {
    const OPCODE: ServerOpcodes = ServerOpcodes::AchievementEarned;

    fn write(&self, pkt: &mut WorldPacket) {
        let earned = &self.0;
        pkt.write_packed_guid(&earned.owner);
        pkt.write_packed_guid(&earned.owner);
        pkt.write_uint32(earned.id);
        pkt.write_uint32(earned.packed_date);
        pkt.write_uint32(earned.realm);
        pkt.write_uint32(earned.realm);
        pkt.write_bit(false);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Achievement::AllAccountCriteria` (`SMSG_ALL_ACCOUNT_CRITERIA`, `0x2571`,
/// `AchievementPackets.cpp:72-79`).
#[derive(Default, Clone, Debug)]
pub struct AllAccountCriteria {
    pub progress: Vec<AchievementProgress>,
}

impl ServerPacket for AllAccountCriteria {
    const OPCODE: ServerOpcodes = ServerOpcodes::AllAccountCriteria;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.progress.len() as u32);
        for progress in &self.progress {
            progress.write_through_elapsed(pkt);
            pkt.write_int64(0); // TimeFromCreate
            pkt.write_bit(false); // RafAcceptanceID.has_value()
            pkt.flush_bits();
        }
    }
}

/// C++ `WorldPackets::Achievement::AccountCriteriaUpdate` (`SMSG_ACCOUNT_CRITERIA_UPDATE`,
/// `0x2868`, `AchievementPackets.cpp:108-113`).
#[derive(Clone, Copy, Debug)]
pub struct AccountCriteriaUpdate(pub AchievementProgress);

impl ServerPacket for AccountCriteriaUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::AccountCriteriaUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        self.0.write_through_elapsed(pkt);
        pkt.write_int64(0); // TimeFromCreate
        pkt.write_bit(false); // RafAcceptanceID.has_value()
        pkt.flush_bits();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_criteria_packets_serialize_with_exact_343_opcodes_and_layout() {
        let acct_guid = ObjectGuid::create_player(1, 9001);
        let progress = AchievementProgress {
            id: 5001,
            quantity: 42,
            player: acct_guid,
            packed_date: 0x1A2B_3C4D,
        };

        let update_bytes = AccountCriteriaUpdate(progress).to_bytes();
        let char_update_bytes = CriteriaUpdate(progress).to_bytes();
        assert_eq!(
            u16::from_le_bytes([update_bytes[0], update_bytes[1]]),
            ServerOpcodes::AccountCriteriaUpdate as u16
        );
        // Exact wire-body parity with `CriteriaUpdate` (`AchievementPackets.cpp:89-113`).
        assert_eq!(&update_bytes[2..], &char_update_bytes[2..]);

        let all_bytes = AllAccountCriteria {
            progress: vec![progress],
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([all_bytes[0], all_bytes[1]]),
            ServerOpcodes::AllAccountCriteria as u16
        );
        assert_eq!(
            u32::from_le_bytes([all_bytes[2], all_bytes[3], all_bytes[4], all_bytes[5]]),
            1
        );
        assert_eq!(&all_bytes[6..], &update_bytes[2..]);
    }
}
