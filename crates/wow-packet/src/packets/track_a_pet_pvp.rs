// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! Verified `3.4.3.54261` wire packets for Hunter Stables, Pet Talents,
//! Inspect PvP, Arena Crowd-Control Spell, and PvP Match Start
//! (Wave P2.241 — Track A Holds 3–6).

use wow_constants::{ClientOpcodes, ServerOpcodes};
use wow_core::ObjectGuid;

use crate::packets::inspect::InspectPvpBracketData;
use crate::{ClientPacket, PacketError, ServerPacket, WorldPacket};

/// Upper bound for `CMSG_LEARN_PREVIEW_TALENTS_PET` entries to guard allocations.
pub const MAX_PET_PREVIEW_TALENTS_LIKE_CPP: usize = 64;

// ============================================================================
// Hunter Stables & Pet Talents (0x3168..0x316A, 0x3554, 0x3555, 0x2593)
// ============================================================================

/// `CMSG_STABLE_PET` (`0x3168`, verified `0x140760e10`: `PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StablePetPkt {
    pub stable_master_guid: ObjectGuid,
}

impl ClientPacket for StablePetPkt {
    const OPCODE: ClientOpcodes = ClientOpcodes::StablePet;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            stable_master_guid: pkt.read_packed_guid()?,
        })
    }
}

/// `CMSG_UNSTABLE_PET` (`0x3169`, verified `0x140761490`: `u32 pet_number`, `PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UnstablePetPkt {
    pub pet_number: u32,
    pub stable_master_guid: ObjectGuid,
}

impl ClientPacket for UnstablePetPkt {
    const OPCODE: ClientOpcodes = ClientOpcodes::UnstablePet;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_number = pkt.read_uint32()?;
        let stable_master_guid = pkt.read_packed_guid()?;
        Ok(Self {
            pet_number,
            stable_master_guid,
        })
    }
}

/// `CMSG_STABLE_SWAP_PET` (`0x316A`, verified `0x140761020`: `u32 pet_number`, `PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StableSwapPetPkt {
    pub pet_number: u32,
    pub stable_master_guid: ObjectGuid,
}

impl ClientPacket for StableSwapPetPkt {
    const OPCODE: ClientOpcodes = ClientOpcodes::StableSwapPet;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_number = pkt.read_uint32()?;
        let stable_master_guid = pkt.read_packed_guid()?;
        Ok(Self {
            pet_number,
            stable_master_guid,
        })
    }
}

/// `CMSG_PET_LEARN_TALENT` (`0x3554`, verified `0x14075e4e0`: `PackedGuid, u32, u16`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PetLearnTalentPkt {
    pub pet_guid: ObjectGuid,
    pub talent_id: u32,
    pub rank: u16,
}

impl ClientPacket for PetLearnTalentPkt {
    const OPCODE: ClientOpcodes = ClientOpcodes::PetLearnTalent;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_guid = pkt.read_packed_guid()?;
        let talent_id = pkt.read_uint32()?;
        let rank = pkt.read_uint16()?;
        Ok(Self {
            pet_guid,
            talent_id,
            rank,
        })
    }
}

/// One preview talent entry in `CMSG_LEARN_PREVIEW_TALENTS_PET` (`0x14075e580`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PetPreviewTalentEntry {
    pub talent_id: u32,
    pub rank: u8,
}

/// `CMSG_LEARN_PREVIEW_TALENTS_PET` (`0x3555`, verified `0x14075e530`: `PackedGuid, u32 count, [u32, u8]`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LearnPreviewTalentsPetPkt {
    pub pet_guid: ObjectGuid,
    pub talents: Vec<PetPreviewTalentEntry>,
}

impl ClientPacket for LearnPreviewTalentsPetPkt {
    const OPCODE: ClientOpcodes = ClientOpcodes::LearnPreviewTalentsPet;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        let pet_guid = pkt.read_packed_guid()?;
        let count = pkt.read_uint32()? as usize;
        if count > MAX_PET_PREVIEW_TALENTS_LIKE_CPP {
            return Err(PacketError::InvalidArrayCapacity {
                requested: count,
                max: MAX_PET_PREVIEW_TALENTS_LIKE_CPP,
            });
        }
        let mut talents = Vec::with_capacity(count);
        for _ in 0..count {
            let talent_id = pkt.read_uint32()?;
            let rank = pkt.read_uint8()?;
            talents.push(PetPreviewTalentEntry { talent_id, rank });
        }
        Ok(Self { pet_guid, talents })
    }
}

