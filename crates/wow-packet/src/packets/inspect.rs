// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Inspect packet definitions: inspect request/response packets.

use crate::packets::character::ChrCustomizationChoice;
use crate::packets::misc::{AllAchievementData, UpdateTalentData};
use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};
use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

/// CMSG_REQUEST_HONOR_STATS.
///
/// C++ `WorldPackets::Inspect::RequestHonorStats::Read` reads a target
/// `ObjectGuid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestHonorStats {
    pub target: ObjectGuid,
}

impl ClientPacket for RequestHonorStats {
    const OPCODE: ClientOpcodes = ClientOpcodes::RequestHonorStats;

    fn read(packet: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            target: packet.read_packed_guid()?,
        })
    }
}

/// CMSG_QUERY_INSPECT_ACHIEVEMENTS.
///
/// C++ `WorldPackets::Inspect::QueryInspectAchievements::Read` reads a target
/// `ObjectGuid`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QueryInspectAchievements {
    pub guid: ObjectGuid,
}

impl ClientPacket for QueryInspectAchievements {
    const OPCODE: ClientOpcodes = ClientOpcodes::QueryInspectAchievements;

    fn read(packet: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            guid: packet.read_packed_guid()?,
        })
    }
}

/// One enchantment entry inside `InspectItemData` (`InspectPackets.h:46-52`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InspectEnchantData {
    pub id: u32,
    pub index: u8,
}

/// An equipped item for the inspect result (`InspectPackets.h:62-74`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InspectItem {
    pub slot: u8,
    pub item_id: i32,
    pub creator_guid: ObjectGuid,
    pub random_properties_seed: i32,
    pub random_properties_id: i32,
    pub enchants: Vec<InspectEnchantData>,
}

/// Optional guild summary embedded in `SMSG_INSPECT_RESULT` (`InspectPackets.h:90-95`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InspectGuildData {
    pub guild_guid: ObjectGuid,
    pub num_guild_members: i32,
    pub achievement_points: i32,
}

/// One of the 7 PvP brackets embedded in `SMSG_INSPECT_RESULT` (`InspectPackets.h:97-118`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InspectPvpBracketData {
    pub bracket: u8,
    pub unused3: i32,
    pub rating: i32,
    pub rank: i32,
    pub weekly_played: i32,
    pub weekly_won: i32,
    pub season_played: i32,
    pub season_won: i32,
    pub weekly_best_rating: i32,
    pub season_best_rating: i32,
    pub pvp_tier_id: i32,
    pub weekly_best_win_pvp_tier_id: i32,
    pub unused1: i32,
    pub unused2: i32,
    pub rounds_season_played: i32,
    pub rounds_season_won: i32,
    pub rounds_weekly_played: i32,
    pub rounds_weekly_won: i32,
    pub disqualified: bool,
}

impl InspectPvpBracketData {
    /// Construct the 7 default zeroed brackets indexed `0..7` like C++ `InspectResult::Bracket`.
    #[must_use]
    pub fn default_brackets_like_cpp() -> [Self; 7] {
        std::array::from_fn(|idx| Self {
            bracket: idx as u8,
            ..Self::default()
        })
    }
}

/// SMSG_INSPECT_RESULT (0x2631)
///
/// Layout as the 3.4.3.54261 client reads it (client reader at
/// `0x1406FF210`), which differs from TC 3.4.3 `InspectResult::Write` in two
/// places:
/// - there is no `Talents.Count` u32 between `Glyphs.Count` and `ItemLevel`;
/// - `Talents` is a full `TalentInfoUpdate` block (the same body as
///   SMSG_UPDATE_TALENT_DATA, client reader `0x140709E20`) written after the
///   glyph array, not a flat `u16` array.
pub struct InspectResult {
    pub target_guid: ObjectGuid,
    pub target_name: String,
    pub specialization_id: i32,
    pub race: u8,
    pub class_id: u8,
    pub gender: u8,
    pub level: u32,
    pub customizations: Vec<ChrCustomizationChoice>,
    pub items: Vec<InspectItem>,
    pub glyphs: Vec<u16>,
    pub item_level: i32,
    pub lifetime_max_rank: u8,
    pub today_hk: u16,
    pub yesterday_hk: u16,
    pub lifetime_hk: u32,
    pub honor_level: u32,
    /// `TalentInfoUpdate` body, written exactly like SMSG_UPDATE_TALENT_DATA.
    pub talents: UpdateTalentData,
    pub guild_data: Option<InspectGuildData>,
    pub azerite_level: Option<i32>,
    pub pvp_brackets: [InspectPvpBracketData; 7],
}

