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
        self.write_through_elapsed_with_flags(pkt, 0, 0);
    }

    fn write_through_elapsed_with_flags(
        &self,
        pkt: &mut WorldPacket,
        flags: u32,
        elapsed_secs: i64,
    ) {
        pkt.write_uint32(self.id);
        pkt.write_uint64(self.quantity);
        pkt.write_packed_guid(&self.player);
        pkt.write_uint32(0); // Unused_10_1_5
        pkt.write_uint32(flags);
        pkt.write_uint32(self.packed_date);
        pkt.write_int64(elapsed_secs); // Duration<Seconds, int64>
    }
}

pub struct CriteriaUpdate(pub AchievementProgress);

impl CriteriaUpdate {
    /// Serialize `SMSG_CRITERIA_UPDATE` with explicit timed-criterion `flags` and
    /// `elapsed_secs` (`AchievementMgr.cpp:561-599`: `flags = 1` when `timedCompleted`
    /// is true on `StartCriteria`, `elapsed_secs = 0`, `CreationTime = 0`).
    #[must_use]
    pub fn to_timed_bytes_like_cpp(
        progress: AchievementProgress,
        flags: u32,
        elapsed_secs: i64,
    ) -> Vec<u8> {
        let mut pkt = WorldPacket::new_server(ServerOpcodes::CriteriaUpdate);
        progress.write_through_elapsed_with_flags(&mut pkt, flags, elapsed_secs);
        pkt.write_int64(0);
        pkt.write_bit(false);
        pkt.flush_bits();
        pkt.into_data()
    }
}

impl ServerPacket for CriteriaUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::CriteriaUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        self.0.write_through_elapsed(pkt);
        pkt.write_int64(0); // CriteriaUpdate::CreationTime is Timestamp<int64>.
        pkt.write_bit(false);
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Achievement::CriteriaDeleted` (`SMSG_CRITERIA_DELETED`, `0x26e7`,
/// `AchievementPackets.cpp:115-120`, `CONNECTION_TYPE_INSTANCE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CriteriaDeleted {
    pub criteria_id: u32,
}

impl ServerPacket for CriteriaDeleted {
    const OPCODE: ServerOpcodes = ServerOpcodes::CriteriaDeleted;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.criteria_id);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarnedAchievement {
    pub id: u32,
    pub packed_date: u32,
    pub owner: ObjectGuid,
    pub realm: u32,
}

impl EarnedAchievement {
    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.id);
        pkt.write_uint32(self.packed_date);
        pkt.write_packed_guid(&self.owner);
        pkt.write_uint32(self.realm);
        pkt.write_uint32(self.realm);
    }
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
            earned.write(pkt);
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

/// C++ `WorldPackets::Achievement::BroadcastAchievement` (`SMSG_BROADCAST_ACHIEVEMENT`,
/// `0x2BBC`, `AchievementPackets.h:155-166`, `AchievementPackets.cpp:144-153`,
/// `CONNECTION_TYPE_REALM`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BroadcastAchievement {
    pub name: String,
    pub player_guid: ObjectGuid,
    pub achievement_id: u32,
    pub guild_achievement: bool,
}

impl ServerPacket for BroadcastAchievement {
    const OPCODE: ServerOpcodes = ServerOpcodes::BroadcastAchievement;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_bits(self.name.len() as u32, 7);
        pkt.write_bit(self.guild_achievement);
        pkt.flush_bits();
        pkt.write_packed_guid(&self.player_guid);
        pkt.write_uint32(self.achievement_id);
        pkt.write_string(&self.name);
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

impl AccountCriteriaUpdate {
    /// Encode `SMSG_ACCOUNT_CRITERIA_UPDATE` (`0x2868`, `AchievementPackets.cpp:108-113`)
    /// with explicit C++ `CriteriaProgress::Flags` (`1` while timed active) and `TimeFromStart`
    /// (`elapsed_secs`) matching `PlayerAchievementMgr::SendCriteriaUpdate` (`AchievementMgr.cpp:561-583`).
    #[must_use]
    pub fn to_timed_bytes_like_cpp(
        progress: AchievementProgress,
        flags: u32,
        elapsed_secs: i64,
    ) -> Vec<u8> {
        let mut pkt = WorldPacket::new_server(Self::OPCODE);
        progress.write_through_elapsed_with_flags(&mut pkt, flags, elapsed_secs);
        pkt.write_int64(0); // TimeFromCreate
        pkt.write_bit(false); // RafAcceptanceID.has_value()
        pkt.flush_bits();
        pkt.into_data()
    }
}

impl ServerPacket for AccountCriteriaUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::AccountCriteriaUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        self.0.write_through_elapsed(pkt);
        pkt.write_int64(0); // TimeFromCreate
        pkt.write_bit(false); // RafAcceptanceID.has_value()
        pkt.flush_bits();
    }
}