/// `SMSG_PET_STABLE_RESULT` (`0x2593`, `INSTANCE`, verified `0x140729625`: `u8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PetStableResultPkt {
    pub result: u8,
}

impl ServerPacket for PetStableResultPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::PetStableResult;

    fn write(&self, pkt: &mut WorldPacket) {
        pkt.write_uint8(self.result);
    }
}

// ============================================================================
// Inspect PvP (0x36A3 -> 0x2722) & Arena CC (0x352A -> 0x2632)
// ============================================================================

/// `CMSG_INSPECT_PVP` (`0x36A3`, verified `0x140767520`: `PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InspectPvpRequestPkt {
    pub target_guid: ObjectGuid,
}

impl ClientPacket for InspectPvpRequestPkt {
    const OPCODE: ClientOpcodes = ClientOpcodes::InspectPvp;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            target_guid: pkt.read_packed_guid()?,
        })
    }
}

/// One arena-team summary inside `SMSG_INSPECT_PVP` (`0x1406c26c1..0x1406c2758`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InspectPvpArenaTeamPkt {
    pub team_guid: ObjectGuid,
    pub team_id: u32,
    pub rating: u32,
    pub games_played: u32,
    pub games_won: u32,
    pub personal_rating: u32,
}

/// `SMSG_INSPECT_PVP` (`0x2722`, `REALM`, verified `0x1406c25d0` + `0x140715ae0`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InspectPvpResponsePkt {
    pub client_guid: ObjectGuid,
    pub brackets: Vec<InspectPvpBracketData>,
    /// Maximum 3 arena teams (`2v2`, `3v3`, `5v5`) encoded as a 2-bit count.
    pub arena_teams: Vec<InspectPvpArenaTeamPkt>,
}

impl ServerPacket for InspectPvpResponsePkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::InspectPvp;

    fn write(&self, w: &mut WorldPacket) {
        w.write_packed_guid(&self.client_guid);
        w.write_uint32(self.brackets.len() as u32);
        let team_count = self.arena_teams.len().min(3);
        w.write_bits(team_count as u32, 2);
        w.flush_bits();

        for b in &self.brackets {
            w.write_uint8(b.bracket);
            w.write_int32(b.unused3);
            w.write_int32(b.rating);
            w.write_int32(b.rank);
            w.write_int32(b.weekly_played);
            w.write_int32(b.weekly_won);
            w.write_int32(b.season_played);
            w.write_int32(b.season_won);
            w.write_int32(b.weekly_best_rating);
            w.write_int32(b.season_best_rating);
            w.write_int32(b.pvp_tier_id);
            w.write_int32(b.weekly_best_win_pvp_tier_id);
            w.write_int32(b.unused1);
            w.write_int32(b.unused2);
            w.write_int32(b.rounds_season_played);
            w.write_int32(b.rounds_season_won);
            w.write_int32(b.rounds_weekly_played);
            w.write_int32(b.rounds_weekly_won);
            w.write_bit(b.disqualified);
            w.flush_bits();
        }

        for team in self.arena_teams.iter().take(team_count) {
            w.write_packed_guid(&team.team_guid);
            w.write_uint32(team.team_id);
            w.write_uint32(team.rating);
            w.write_uint32(team.games_played);
            w.write_uint32(team.games_won);
            w.write_uint32(team.personal_rating);
        }
    }
}

/// `CMSG_REQUEST_CROWD_CONTROL_SPELL` (`0x352A`, verified `0x14075fdf0`: `PackedGuid`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RequestCrowdControlSpellPkt {
    pub player_guid: ObjectGuid,
}

impl ClientPacket for RequestCrowdControlSpellPkt {
    const OPCODE: ClientOpcodes = ClientOpcodes::RequestCrowdControlSpell;

    fn read(pkt: &mut WorldPacket) -> Result<Self, PacketError> {
        Ok(Self {
            player_guid: pkt.read_packed_guid()?,
        })
    }
}

/// `SMSG_ARENA_CROWD_CONTROL_SPELL_RESULT` (`0x2632`, `INSTANCE`, verified `0x1406b6fc0`).
///
/// Exact `3.4.3.54261` client layout (`0x1406b6fc0`): `PackedGuid` + `i32 spell_id` + `i32`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ArenaCrowdControlSpellResultPkt {
    pub player_guid: ObjectGuid,
    pub spell_id: i32,
    pub second_value: i32,
}