impl Default for InspectResult {
    fn default() -> Self {
        Self {
            target_guid: ObjectGuid::EMPTY,
            target_name: String::new(),
            specialization_id: 0,
            race: 0,
            class_id: 0,
            gender: 0,
            level: 0,
            customizations: Vec::new(),
            items: Vec::new(),
            glyphs: Vec::new(),
            item_level: 0,
            lifetime_max_rank: 0,
            today_hk: 0,
            yesterday_hk: 0,
            lifetime_hk: 0,
            honor_level: 0,
            talents: UpdateTalentData::default(),
            guild_data: None,
            azerite_level: None,
            pvp_brackets: InspectPvpBracketData::default_brackets_like_cpp(),
        }
    }
}

impl ServerPacket for InspectResult {
    const OPCODE: ServerOpcodes = ServerOpcodes::InspectResult;

    fn write(&self, w: &mut WorldPacket) {
        // ── PlayerModelDisplayInfo.Write() ──
        w.write_packed_guid(&self.target_guid);
        w.write_int32(self.specialization_id); // SpecializationID
        w.write_int32(self.items.len() as i32); // Items.Count
        let name_bytes = self.target_name.as_bytes();
        w.write_bits(name_bytes.len() as u32, 6);
        w.write_uint8(self.gender);
        w.write_uint8(self.race);
        w.write_uint8(self.class_id);
        w.write_uint32(self.customizations.len() as u32); // Customizations.Count
        // No FlushBits here — Name string follows immediately after the bits
        w.write_bytes(name_bytes);
        for choice in &self.customizations {
            w.write_int32(choice.option_id);
            w.write_int32(choice.choice_id);
        }

        // ── InspectItemData.Write() for each equipped item ──
        for item in &self.items {
            w.write_packed_guid(&item.creator_guid); // CreatorGUID
            w.write_uint8(item.slot); // Index
            w.write_int32(0); // AzeritePowers.Count
            w.write_int32(0); // AzeriteEssences.Count
            // ItemInstance.Write():
            w.write_int32(item.item_id); // ItemID
            w.write_int32(item.random_properties_seed); // RandomPropertiesSeed
            w.write_int32(item.random_properties_id); // RandomPropertiesID
            w.write_bit(false); // ItemBonus != null → false
            w.flush_bits();
            // ItemModList.Write() — empty:
            w.write_bits(0u32, 6); // Values.Count = 0
            w.flush_bits();
            // Back to InspectItemData:
            w.write_bit(true); // Usable = true
            let enchant_count = item.enchants.len().min(15);
            w.write_bits(enchant_count as u32, 4); // Enchants.Count
            w.write_bits(0u32, 2); // Gems.Count = 0
            w.flush_bits();
            // (no AzeriteEssences)
            for ench in item.enchants.iter().take(enchant_count) {
                w.write_uint32(ench.id);
                w.write_uint8(ench.index);
            }
            // (no Gems)
        }

        // ── InspectResult.Write() continues ──
        w.write_uint32(self.glyphs.len() as u32); // Glyphs.Count
        // No Talents.Count here: the 54261 client reads ItemLevel next.
        w.write_int32(self.item_level); // ItemLevel
        w.write_uint8(self.lifetime_max_rank); // LifetimeMaxRank
        w.write_uint16(self.today_hk); // TodayHK
        w.write_uint16(self.yesterday_hk); // YesterdayHK
        w.write_uint32(self.lifetime_hk); // LifetimeHK
        w.write_uint32(self.honor_level); // HonorLevel
        for &glyph_id in &self.glyphs {
            w.write_uint16(glyph_id);
        }
        // Talents: TalentInfoUpdate, ending with the IsPetTalents bit, which
        // shares no byte with the following HasGuildData/HasAzeriteLevel bits.
        self.talents.write(w);
        w.flush_bits();
        w.write_bit(self.guild_data.is_some()); // GuildData.HasValue
        w.write_bit(self.azerite_level.is_some()); // AzeriteLevel.HasValue
        w.flush_bits();

        // 7x PVPBracketData (bracket indices 0..7)
        for bracket in &self.pvp_brackets {
            w.write_uint8(bracket.bracket); // Bracket
            w.write_int32(bracket.unused3); // Unused3
            w.write_int32(bracket.rating); // Rating
            w.write_int32(bracket.rank); // Rank
            w.write_int32(bracket.weekly_played); // WeeklyPlayed
            w.write_int32(bracket.weekly_won); // WeeklyWon
            w.write_int32(bracket.season_played); // SeasonPlayed
            w.write_int32(bracket.season_won); // SeasonWon
            w.write_int32(bracket.weekly_best_rating); // WeeklyBestRating
            w.write_int32(bracket.season_best_rating); // SeasonBestRating
            w.write_int32(bracket.pvp_tier_id); // PvpTierID
            w.write_int32(bracket.weekly_best_win_pvp_tier_id); // WeeklyBestWinPvpTierID
            w.write_int32(bracket.unused1); // Unused1
            w.write_int32(bracket.unused2); // Unused2
            w.write_int32(bracket.rounds_season_played); // RoundsSeasonPlayed
            w.write_int32(bracket.rounds_season_won); // RoundsSeasonWon
            w.write_int32(bracket.rounds_weekly_played); // RoundsWeeklyPlayed
            w.write_int32(bracket.rounds_weekly_won); // RoundsWeeklyWon
            w.write_bit(bracket.disqualified); // Disqualified
            w.flush_bits();
        }

        if let Some(guild) = &self.guild_data {
            w.write_packed_guid(&guild.guild_guid);
            w.write_int32(guild.num_guild_members);
            w.write_int32(guild.achievement_points);
        }
        if let Some(azerite_level) = self.azerite_level {
            w.write_int32(azerite_level);
        }

        // TraitInspectInfo.Write():
        w.write_int32(self.level as i32); // Level
        w.write_int32(self.specialization_id); // ChrSpecializationID
        // TraitConfigPacket.Write() — empty (ID=0, Type=0):
        w.write_int32(0); // ID
        w.write_int32(0); // Type = 0 (None — no switch case fires)
        w.write_int32(0); // Entries.Count
        // Name bits:
        w.write_bits(0u32, 9); // Name length = 0
        w.flush_bits();
        // WriteString("") — empty, nothing written
    }
}