/// C++ `WorldPackets::Achievement::GuildCriteriaProgress` (`AchievementPackets.h:168-178`,
/// `AchievementPackets.cpp:159-169`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuildCriteriaProgress {
    pub criteria_id: i32,
    pub date_created: i64,
    pub date_started: i64,
    /// Packed `WowTime::GetPackedTime()` (`uint32`), serialized widened as `int64` on the wire
    /// per `AchievementPackets.cpp:164`.
    pub packed_date_updated: u32,
    pub quantity: u64,
    pub player_guid: ObjectGuid,
    pub unused_10_1_5: i32,
    pub flags: i32,
}

/// C++ `WorldPackets::Achievement::GuildCriteriaUpdate` (`SMSG_GUILD_CRITERIA_UPDATE`, `0x29c4`,
/// `AchievementPackets.cpp:155-172`).
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct GuildCriteriaUpdate {
    pub progress: Vec<GuildCriteriaProgress>,
}

impl ServerPacket for GuildCriteriaUpdate {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildCriteriaUpdate;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.progress.len() as u32);
        for progress in &self.progress {
            pkt.write_int32(progress.criteria_id);
            pkt.write_int64(progress.date_created);
            pkt.write_int64(progress.date_started);
            pkt.write_int64(i64::from(progress.packed_date_updated));
            pkt.write_uint64(progress.quantity);
            pkt.write_packed_guid(&progress.player_guid);
            pkt.write_int32(progress.unused_10_1_5);
            pkt.write_int32(progress.flags);
        }
    }
}

/// C++ `WorldPackets::Achievement::GuildCriteriaDeleted` (`SMSG_GUILD_CRITERIA_DELETED`, `0x29c7`,
/// `AchievementPackets.cpp:174-180`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuildCriteriaDeleted {
    pub guild_guid: ObjectGuid,
    pub criteria_id: i32,
}

impl ServerPacket for GuildCriteriaDeleted {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildCriteriaDeleted;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guild_guid);
        pkt.write_int32(self.criteria_id);
    }
}

/// C++ `WorldPackets::Achievement::GuildAchievementDeleted` (`SMSG_GUILD_ACHIEVEMENT_DELETED`,
/// `0x29c6`, `AchievementPackets.cpp:187-194`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuildAchievementDeleted {
    pub guild_guid: ObjectGuid,
    pub achievement_id: u32,
    pub packed_time_deleted: u32,
}

impl ServerPacket for GuildAchievementDeleted {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildAchievementDeleted;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guild_guid);
        pkt.write_uint32(self.achievement_id);
        pkt.write_uint32(self.packed_time_deleted);
    }
}

/// C++ `WorldPackets::Achievement::GuildAchievementEarned` (`SMSG_GUILD_ACHIEVEMENT_EARNED`,
/// `0x29c5`, `AchievementPackets.cpp:196-203`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuildAchievementEarned {
    pub guild_guid: ObjectGuid,
    pub achievement_id: u32,
    pub packed_time_earned: u32,
}

impl ServerPacket for GuildAchievementEarned {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildAchievementEarned;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guild_guid);
        pkt.write_uint32(self.achievement_id);
        pkt.write_uint32(self.packed_time_earned);
    }
}

/// C++ `WorldPackets::Achievement::AllGuildAchievements` (`SMSG_ALL_GUILD_ACHIEVEMENTS`, `0x29b8`,
/// `AchievementPackets.cpp:205-213`).
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct AllGuildAchievements {
    pub earned: Vec<EarnedAchievement>,
}