impl ServerPacket for ArenaCrowdControlSpellResultPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::ArenaCrowdControlSpellResult;

    fn write(&self, w: &mut WorldPacket) {
        w.write_packed_guid(&self.player_guid);
        w.write_int32(self.spell_id);
        w.write_int32(self.second_value);
    }
}

// ============================================================================
// SMSG_PVP_MATCH_START (0x2953, INSTANCE)
// Verified client deserializer: 0x140726639 -> 0x1406fa5c0 -> 0x140713380 / 0x1407193a0
// ============================================================================

/// Recursive sub-node inside `PvpMatchStartEntry` (`0x140713380`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchStartSubNode {
    pub field_00: u32,
    pub field_04: u32,
    pub values_08: Vec<u32>,
    pub values_20: Vec<u32>,
    pub children: Vec<PvpMatchStartSubNode>,
}

impl PvpMatchStartSubNode {
    fn write(&self, w: &mut WorldPacket) {
        w.write_uint32(self.field_00);
        w.write_uint32(self.field_04);
        w.write_uint32(self.values_08.len() as u32);
        w.write_uint32(self.values_20.len() as u32);
        w.write_uint32(self.children.len() as u32);
        for &v in &self.values_08 {
            w.write_uint32(v);
        }
        for &v in &self.values_20 {
            w.write_uint32(v);
        }
        for child in &self.children {
            child.write(w);
        }
    }
}

/// Optional tail block A inside `PvpMatchStartEntry` (`0x1406fa955..0x1406faa77`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchStartOptBlockA {
    pub tuples_a: Vec<(u32, u16, u8)>,
    pub tuples_b: Vec<(u32, u8, u8)>,
}

impl PvpMatchStartOptBlockA {
    fn write(&self, w: &mut WorldPacket) {
        w.write_uint32(self.tuples_a.len() as u32);
        w.write_uint32(self.tuples_b.len() as u32);
        for &(a, b, c) in &self.tuples_a {
            w.write_uint32(a);
            w.write_uint16(b);
            w.write_uint8(c);
        }
        for &(a, b, c) in &self.tuples_b {
            w.write_uint32(a);
            w.write_uint8(b);
            w.write_uint8(c);
        }
    }
}

/// Optional tail block B inside `PvpMatchStartEntry` (`0x1407193a0`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchStartOptBlockB {
    pub field_00: u32,
    pub field_04: u32,
    pub values_08: Vec<u32>,
    pub pairs_20: Vec<(u32, u32)>,
    pub triples_38: Vec<(u32, u32, u32)>,
}

impl PvpMatchStartOptBlockB {
    fn write(&self, w: &mut WorldPacket) {
        w.write_uint32(self.field_00);
        w.write_uint32(self.field_04);
        w.write_uint32(self.values_08.len() as u32);
        w.write_uint32(self.pairs_20.len() as u32);
        w.write_uint32(self.triples_38.len() as u32);
        for &v in &self.values_08 {
            w.write_uint32(v);
        }
        for &(a, b) in &self.pairs_20 {
            w.write_uint32(a);
            w.write_uint32(b);
        }
        for &(a, b, c) in &self.triples_38 {
            w.write_uint32(a);
            w.write_uint32(b);
            w.write_uint32(c);
        }
    }
}

/// One entry inside `SMSG_PVP_MATCH_START` (`0x1406fa5c0`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchStartEntryPkt {
    pub guid: ObjectGuid,
    pub flags_byte: u8,
    pub values_18: Vec<u32>,
    pub values_30: Vec<u32>,
    pub guid_values_48: Vec<(ObjectGuid, u32)>,
    pub field_60: u32,
    pub field_64: u32,
    pub field_68: u32,
    pub field_6c: u32,
    pub field_70: u32,
    pub values_78: Vec<u32>,
    pub values_90: Vec<u32>,
    pub sub_nodes_a8: Vec<PvpMatchStartSubNode>,
    pub values_150: Vec<u32>,
    pub opt_block_a: Option<PvpMatchStartOptBlockA>,
    pub opt_block_b: Option<PvpMatchStartOptBlockB>,
}