/// SMSG_INSPECT_HONOR_STATS.
///
/// C++ `WorldPackets::Inspect::InspectHonorStatsResponse::Write` serializes:
/// `Target`, `LifetimeHK`, `TodayContribution`, `YesterdayContribution`,
/// `TodayHK`, `YesterdayHK`, `LifetimeMaxRank`, `HonorLevel`.
pub struct InspectHonorStatsResponse {
    pub target: ObjectGuid,
    pub lifetime_hk: u32,
    pub today_contribution: u32,
    pub yesterday_contribution: u32,
    pub today_hk: u16,
    pub yesterday_hk: u16,
    pub lifetime_max_rank: u32,
    pub honor_level: u32,
}

impl ServerPacket for InspectHonorStatsResponse {
    const OPCODE: ServerOpcodes = ServerOpcodes::InspectHonorStats;

    fn write(&self, w: &mut WorldPacket) {
        w.write_packed_guid(&self.target);
        w.write_uint32(self.lifetime_hk);
        w.write_uint32(self.today_contribution);
        w.write_uint32(self.yesterday_contribution);
        w.write_uint16(self.today_hk);
        w.write_uint16(self.yesterday_hk);
        w.write_uint32(self.lifetime_max_rank);
        w.write_uint32(self.honor_level);
    }
}