impl ServerPacket for AllGuildAchievements {
    const OPCODE: ServerOpcodes = ServerOpcodes::AllGuildAchievements;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint32(self.earned.len() as u32);
        for earned in &self.earned {
            earned.write(pkt);
        }
    }
}

/// C++ `WorldPackets::Achievement::GuildAchievementMembers` (`SMSG_GUILD_ACHIEVEMENT_MEMBERS`,
/// `0x29c8`, `AchievementPackets.cpp:228-237`).
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct GuildAchievementMembers {
    pub guild_guid: ObjectGuid,
    pub achievement_id: i32,
    pub members: Vec<ObjectGuid>,
}

impl ServerPacket for GuildAchievementMembers {
    const OPCODE: ServerOpcodes = ServerOpcodes::GuildAchievementMembers;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_packed_guid(&self.guild_guid);
        pkt.write_int32(self.achievement_id);
        pkt.write_uint32(self.members.len() as u32);
        for member in &self.members {
            pkt.write_packed_guid(member);
        }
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

    #[test]
    fn guild_achievement_packets_serialize_with_exact_343_opcodes_and_layout() {
        let guild_guid = ObjectGuid::create_guild(wow_core::guid::HighGuid::Guild, 1, 77);
        let player_guid = ObjectGuid::create_player(1, 9001);

        let all = AllGuildAchievements {
            earned: vec![EarnedAchievement {
                id: 5000,
                packed_date: 0x1122_3344,
                owner: ObjectGuid::EMPTY,
                realm: 0,
            }],
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([all[0], all[1]]),
            ServerOpcodes::AllGuildAchievements as u16
        );
        // 2 opcode + 4 count + 4 id + 4 date + 2 empty packed guid + 4 vrealm + 4 nrealm = 24
        assert_eq!(all.len(), 24);
        assert_eq!(u32::from_le_bytes([all[2], all[3], all[4], all[5]]), 1);
        assert_eq!(u32::from_le_bytes([all[6], all[7], all[8], all[9]]), 5000);
        assert_eq!(
            u32::from_le_bytes([all[10], all[11], all[12], all[13]]),
            0x1122_3344
        );

        let earned = GuildAchievementEarned {
            guild_guid,
            achievement_id: 5000,
            packed_time_earned: 0x5566_7788,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([earned[0], earned[1]]),
            ServerOpcodes::GuildAchievementEarned as u16
        );
        assert_eq!(
            u32::from_le_bytes(
                earned[earned.len() - 8..earned.len() - 4]
                    .try_into()
                    .unwrap()
            ),
            5000
        );
        assert_eq!(
            u32::from_le_bytes(earned[earned.len() - 4..].try_into().unwrap()),
            0x5566_7788
        );

        let deleted = GuildAchievementDeleted {
            guild_guid,
            achievement_id: 5000,
            packed_time_deleted: 0x5566_7788,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([deleted[0], deleted[1]]),
            ServerOpcodes::GuildAchievementDeleted as u16
        );
        assert_eq!(&deleted[2..], &earned[2..]);

        let crit_del = GuildCriteriaDeleted {
            guild_guid,
            criteria_id: 14_001,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([crit_del[0], crit_del[1]]),
            ServerOpcodes::GuildCriteriaDeleted as u16
        );
        assert_eq!(
            i32::from_le_bytes(crit_del[crit_del.len() - 4..].try_into().unwrap()),
            14_001
        );

        let crit_upd = GuildCriteriaUpdate {
            progress: vec![GuildCriteriaProgress {
                criteria_id: 14_001,
                date_created: 0,
                date_started: 0,
                packed_date_updated: 0x8000_0001,
                quantity: 99,
                player_guid,
                unused_10_1_5: 0,
                flags: 2,
            }],
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([crit_upd[0], crit_upd[1]]),
            ServerOpcodes::GuildCriteriaUpdate as u16
        );
        assert_eq!(
            u32::from_le_bytes([crit_upd[2], crit_upd[3], crit_upd[4], crit_upd[5]]),
            1
        );
        assert_eq!(
            i32::from_le_bytes([crit_upd[6], crit_upd[7], crit_upd[8], crit_upd[9]]),
            14_001
        );
        // Zero-extended `uint32 WowTime::GetPackedTime()` cast to `int64` at offset 26..34.
        assert_eq!(
            i64::from_le_bytes(crit_upd[26..34].try_into().unwrap()),
            0x0000_0000_8000_0001
        );
        assert_eq!(u64::from_le_bytes(crit_upd[34..42].try_into().unwrap()), 99);
        assert_eq!(
            i32::from_le_bytes(crit_upd[crit_upd.len() - 4..].try_into().unwrap()),
            2
        );

        let members = GuildAchievementMembers {
            guild_guid,
            achievement_id: 5000,
            members: vec![player_guid],
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([members[0], members[1]]),
            ServerOpcodes::GuildAchievementMembers as u16
        );
        assert!(members.len() > crit_del.len() + 4);
    }

