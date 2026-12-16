// Copyright (c) 2026 alseif0x
// RustyCore — WoW WotLK 3.4.3 server in Rust
// Based on TrinityCore protocol research (https://github.com/TrinityCore/TrinityCore)
// Licensed under GPL v3 — https://www.gnu.org/licenses/gpl-3.0.html

//! SQLx-free durable persistence capabilities for WotLK 3.4.3 Arena Teams /
//! MMR stats (`ArenaTeam.cpp`, `ArenaTeamMgr.cpp`) and Hunter Pet Stables
//! (`Pet.cpp`, `PetHandler.cpp`, Wave P2.36 / L16 & L19 / #48).

use crate::PersistenceFutureLikeCpp;

/// Classified transactional outcome for Arena/Pet mutations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArenaPetPersistenceOutcomeLikeCpp {
    Committed,
    DefinitelyRolledBack { reason: String },
    CommitOutcomeUnknown { reason: String },
}

// ============================================================================
// Arena Teams & Personal MMR (`arena_team`, `arena_team_member`, `character_arena_stats`)
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArenaTeamPersistRowLikeCpp {
    pub arena_team_id: u32,
    pub name: String,
    pub captain_guid_low: u64,
    pub bracket_type: u8,
    pub rating: u16,
    pub season_games: u16,
    pub season_wins: u16,
    pub week_games: u16,
    pub week_wins: u16,
    pub rank: u32,
    pub background_color: u32,
    pub emblem_style: u8,
    pub emblem_color: u32,
    pub border_style: u8,
    pub border_color: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArenaTeamMemberPersistRowLikeCpp {
    pub arena_team_id: u32,
    pub player_guid_low: u64,
    pub personal_rating: u16,
    pub week_games: u16,
    pub week_wins: u16,
    pub season_games: u16,
    pub season_wins: u16,
    pub match_maker_rating: u16,
    pub bracket_slot: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LoadedArenaSnapshotLikeCpp {
    pub teams: Vec<ArenaTeamPersistRowLikeCpp>,
    pub members: Vec<ArenaTeamMemberPersistRowLikeCpp>,
}

/// SQLx-free durable Arena Team & MMR persistence capability (`ArenaTeam.cpp`).
pub trait ArenaTeamPersistencePortLikeCpp: Send + Sync {
    fn load_all_arena_teams_like_cpp(
        &self,
    ) -> PersistenceFutureLikeCpp<'_, Result<LoadedArenaSnapshotLikeCpp, String>>;

    fn create_arena_team_like_cpp(
        &self,
        team: ArenaTeamPersistRowLikeCpp,
        captain_personal_rating: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn delete_arena_team_like_cpp(
        &self,
        arena_team_id: u32,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn add_arena_member_like_cpp(
        &self,
        arena_team_id: u32,
        player_guid_low: u64,
        personal_rating: u16,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn remove_arena_member_like_cpp(
        &self,
        arena_team_id: u32,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn update_arena_captain_like_cpp(
        &self,
        arena_team_id: u32,
        new_captain_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn update_arena_team_name_like_cpp(
        &self,
        arena_team_id: u32,
        name: String,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    /// Atomically commit team stats, member stats, and `character_arena_stats` MMR after a match.
    fn save_arena_match_stats_like_cpp(
        &self,
        team: ArenaTeamPersistRowLikeCpp,
        members: Vec<ArenaTeamMemberPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;
}

// ============================================================================
// Hunter Pet Stables (`character_pet`)
// ============================================================================

/// Canonical `character_pet` persistence row (`CHAR_SEL_CHAR_PETS` / `CHAR_INS_PET`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterPetPersistRowLikeCpp {
    pub pet_number: u32,
    pub entry: u32,
    pub owner_guid_low: u64,
    pub model_id: u32,
    pub level: u16,
    pub exp: u32,
    pub react_state: u8,
    pub slot: u8,
    pub name: String,
    pub renamed: u8,
    pub cur_health: u32,
    pub cur_mana: u32,
    pub abdata: String,
    pub save_time: u32,
    pub created_by_spell: u32,
    pub pet_type: u8,
    pub specialization: u16,
}

/// Persisted `pet_spell` row (`CHAR_SEL_PET_SPELL` / `CHAR_INS_PET_SPELL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetSpellPersistRowLikeCpp {
    pub spell_id: u32,
    pub active: u8,
}

/// Persisted `pet_aura` row (`CHAR_SEL_PET_AURA` / `CHAR_INS_PET_AURA`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PetAuraPersistRowLikeCpp {
    pub caster_guid_bytes: [u8; 16],
    pub spell_id: u32,
    pub effect_mask: u32,
    pub recalculate_mask: u32,
    pub difficulty: u8,
    pub stack_count: u8,
    pub max_duration: i32,
    pub remain_time: i32,
    pub remain_charges: u8,
}

/// SQLx-free durable Hunter Pet & Stable persistence capability (`Pet.cpp`, `PetHandler.cpp`).
pub trait PetStablePersistencePortLikeCpp: Send + Sync {
    fn load_owner_pets_like_cpp(
        &self,
        owner_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterPetPersistRowLikeCpp>, String>>;

    fn save_pet_like_cpp(
        &self,
        pet: CharacterPetPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn rename_pet_like_cpp(
        &self,
        owner_guid_low: u64,
        pet_number: u32,
        new_name: String,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn update_pet_slot_like_cpp(
        &self,
        owner_guid_low: u64,
        pet_number: u32,
        new_slot: u8,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn swap_pet_slots_like_cpp(
        &self,
        owner_guid_low: u64,
        pet_a_number: u32,
        pet_a_new_slot: u8,
        pet_b_number: u32,
        pet_b_new_slot: u8,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn delete_pet_like_cpp(
        &self,
        pet_number: u32,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn load_pet_spells_like_cpp(
        &self,
        pet_number: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<PetSpellPersistRowLikeCpp>, String>>;

    fn save_pet_spells_like_cpp(
        &self,
        pet_number: u32,
        spells: Vec<PetSpellPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn load_pet_auras_like_cpp(
        &self,
        pet_number: u32,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<PetAuraPersistRowLikeCpp>, String>>;

    fn save_pet_auras_like_cpp(
        &self,
        pet_number: u32,
        auras: Vec<PetAuraPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;
}

// ============================================================================
// Battleground Entry / Return Data (`character_battleground_data`)
// ============================================================================

/// Canonical `character_battleground_data` row (`CHAR_SEL_CHARACTER_BGDATA` / `CHAR_INS_PLAYER_BGDATA`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterBgDataPersistRowLikeCpp {
    pub guid_low: u64,
    pub instance_id: u32,
    pub team: u16,
    pub join_x: f32,
    pub join_y: f32,
    pub join_z: f32,
    pub join_o: f32,
    pub join_map_id: u16,
    pub taxi_start: u32,
    pub taxi_end: u32,
    pub mount_spell: u32,
    pub queue_id: u64,
}

/// SQLx-free durable persistence capability for `character_battleground_data`
/// (`Player::SaveBattlegroundData` / `DeleteBattlegroundData`, `Player.cpp`).
pub trait BattlegroundDataPersistencePortLikeCpp: Send + Sync {
    fn load_player_bg_data_like_cpp(
        &self,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Option<CharacterBgDataPersistRowLikeCpp>, String>>;

    fn save_player_bg_data_like_cpp(
        &self,
        row: CharacterBgDataPersistRowLikeCpp,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    fn delete_player_bg_data_like_cpp(
        &self,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;
}

// ============================================================================
// Character Glyphs (`character_glyphs`) & Pet Talents (`pet_spell` reset)
// ============================================================================

/// Canonical `character_glyphs` row (`CHAR_SEL_CHARACTER_GLYPHS` / `CHAR_INS_CHAR_GLYPHS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterGlyphPersistRowLikeCpp {
    pub guid_low: u64,
    pub talent_group: u8,
    pub glyph_slot: u8,
    pub glyph_id: u16,
}

/// SQLx-free durable persistence capability for `character_glyphs` and pet talent spell resets
/// (`Player::_SaveGlyphs`, `Pet::resetTalents`, Wave P2.48 / L19 & L24 / #48).
pub trait GlyphAndPetTalentPersistencePortLikeCpp: Send + Sync {
    fn load_character_glyphs_like_cpp(
        &self,
        player_guid_low: u64,
    ) -> PersistenceFutureLikeCpp<'_, Result<Vec<CharacterGlyphPersistRowLikeCpp>, String>>;

    fn save_character_glyphs_like_cpp(
        &self,
        player_guid_low: u64,
        glyphs: Vec<CharacterGlyphPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;

    /// Atomically replace `pet_spell` with non-talent spells and clear `pet_spell_cooldown`
    /// upon pet talent reset (`Pet::resetTalents`).
    fn reset_pet_talents_db_like_cpp(
        &self,
        pet_number: u32,
        retained_spells: Vec<PetSpellPersistRowLikeCpp>,
    ) -> PersistenceFutureLikeCpp<'_, ArenaPetPersistenceOutcomeLikeCpp>;
}