/// SMSG_RESPOND_INSPECT_ACHIEVEMENTS.
///
/// C++ `WorldPackets::Achievement::RespondInspectAchievements::Write`
/// (`AchievementPackets.cpp:81-87`) writes `Player` followed by `AllAchievements`
/// (`Earned.Count`, `Progress.Count`, `Earned[]`, `Progress[]`).
#[derive(Default)]
pub struct RespondInspectAchievements {
    pub player: ObjectGuid,
    pub data: AllAchievementData,
}

impl ServerPacket for RespondInspectAchievements {
    const OPCODE: ServerOpcodes = ServerOpcodes::RespondInspectAchievements;

    fn write(&self, w: &mut WorldPacket) {
        w.write_packed_guid(&self.player);
        self.data.write(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wow_constants::ServerOpcodes;

    #[test]
    fn request_honor_stats_reads_target_guid_like_cpp() {
        let guid = ObjectGuid::create_player(1, 0x1234);
        let mut writer = WorldPacket::new_empty();
        writer.write_packed_guid(&guid);

        let mut packet = WorldPacket::from_bytes(&writer.into_data());
        let parsed = RequestHonorStats::read(&mut packet).expect("request honor stats");

        assert_eq!(parsed.target, guid);
    }

    #[test]
    fn query_inspect_achievements_reads_target_guid_like_cpp() {
        let guid = ObjectGuid::create_player(1, 0x5678);
        let mut writer = WorldPacket::new_empty();
        writer.write_packed_guid(&guid);

        let mut packet = WorldPacket::from_bytes(&writer.into_data());
        let parsed =
            QueryInspectAchievements::read(&mut packet).expect("query inspect achievements");

        assert_eq!(parsed.guid, guid);
    }

    #[test]
    fn inspect_honor_stats_response_writes_cpp_order() {
        let guid = ObjectGuid::create_player(1, 0x55);
        let bytes = InspectHonorStatsResponse {
            target: guid,
            lifetime_hk: 1,
            today_contribution: 2,
            yesterday_contribution: 3,
            today_hk: 4,
            yesterday_hk: 5,
            lifetime_max_rank: 6,
            honor_level: 7,
        }
        .to_bytes();

        let mut packet = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            packet.read_uint16().expect("opcode"),
            ServerOpcodes::InspectHonorStats as u16
        );
        assert_eq!(packet.read_packed_guid().expect("target"), guid);
        assert_eq!(packet.read_uint32().expect("LifetimeHK"), 1);
        assert_eq!(packet.read_uint32().expect("TodayContribution"), 2);
        assert_eq!(packet.read_uint32().expect("YesterdayContribution"), 3);
        assert_eq!(packet.read_uint16().expect("TodayHK"), 4);
        assert_eq!(packet.read_uint16().expect("YesterdayHK"), 5);
        assert_eq!(packet.read_uint32().expect("LifetimeMaxRank"), 6);
        assert_eq!(packet.read_uint32().expect("HonorLevel"), 7);
    }

    /// Decodes SMSG_INSPECT_RESULT in the order of the 3.4.3.54261 client
    /// reader (`0x1406FF210`) and requires the packet to end exactly.
    #[test]
    fn inspect_result_matches_54261_client_reader() {
        use crate::packets::misc::{TalentGroupInfoLikeCpp, TalentInfoLikeCpp};

        let guid = ObjectGuid::create_player(1, 0x42);
        let mut group = TalentGroupInfoLikeCpp::default();
        group.spec_id = 3;
        group.talents = vec![
            TalentInfoLikeCpp {
                talent_id: 1001,
                rank: 2,
            },
            TalentInfoLikeCpp {
                talent_id: 1002,
                rank: 0,
            },
        ];
        group.glyph_ids = [11, 0, 22, 0, 0, 33];
        let bytes = InspectResult {
            target_guid: guid,
            target_name: "Abc".to_string(),
            race: 1,
            class_id: 2,
            gender: 1,
            level: 80,
            items: vec![InspectItem {
                slot: 4,
                item_id: 12345,
                ..InspectItem::default()
            }],
            talents: UpdateTalentData {
                unspent_talent_points: 7,
                active_group: 0,
                groups: vec![group],
                is_pet_talents: false,
            },
            ..InspectResult::default()
        }
        .to_bytes();

        let mut p = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            p.read_uint16().expect("opcode"),
            ServerOpcodes::InspectResult as u16
        );

        // PlayerModelDisplayInfo
        assert_eq!(p.read_packed_guid().expect("GUID"), guid);
        assert_eq!(p.read_int32().expect("SpecID"), 0);
        assert_eq!(p.read_uint32().expect("Items.size"), 1);
        assert_eq!(p.read_bits(6).expect("name length"), 3);
        assert_eq!(p.read_uint8().expect("Gender"), 1);
        assert_eq!(p.read_uint8().expect("Race"), 1);
        assert_eq!(p.read_uint8().expect("Class"), 2);
        assert_eq!(p.read_uint32().expect("Customizations.size"), 0);
        assert_eq!(p.read_string(3).expect("name"), "Abc");

        // InspectItemData
        assert_eq!(p.read_packed_guid().expect("Creator"), ObjectGuid::EMPTY);
        assert_eq!(p.read_uint8().expect("Index"), 4);
        assert_eq!(p.read_uint32().expect("AzeritePowers"), 0);
        assert_eq!(p.read_uint32().expect("AzeriteEssences"), 0);
        assert_eq!(p.read_int32().expect("ItemID"), 12345);
        assert_eq!(p.read_int32().expect("RandomPropertiesSeed"), 0);
        assert_eq!(p.read_int32().expect("RandomPropertiesID"), 0);
        assert!(!p.read_bit().expect("HasItemBonus"));
        p.reset_bits();
        assert_eq!(p.read_bits(6).expect("ItemModList size"), 0);
        p.reset_bits();
        assert!(p.read_bit().expect("Usable"));
        assert_eq!(p.read_bits(4).expect("Enchants.size"), 0);
        assert_eq!(p.read_bits(2).expect("Gems.size"), 0);
        p.reset_bits();

        // No Talents.Count between Glyphs.Count and ItemLevel.
        assert_eq!(p.read_uint32().expect("Glyphs.size"), 0);
        assert_eq!(p.read_int32().expect("ItemLevel"), 0);
        assert_eq!(p.read_uint8().expect("LifetimeMaxRank"), 0);
        assert_eq!(p.read_uint16().expect("TodayHK"), 0);
        assert_eq!(p.read_uint16().expect("YesterdayHK"), 0);
        assert_eq!(p.read_uint32().expect("LifetimeHK"), 0);
        assert_eq!(p.read_uint32().expect("HonorLevel"), 0);

        // Talents: TalentInfoUpdate (SMSG_UPDATE_TALENT_DATA body).
        assert_eq!(p.read_uint32().expect("UnspentTalentPoints"), 7);
        assert_eq!(p.read_uint8().expect("ActiveGroup"), 0);
        assert_eq!(p.read_uint32().expect("Groups.size"), 1);
        assert_eq!(p.read_uint8().expect("NumTalents"), 2);
        assert_eq!(p.read_uint32().expect("Talents.size"), 2);
        assert_eq!(p.read_uint8().expect("NumGlyphs"), 6);
        assert_eq!(p.read_uint32().expect("Glyphs.size"), 6);
        assert_eq!(p.read_uint8().expect("SpecID"), 3);
        assert_eq!(p.read_uint32().expect("TalentID"), 1001);
        assert_eq!(p.read_uint8().expect("Rank"), 2);
        assert_eq!(p.read_uint32().expect("TalentID"), 1002);
        assert_eq!(p.read_uint8().expect("Rank"), 0);
        for expected in [11u16, 0, 22, 0, 0, 33] {
            assert_eq!(p.read_uint16().expect("glyph"), expected);
        }
        assert!(!p.read_bit().expect("IsPetTalents"));
        p.reset_bits();

        // HasGuildData, HasAzeriteLevel in their own byte.
        assert_eq!(p.read_uint8().expect("guild/azerite bits"), 0);

        // 7 x PVPBracketData: u8 Bracket, 17 x i32, byte with Disqualified.
        for bracket in 0u8..7 {
            assert_eq!(p.read_uint8().expect("Bracket"), bracket);
            for _ in 0..17 {
                assert_eq!(p.read_int32().expect("bracket field"), 0);
            }
            assert_eq!(p.read_uint8().expect("Disqualified"), 0);
        }

        // TraitInspectInfo with an empty TraitConfig (Type 0).
        assert_eq!(p.read_int32().expect("Level"), 80);
        assert_eq!(p.read_int32().expect("ChrSpecializationID"), 0);
        assert_eq!(p.read_int32().expect("TraitConfig.ID"), 0);
        assert_eq!(p.read_int32().expect("TraitConfig.Type"), 0);
        assert_eq!(p.read_uint32().expect("Entries.size"), 0);
        assert_eq!(p.read_bits(9).expect("name length"), 0);
        p.reset_bits();
        assert_eq!(p.remaining(), 0, "packet must end after TraitInspectInfo");
    }