    #[test]
    fn criteria_deleted_and_timed_criteria_update_match_cpp_54261() {
        let del = CriteriaDeleted { criteria_id: 7_264 }.to_bytes();
        assert_eq!(del.len(), 6);
        assert_eq!(
            u16::from_le_bytes([del[0], del[1]]),
            ServerOpcodes::CriteriaDeleted as u16
        );
        assert_eq!(u32::from_le_bytes([del[2], del[3], del[4], del[5]]), 7_264);

        let progress = AchievementProgress {
            id: 7_264,
            quantity: 0,
            player: ObjectGuid::EMPTY, // 2-byte packed GUID
            packed_date: 0x0102_0304,
        };
        let untimed = CriteriaUpdate(progress).to_bytes();
        let timed = CriteriaUpdate::to_timed_bytes_like_cpp(progress, 1, 15);
        assert_eq!(timed.len(), untimed.len());
        assert_eq!(
            CriteriaUpdate::to_timed_bytes_like_cpp(progress, 0, 0),
            untimed
        );
        // Layout: 2B opcode + 4B id + 8B qty + 2B empty guid + 4B unused = offset 20 -> 4B flags, 4B date, 8B elapsed.
        assert_eq!(u32::from_le_bytes(timed[20..24].try_into().unwrap()), 1);
        assert_eq!(
            u32::from_le_bytes(timed[24..28].try_into().unwrap()),
            0x0102_0304
        );
        assert_eq!(i64::from_le_bytes(timed[28..36].try_into().unwrap()), 15);

        let acct_untimed = AccountCriteriaUpdate(progress).to_bytes();
        let acct_timed = AccountCriteriaUpdate::to_timed_bytes_like_cpp(progress, 1, 15);
        assert_eq!(
            u16::from_le_bytes([acct_timed[0], acct_timed[1]]),
            ServerOpcodes::AccountCriteriaUpdate as u16
        );
        assert_eq!(acct_timed.len(), acct_untimed.len());
        assert_eq!(
            AccountCriteriaUpdate::to_timed_bytes_like_cpp(progress, 0, 0),
            acct_untimed
        );
        assert_eq!(
            u32::from_le_bytes(acct_timed[20..24].try_into().unwrap()),
            1
        );
        assert_eq!(
            u32::from_le_bytes(acct_timed[24..28].try_into().unwrap()),
            0x0102_0304
        );
        assert_eq!(
            i64::from_le_bytes(acct_timed[28..36].try_into().unwrap()),
            15
        );
    }

    #[test]
    fn broadcast_achievement_matches_cpp_343_wire_layout() {
        let player_guid = ObjectGuid::create_player(1, 42);
        let bytes = BroadcastAchievement {
            name: "Arthas".to_string(),
            player_guid,
            achievement_id: 4576,
            guild_achievement: true,
        }
        .to_bytes();
        assert_eq!(
            u16::from_le_bytes([bytes[0], bytes[1]]),
            ServerOpcodes::BroadcastAchievement as u16
        );
        let mut r = WorldPacket::from_bytes(&bytes[2..]);
        let len = r.read_bits(7).unwrap();
        let is_guild = r.read_bit().unwrap();
        r.reset_bits();
        assert_eq!(len, 6);
        assert!(is_guild);
        assert_eq!(r.read_packed_guid().unwrap(), player_guid);
        assert_eq!(r.read_uint32().unwrap(), 4576);
        assert_eq!(r.read_string(len as usize).unwrap(), "Arthas");
        assert!(r.is_empty());
    }
}