impl PvpMatchStartEntryPkt {
    fn write(&self, w: &mut WorldPacket) {
        w.write_packed_guid(&self.guid);
        w.write_uint8(self.flags_byte);
        w.write_uint32(self.values_18.len() as u32);
        w.write_uint32(self.values_30.len() as u32);
        w.write_uint32(self.guid_values_48.len() as u32);
        w.write_uint32(self.field_60);
        w.write_uint32(self.field_64);
        w.write_uint32(self.field_68);
        w.write_uint32(self.field_6c);
        w.write_uint32(self.field_70);
        w.write_uint32(self.values_78.len() as u32);
        w.write_uint32(self.values_90.len() as u32);
        for &v in &self.values_78 {
            w.write_uint32(v);
        }
        for &v in &self.values_90 {
            w.write_uint32(v);
        }
        w.write_uint32(self.sub_nodes_a8.len() as u32);
        w.write_uint32(self.values_150.len() as u32);
        for &v in &self.values_18 {
            w.write_uint32(v);
        }
        for &v in &self.values_30 {
            w.write_uint32(v);
        }
        for &(guid, val) in &self.guid_values_48 {
            w.write_packed_guid(&guid);
            w.write_uint32(val);
        }
        for &v in &self.values_150 {
            w.write_uint32(v);
        }
        for node in &self.sub_nodes_a8 {
            node.write(w);
        }
        w.write_bit(self.opt_block_a.is_some());
        w.write_bit(self.opt_block_b.is_some());
        w.flush_bits();
        if let Some(ref block_a) = self.opt_block_a {
            block_a.write(w);
        }
        if let Some(ref block_b) = self.opt_block_b {
            block_b.write(w);
        }
    }
}

/// `SMSG_PVP_MATCH_START` (`0x2953`, `INSTANCE`, verified `0x140726639`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PvpMatchStartPkt {
    pub map_id: u32,
    pub duration: i32,
    pub state: u8,
    pub flag: bool,
    pub match_token: u64,
    pub entries: Vec<PvpMatchStartEntryPkt>,
}

impl ServerPacket for PvpMatchStartPkt {
    const OPCODE: ServerOpcodes = ServerOpcodes::PvpMatchStart;

    fn write(&self, w: &mut WorldPacket) {
        w.write_uint32(self.map_id);
        w.write_int32(self.duration);
        w.write_uint8(self.state);
        w.write_bit(self.flag);
        w.flush_bits();
        w.write_uint32(self.entries.len() as u32);
        w.write_uint64(self.match_token);
        for entry in &self.entries {
            entry.write(w);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_and_pet_talent_packets_match_54261_wire_layouts() {
        let npc = ObjectGuid::create_player(1, 500);
        let pet = ObjectGuid::create_player(1, 600);

        // 0x3168 StablePet: PackedGuid
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&npc);
        let mut r = WorldPacket::from_bytes(&w.into_data());
        assert_eq!(StablePetPkt::read(&mut r).unwrap().stable_master_guid, npc);
        assert_eq!(r.remaining(), 0);

        // 0x3169 UnstablePet: u32 pet_number FIRST, then PackedGuid
        let mut w = WorldPacket::new_empty();
        w.write_uint32(42);
        w.write_packed_guid(&npc);
        let mut r = WorldPacket::from_bytes(&w.into_data());
        let u = UnstablePetPkt::read(&mut r).unwrap();
        assert_eq!(u.pet_number, 42);
        assert_eq!(u.stable_master_guid, npc);
        assert_eq!(r.remaining(), 0);

        // 0x316A StableSwapPet: u32 pet_number FIRST, then PackedGuid
        let mut w = WorldPacket::new_empty();
        w.write_uint32(77);
        w.write_packed_guid(&npc);
        let mut r = WorldPacket::from_bytes(&w.into_data());
        let s = StableSwapPetPkt::read(&mut r).unwrap();
        assert_eq!(s.pet_number, 77);
        assert_eq!(s.stable_master_guid, npc);
        assert_eq!(r.remaining(), 0);

        // 0x3554 PetLearnTalent: PackedGuid, u32 talent_id, u16 rank
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&pet);
        w.write_uint32(2100);
        w.write_uint16(2);
        let mut r = WorldPacket::from_bytes(&w.into_data());
        let t = PetLearnTalentPkt::read(&mut r).unwrap();
        assert_eq!(t.pet_guid, pet);
        assert_eq!(t.talent_id, 2100);
        assert_eq!(t.rank, 2);
        assert_eq!(r.remaining(), 0);

        // 0x3555 LearnPreviewTalentsPet: PackedGuid, u32 count, [u32, u8]
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&pet);
        w.write_uint32(2);
        w.write_uint32(2100);
        w.write_uint8(1);
        w.write_uint32(2101);
        w.write_uint8(3);
        let mut r = WorldPacket::from_bytes(&w.into_data());
        let lp = LearnPreviewTalentsPetPkt::read(&mut r).unwrap();
        assert_eq!(lp.pet_guid, pet);
        assert_eq!(
            lp.talents,
            vec![
                PetPreviewTalentEntry {
                    talent_id: 2100,
                    rank: 1,
                },
                PetPreviewTalentEntry {
                    talent_id: 2101,
                    rank: 3,
                },
            ]
        );
        assert_eq!(r.remaining(), 0);