    #[test]
    fn inspect_result_default_talents_have_exact_54261_size() {
        let guid = ObjectGuid::create_player(1, 0x7);
        let bytes = InspectResult {
            target_guid: guid,
            target_name: String::new(),
            race: 1,
            class_id: 1,
            gender: 0,
            level: 1,
            items: Vec::new(),
            talents: UpdateTalentData::default(),
            ..InspectResult::default()
        }
        .to_bytes();

        let mut guid_buf = WorldPacket::new_empty();
        guid_buf.write_packed_guid(&guid);
        let guid_len = guid_buf.into_data().len();
        // opcode 2; display info: guid, 4 + 4 + 1 (name bits) + 3 + 4;
        // 4 Glyphs.Count + 4 ItemLevel + 1 + 2 + 2 + 4 + 4 honor;
        // talents: 4 + 1 + 4 + one empty group (1 + 4 + 1 + 4 + 1 + 12) + 1;
        // 1 guild/azerite; 7 x (1 + 68 + 1); traits 4 + 4 + 4 + 4 + 4 + 2.
        let expected = 2 + guid_len + 16 + 21 + 33 + 1 + 7 * 70 + 22;
        assert_eq!(bytes.len(), expected);
    }

    #[test]
    fn respond_inspect_achievements_writes_all_achievements_like_cpp() {
        use crate::packets::misc::{AchievementProgress, EarnedAchievement};

        let guid = ObjectGuid::create_player(1, 0x99);
        let bytes = RespondInspectAchievements {
            player: guid,
            data: AllAchievementData::default(),
        }
        .to_bytes();

        let mut packet = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            packet.read_uint16().expect("opcode"),
            ServerOpcodes::RespondInspectAchievements as u16
        );
        assert_eq!(packet.read_packed_guid().expect("player"), guid);
        assert_eq!(packet.read_uint32().expect("Earned.Count"), 0);
        assert_eq!(packet.read_uint32().expect("Progress.Count"), 0);
        assert_eq!(packet.remaining(), 0);