        // 0x3555 rejects oversized capacity before allocation
        let mut bad = WorldPacket::new_empty();
        bad.write_packed_guid(&pet);
        bad.write_uint32((MAX_PET_PREVIEW_TALENTS_LIKE_CPP + 1) as u32);
        let mut r = WorldPacket::from_bytes(&bad.into_data());
        assert!(LearnPreviewTalentsPetPkt::read(&mut r).is_err());

        // 0x2593 PetStableResult: u8
        let raw = PetStableResultPkt { result: 8 }.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::PetStableResult as u16
        );
        assert_eq!(r.read_uint8().unwrap(), 8);
        assert_eq!(r.remaining(), 0);
    }

    #[test]
    fn inspect_pvp_arena_cc_and_match_start_match_54261_wire_layouts() {
        let player = ObjectGuid::create_player(1, 77);
        let team_guid = ObjectGuid::create_player(1, 88);

        // 0x36A3 InspectPvp request
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&player);
        let mut r = WorldPacket::from_bytes(&w.into_data());
        assert_eq!(
            InspectPvpRequestPkt::read(&mut r).unwrap().target_guid,
            player
        );

        // 0x2722 InspectPvp response
        let mut bracket = InspectPvpBracketData::default();
        bracket.bracket = 0;
        bracket.rating = 2100;
        bracket.disqualified = true;
        let resp = InspectPvpResponsePkt {
            client_guid: player,
            brackets: vec![bracket],
            arena_teams: vec![InspectPvpArenaTeamPkt {
                team_guid,
                team_id: 5,
                rating: 2100,
                games_played: 30,
                games_won: 22,
                personal_rating: 2090,
            }],
        };
        let raw = resp.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(r.read_uint16().unwrap(), ServerOpcodes::InspectPvp as u16);
        assert_eq!(r.read_packed_guid().unwrap(), player);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_bits(2).unwrap(), 1);
        r.reset_bits();
        assert_eq!(r.read_uint8().unwrap(), 0);
        assert_eq!(r.read_int32().unwrap(), 0); // unused3
        assert_eq!(r.read_int32().unwrap(), 2100); // rating
        for _ in 0..15 {
            assert_eq!(r.read_int32().unwrap(), 0);
        }
        assert!(r.read_bit().unwrap()); // disqualified
        r.reset_bits();
        assert_eq!(r.read_packed_guid().unwrap(), team_guid);
        assert_eq!(r.read_uint32().unwrap(), 5);
        assert_eq!(r.read_uint32().unwrap(), 2100);
        assert_eq!(r.read_uint32().unwrap(), 30);
        assert_eq!(r.read_uint32().unwrap(), 22);
        assert_eq!(r.read_uint32().unwrap(), 2090);
        assert_eq!(r.remaining(), 0);

        // 0x352A + 0x2632 Crowd control spell
        let mut w = WorldPacket::new_empty();
        w.write_packed_guid(&player);
        let mut r = WorldPacket::from_bytes(&w.into_data());
        assert_eq!(
            RequestCrowdControlSpellPkt::read(&mut r)
                .unwrap()
                .player_guid,
            player
        );
        let cc = ArenaCrowdControlSpellResultPkt {
            player_guid: player,
            spell_id: 42292,
            second_value: 0,
        };
        let raw = cc.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::ArenaCrowdControlSpellResult as u16
        );
        assert_eq!(r.read_packed_guid().unwrap(), player);
        assert_eq!(r.read_int32().unwrap(), 42292);
        assert_eq!(r.read_int32().unwrap(), 0);
        assert_eq!(r.remaining(), 0);

        // 0x2953 PvpMatchStart
        let start = PvpMatchStartPkt {
            map_id: 559,
            duration: 120,
            state: 2,
            flag: true,
            match_token: 0x0102_0304_0506_0708,
            entries: vec![PvpMatchStartEntryPkt {
                guid: player,
                flags_byte: 1,
                values_18: vec![10],
                values_30: vec![20],
                guid_values_48: vec![(team_guid, 30)],
                field_60: 1,
                field_64: 2,
                field_68: 3,
                field_6c: 4,
                field_70: 5,
                values_78: vec![78],
                values_90: vec![90],
                sub_nodes_a8: vec![PvpMatchStartSubNode {
                    field_00: 11,
                    field_04: 22,
                    values_08: vec![33],
                    values_20: vec![44],
                    children: Vec::new(),
                }],
                values_150: vec![150],
                opt_block_a: Some(PvpMatchStartOptBlockA {
                    tuples_a: vec![(1, 2, 3)],
                    tuples_b: vec![(4, 5, 6)],
                }),
                opt_block_b: Some(PvpMatchStartOptBlockB {
                    field_00: 7,
                    field_04: 8,
                    values_08: vec![9],
                    pairs_20: vec![(10, 11)],
                    triples_38: vec![(12, 13, 14)],
                }),
            }],
        };
        let raw = start.to_bytes();
        let mut r = WorldPacket::from_bytes(&raw);
        assert_eq!(
            r.read_uint16().unwrap(),
            ServerOpcodes::PvpMatchStart as u16
        );
        assert_eq!(r.read_uint32().unwrap(), 559);
        assert_eq!(r.read_int32().unwrap(), 120);
        assert_eq!(r.read_uint8().unwrap(), 2);
        assert!(r.read_bit().unwrap());
        r.reset_bits();
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint64().unwrap(), 0x0102_0304_0506_0708);
        // Entry fields
        assert_eq!(r.read_packed_guid().unwrap(), player);
        assert_eq!(r.read_uint8().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1); // len_18
        assert_eq!(r.read_uint32().unwrap(), 1); // len_30
        assert_eq!(r.read_uint32().unwrap(), 1); // len_48
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 2);
        assert_eq!(r.read_uint32().unwrap(), 3);
        assert_eq!(r.read_uint32().unwrap(), 4);
        assert_eq!(r.read_uint32().unwrap(), 5);
        assert_eq!(r.read_uint32().unwrap(), 1); // len_78
        assert_eq!(r.read_uint32().unwrap(), 1); // len_90
        assert_eq!(r.read_uint32().unwrap(), 78);
        assert_eq!(r.read_uint32().unwrap(), 90);
        assert_eq!(r.read_uint32().unwrap(), 1); // len_a8
        assert_eq!(r.read_uint32().unwrap(), 1); // len_150
        assert_eq!(r.read_uint32().unwrap(), 10);
        assert_eq!(r.read_uint32().unwrap(), 20);
        assert_eq!(r.read_packed_guid().unwrap(), team_guid);
        assert_eq!(r.read_uint32().unwrap(), 30);
        assert_eq!(r.read_uint32().unwrap(), 150);
        // Sub-node
        assert_eq!(r.read_uint32().unwrap(), 11);
        assert_eq!(r.read_uint32().unwrap(), 22);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 0);
        assert_eq!(r.read_uint32().unwrap(), 33);
        assert_eq!(r.read_uint32().unwrap(), 44);
        // Optional flags (both true -> 0xC0)
        assert_eq!(r.read_uint8().unwrap(), 0xC0);
        // OptBlockA
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint16().unwrap(), 2);
        assert_eq!(r.read_uint8().unwrap(), 3);
        assert_eq!(r.read_uint32().unwrap(), 4);
        assert_eq!(r.read_uint8().unwrap(), 5);
        assert_eq!(r.read_uint8().unwrap(), 6);
        // OptBlockB
        assert_eq!(r.read_uint32().unwrap(), 7);
        assert_eq!(r.read_uint32().unwrap(), 8);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 1);
        assert_eq!(r.read_uint32().unwrap(), 9);
        assert_eq!(r.read_uint32().unwrap(), 10);
        assert_eq!(r.read_uint32().unwrap(), 11);
        assert_eq!(r.read_uint32().unwrap(), 12);
        assert_eq!(r.read_uint32().unwrap(), 13);
        assert_eq!(r.read_uint32().unwrap(), 14);
        assert_eq!(r.remaining(), 0);
    }
}