        let hydrated = RespondInspectAchievements {
            player: guid,
            data: AllAchievementData {
                earned: vec![EarnedAchievement {
                    id: 6,
                    packed_date: 0x1A2B_3C4D,
                    owner: guid,
                    realm: 0x0100_0001,
                }],
                progress: vec![AchievementProgress {
                    id: 901,
                    quantity: 42,
                    player: guid,
                    packed_date: 0x1A2B_3C4E,
                }],
            },
        }
        .to_bytes();
        let mut p = WorldPacket::from_bytes(&hydrated);
        assert_eq!(
            p.read_uint16().expect("opcode"),
            ServerOpcodes::RespondInspectAchievements as u16
        );
        assert_eq!(p.read_packed_guid().expect("player"), guid);
        assert_eq!(p.read_uint32().expect("Earned.Count"), 1);
        assert_eq!(p.read_uint32().expect("Progress.Count"), 1);
        assert_eq!(p.read_uint32().expect("Earned.Id"), 6);
        assert_eq!(p.read_uint32().expect("Earned.Date"), 0x1A2B_3C4D);
        assert_eq!(p.read_packed_guid().expect("Earned.Owner"), guid);
        assert_eq!(p.read_uint32().expect("Earned.VirtualRealm"), 0x0100_0001);
        assert_eq!(p.read_uint32().expect("Earned.NativeRealm"), 0x0100_0001);
        assert_eq!(p.read_uint32().expect("Progress.Id"), 901);
        assert_eq!(p.read_uint64().expect("Progress.Quantity"), 42);
        assert_eq!(p.read_packed_guid().expect("Progress.Player"), guid);
        assert_eq!(p.read_uint32().expect("Progress.Unused"), 0);
        assert_eq!(p.read_uint32().expect("Progress.Flags"), 0);
        assert_eq!(p.read_uint32().expect("Progress.Date"), 0x1A2B_3C4E);
        assert_eq!(p.read_int64().expect("Progress.TimeFromStart"), 0);
        assert_eq!(p.read_int64().expect("Progress.TimeFromCreate"), 0);
        assert!(!p.read_bit().expect("Progress.HasRafAcceptanceID"));
        p.reset_bits();
        assert_eq!(p.remaining(), 0);
    }

    #[test]
    fn inspect_result_writes_hydrated_customizations_enchants_glyphs_guild_and_brackets() {
        let target = ObjectGuid::create_player(1, 0x42);
        let creator = ObjectGuid::create_player(1, 0x77);
        let guild_guid = ObjectGuid::create_guild(wow_core::guid::HighGuid::Guild, 1, 55);
        let mut brackets = InspectPvpBracketData::default_brackets_like_cpp();
        brackets[0].rating = 2150;
        brackets[0].rank = 4;
        brackets[0].season_played = 30;
        brackets[0].season_won = 22;

        let bytes = InspectResult {
            target_guid: target,
            target_name: "Arthas".to_string(),
            specialization_id: 250,
            race: 1,
            class_id: 6,
            gender: 0,
            level: 80,
            customizations: vec![ChrCustomizationChoice {
                option_id: 10,
                choice_id: 20,
            }],
            items: vec![InspectItem {
                slot: 15,
                item_id: 49623,
                creator_guid: creator,
                random_properties_seed: 11,
                random_properties_id: 22,
                enchants: vec![InspectEnchantData { id: 3368, index: 0 }],
            }],
            glyphs: vec![43542, 43533],
            item_level: 264,
            lifetime_max_rank: 14,
            today_hk: 12,
            yesterday_hk: 8,
            lifetime_hk: 9999,
            honor_level: 5,
            talents: UpdateTalentData::default(),
            guild_data: Some(InspectGuildData {
                guild_guid,
                num_guild_members: 48,
                achievement_points: 1250,
            }),
            azerite_level: None,
            pvp_brackets: brackets,
        }
        .to_bytes();

        let mut p = WorldPacket::from_bytes(&bytes);
        assert_eq!(
            p.read_uint16().expect("opcode"),
            ServerOpcodes::InspectResult as u16
        );
        assert_eq!(p.read_packed_guid().expect("GUID"), target);
        assert_eq!(p.read_int32().expect("SpecID"), 250);
        assert_eq!(p.read_uint32().expect("Items.size"), 1);
        assert_eq!(p.read_bits(6).expect("name len"), 6);
        assert_eq!(p.read_uint8().expect("Gender"), 0);
        assert_eq!(p.read_uint8().expect("Race"), 1);
        assert_eq!(p.read_uint8().expect("Class"), 6);
        assert_eq!(p.read_uint32().expect("Customizations.size"), 1);
        assert_eq!(p.read_string(6).expect("name"), "Arthas");
        assert_eq!(p.read_int32().expect("opt"), 10);
        assert_eq!(p.read_int32().expect("choice"), 20);

        assert_eq!(p.read_packed_guid().expect("Creator"), creator);
        assert_eq!(p.read_uint8().expect("Index"), 15);
        assert_eq!(p.read_uint32().expect("AzeritePowers"), 0);
        assert_eq!(p.read_uint32().expect("AzeriteEssences"), 0);
        assert_eq!(p.read_int32().expect("ItemID"), 49623);
        assert_eq!(p.read_int32().expect("Seed"), 11);
        assert_eq!(p.read_int32().expect("RandProp"), 22);
        assert!(!p.read_bit().expect("HasBonus"));
        p.reset_bits();
        assert_eq!(p.read_bits(6).expect("ItemModList"), 0);
        p.reset_bits();
        assert!(p.read_bit().expect("Usable"));
        assert_eq!(p.read_bits(4).expect("Enchants.size"), 1);
        assert_eq!(p.read_bits(2).expect("Gems.size"), 0);
        p.reset_bits();
        assert_eq!(p.read_uint32().expect("Enchant.Id"), 3368);
        assert_eq!(p.read_uint8().expect("Enchant.Index"), 0);

        assert_eq!(p.read_uint32().expect("Glyphs.size"), 2);
        assert_eq!(p.read_int32().expect("ItemLevel"), 264);
        assert_eq!(p.read_uint8().expect("LifetimeMaxRank"), 14);
        assert_eq!(p.read_uint16().expect("TodayHK"), 12);
        assert_eq!(p.read_uint16().expect("YesterdayHK"), 8);
        assert_eq!(p.read_uint32().expect("LifetimeHK"), 9999);
        assert_eq!(p.read_uint32().expect("HonorLevel"), 5);
        assert_eq!(p.read_uint16().expect("Glyph[0]"), 43542);
        assert_eq!(p.read_uint16().expect("Glyph[1]"), 43533);

        // Skip default UpdateTalentData (33 bytes)
        let _ = p.read_bytes(33).expect("default talents");
        assert!(p.read_bit().expect("HasGuildData"));
        assert!(!p.read_bit().expect("HasAzeriteLevel"));
        p.reset_bits();

        for idx in 0u8..7 {
            assert_eq!(p.read_uint8().expect("Bracket"), idx);
            let _unused3 = p.read_int32().expect("Unused3");
            let rating = p.read_int32().expect("Rating");
            let rank = p.read_int32().expect("Rank");
            let _wp = p.read_int32().expect("WeeklyPlayed");
            let _ww = p.read_int32().expect("WeeklyWon");
            let sp = p.read_int32().expect("SeasonPlayed");
            let sw = p.read_int32().expect("SeasonWon");
            for _ in 0..10 {
                let _ = p.read_int32().expect("bracket tail");
            }
            assert!(!p.read_bit().expect("Disqualified"));
            p.reset_bits();
            if idx == 0 {
                assert_eq!((rating, rank, sp, sw), (2150, 4, 30, 22));
            } else {
                assert_eq!((rating, rank, sp, sw), (0, 0, 0, 0));
            }
        }

        assert_eq!(p.read_packed_guid().expect("GuildGUID"), guild_guid);
        assert_eq!(p.read_int32().expect("NumGuildMembers"), 48);
        assert_eq!(p.read_int32().expect("AchievementPoints"), 1250);

        assert_eq!(p.read_int32().expect("Trait.Level"), 80);
        assert_eq!(p.read_int32().expect("Trait.SpecID"), 250);
        assert_eq!(p.read_int32().expect("TraitConfig.ID"), 0);
        assert_eq!(p.read_int32().expect("TraitConfig.Type"), 0);
        assert_eq!(p.read_uint32().expect("Entries.size"), 0);
        assert_eq!(p.read_bits(9).expect("Name.len"), 0);
        p.reset_bits();
        assert_eq!(p.remaining(), 0);
    }
}
